//! Text searches whose results a package reads while they run.

use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::Duration,
};

use futures::{
    FutureExt as _, StreamExt as _,
    channel::mpsc::{UnboundedReceiver, UnboundedSender},
    future::{Either, select},
};
use gpui::{BackgroundExecutor, Task};
use knot_model::files::{self, TextQuery, TextSearch};
use knot_protocol::{TextSearchFile, TextSearchResult};

use super::*;

/// How long results gather before a batch follows the one before it.
const BATCH_INTERVAL: Duration = Duration::from_millis(100);
/// The most lines a `files.searchText` returns when its caller names no limit.
const DEFAULT_LIMIT: u64 = 1000;
/// The most lines a `files.searchText` returns.
const MAXIMUM_LIMIT: u64 = 100_000;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SearchTextArguments {
    directories: Vec<String>,
    query: String,
    options: knot_model::buffer::FindOptions,
    filter: knot_model::files::FileFilter,
    limit: Option<u64>,
    group: Option<String>,
}

impl HostArguments for SearchTextArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            directories: reader.text_list(2)?,
            query: reader.text(3, "search query must be text")?,
            options: knot_model::buffer::FindOptions {
                case_sensitive: reader
                    .optional_boolean(4, "caseSensitive must be a boolean")?
                    .unwrap_or(false),
                whole_word: reader
                    .optional_boolean(5, "wholeWord must be a boolean")?
                    .unwrap_or(false),
                regex: reader
                    .optional_boolean(6, "regex must be a boolean")?
                    .unwrap_or(false),
                per_line: false,
            },
            filter: knot_model::files::FileFilter {
                include: reader.text_list(7)?,
                exclude: reader.text_list(8)?,
            },
            limit: reader.optional_integer(9)?,
            group: reader.optional_text(10, "search group must be text")?,
        })
    }
}

/// Failures of a `files.searchText`.
#[derive(Debug, HostError)]
pub(crate) enum TextSearchError {
    #[error(transparent)]
    Open(OpenError),
    #[error(
        code = "InvalidQuery",
        message = "invalid regular expression: {message}"
    )]
    InvalidQuery { message: String },
    #[error(code = "InvalidGlob", message = "invalid glob: {message}")]
    InvalidGlob { message: String },
}

impl From<AccessError> for TextSearchError {
    fn from(error: AccessError) -> Self {
        Self::Open(error.into())
    }
}

impl From<knot_model::files::TextSearchError> for TextSearchError {
    fn from(error: knot_model::files::TextSearchError) -> Self {
        use knot_model::files::TextSearchError as Model;
        match error {
            Model::InvalidQuery(message) => Self::InvalidQuery { message },
            Model::InvalidGlob(message) => Self::InvalidGlob { message },
            Model::Cancelled => Self::Open(AccessError::Cancelled.into()),
            Model::Provider(error) => Self::Open(product::operations::resource_error(error.into())),
        }
    }
}

enum Event {
    File(TextSearchFile),
    /// The search ended, with whether more lines matched.
    End(Result<bool, TextSearchError>),
}

/// The results of one search, handed out in batches. They queue without
/// blocking the search, up to its limit.
pub(crate) struct Batches {
    events: UnboundedReceiver<Event>,
    cancel: Arc<AtomicBool>,
    /// Runs until the next batch is due; none before the first one.
    pause: Option<Task<()>>,
    ended: bool,
}

impl Batches {
    fn new(cancel: Arc<AtomicBool>) -> (UnboundedSender<Event>, Self) {
        let (sender, events) = futures::channel::mpsc::unbounded();
        let batches = Self {
            events,
            cancel,
            pause: None,
            ended: false,
        };
        (sender, batches)
    }

    /// The next batch, or `None` after the last one. The first batch comes
    /// with the first results, a later one once it is due and has results, and
    /// the last one as soon as the search ends.
    async fn next(
        &mut self,
        executor: &BackgroundExecutor,
    ) -> Result<Option<TextSearchResult>, TextSearchError> {
        let mut files = Vec::new();
        let mut more = false;
        while !self.ended {
            let event = if let Some(pause) = &mut self.pause {
                match select(self.events.next(), pause).await {
                    Either::Left((event, _)) => event,
                    Either::Right(_) => {
                        self.pause = None;
                        continue;
                    }
                }
            } else if files.is_empty() {
                self.events.next().await
            } else {
                match self.events.next().now_or_never() {
                    Some(event) => event,
                    None => break,
                }
            };
            if self.cancel.load(Ordering::Relaxed) {
                return Err(AccessError::Cancelled.into());
            }
            match event {
                Some(Event::File(file)) => files.push(file),
                Some(Event::End(result)) => {
                    self.ended = true;
                    more = result?;
                }
                // Only a stopped search closes the queue without an end.
                None => return Err(AccessError::Cancelled.into()),
            }
        }
        if files.is_empty() && !more {
            return Ok(None);
        }
        self.pause = Some(executor.timer(BATCH_INTERVAL));
        Ok(Some(TextSearchResult { files, more }))
    }
}

/// A search owned by one lifecycle; dropping it stops the search.
struct OwnedTextSearch {
    owner: ExtensionKey,
    group: Option<String>,
    cancel: Arc<AtomicBool>,
    batches: Arc<futures::lock::Mutex<Batches>>,
    _run: Task<()>,
}

impl Drop for OwnedTextSearch {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// Every search whose results are not read to their end, by identity.
#[derive(Default)]
pub(crate) struct TextSearches {
    next: u64,
    live: HashMap<u64, OwnedTextSearch>,
}

impl TextSearches {
    /// Adds a search, stopping the one its group still runs.
    fn insert(&mut self, search: OwnedTextSearch) -> u64 {
        if search.group.is_some() {
            self.live
                .retain(|_, live| live.owner != search.owner || live.group != search.group);
        }
        self.next += 1;
        self.live.insert(self.next, search);
        self.next
    }

    /// The results of the search `id` when `owner` owns it.
    fn batches(&self, id: u64, owner: ExtensionKey) -> Option<Arc<futures::lock::Mutex<Batches>>> {
        self.live
            .get(&id)
            .filter(|search| search.owner == owner)
            .map(|search| search.batches.clone())
    }

    fn remove(&mut self, id: u64, owner: ExtensionKey) {
        if self
            .live
            .get(&id)
            .is_some_and(|search| search.owner == owner)
        {
            self.live.remove(&id);
        }
    }

    /// Stops every search of `owner`.
    pub(crate) fn remove_owned_by(&mut self, owner: ExtensionKey) {
        self.live.retain(|_, search| search.owner != owner);
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.live.len()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TextSearchReference {
    search: u64,
}

impl HostArguments for TextSearchReference {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            search: reader.integer(2)?,
        })
    }
}

fn caller(context: &HostContext) -> ExtensionKey {
    ExtensionKey::new(context.request.extension, context.request.lifecycle)
}

/// Starts a search. Its failures reach `nextTextSearch`.
#[host_operation("startTextSearch")]
async fn start_text_search(
    context: HostContext,
    arguments: SearchTextArguments,
) -> Result<u64, TextSearchError> {
    let owner = caller(&context);
    let search = context.clone();
    Ok(context.foreground(|host, cx| {
        let providers = KnotWindow::filesystems(cx);
        let policy = crate::app::settings::files_ignore_policy(cx);
        let texts = open_texts(cx);
        let cancel = Arc::new(AtomicBool::new(false));
        let (events, batches) = Batches::new(cancel.clone());
        let group = arguments.group.clone();
        let stop = cancel.clone();
        let run = cx.spawn(async move |_, _| {
            let result = run_search(
                &search, &providers, &policy, texts, stop, &arguments, &events,
            )
            .await;
            let _ = events.unbounded_send(Event::End(result));
        });
        host.text_searches.insert(OwnedTextSearch {
            owner,
            group,
            cancel,
            batches: Arc::new(futures::lock::Mutex::new(batches)),
            _run: run,
        })
    })?)
}

/// What reading a search gives.
#[derive(serde::Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(crate) enum TextSearchRead {
    Batch(TextSearchResult),
    Ended,
    /// The search was stopped, as by a newer one of its group. It is no
    /// failure of the request, since a `Cancelled` one cancels its command.
    Stopped,
}

impl HostSuccess for TextSearchRead {
    fn encode(self) -> Result<EncodedValue, DecodeError> {
        encode_json(self)
    }
}

/// The next batch of a search.
#[host_operation("nextTextSearch")]
async fn next_text_search(
    context: HostContext,
    arguments: TextSearchReference,
) -> Result<TextSearchRead, TextSearchError> {
    let owner = caller(&context);
    let (batches, executor) = context.foreground(|host, cx| {
        (
            host.text_searches.batches(arguments.search, owner),
            cx.background_executor().clone(),
        )
    })?;
    let Some(batches) = batches else {
        return Ok(TextSearchRead::Stopped);
    };
    let batch = batches.lock().await.next(&executor).await;
    if !matches!(batch, Ok(Some(_))) {
        let _ = context.foreground(|host, _| host.text_searches.remove(arguments.search, owner));
    }
    match batch {
        Ok(Some(batch)) => Ok(TextSearchRead::Batch(batch)),
        Ok(None) => Ok(TextSearchRead::Ended),
        Err(TextSearchError::Open(OpenError::Access(AccessError::Cancelled))) => {
            Ok(TextSearchRead::Stopped)
        }
        Err(error) => Err(error),
    }
}

/// Stops a search its reader leaves, if it still runs.
#[host_operation("closeTextSearch")]
async fn close_text_search(
    context: HostContext,
    arguments: TextSearchReference,
) -> Result<(), AccessError> {
    let owner = caller(&context);
    context.foreground(|host, _| host.text_searches.remove(arguments.search, owner))
}

/// The texts of open documents a search reads in place of their files.
struct OpenTexts {
    /// The text of each document with unsaved edits, by its resource.
    unsaved: std::collections::HashMap<knot_model::resource::ResourceUri, String>,
    /// The identity, title, and text of each document that has no file.
    untitled: Vec<(String, String, String)>,
}

fn open_texts(cx: &gpui::App) -> OpenTexts {
    use crate::app::documents::DocumentDirty;

    let documents = cx
        .global::<crate::app::documents::ApplicationDocuments>()
        .0
        .read(cx);
    let mut unsaved = std::collections::HashMap::new();
    let mut untitled = Vec::new();
    for document in documents.documents() {
        let text = || document.model().read(cx).text();
        match document.resource_uri() {
            Some(uri) if document.is_dirty(cx) => {
                unsaved.insert(uri.clone(), text());
            }
            Some(_) => {}
            None => untitled.push((
                document.identity().to_string(),
                document.title().to_owned(),
                text(),
            )),
        }
    }
    OpenTexts { unsaved, untitled }
}

/// Runs a search, sending each file with matching lines to `events` in the
/// order of the results; returns whether more lines matched.
async fn run_search(
    context: &HostContext,
    providers: &Arc<knot_model::filesystem::FileSystemProviderRegistry>,
    policy: &files::IgnorePolicy,
    texts: OpenTexts,
    cancel: Arc<AtomicBool>,
    arguments: &SearchTextArguments,
    events: &UnboundedSender<Event>,
) -> Result<bool, TextSearchError> {
    let mut search = TextSearch {
        query: TextQuery::new(&arguments.query, arguments.options, &arguments.filter)?,
        limit: arguments
            .limit
            .unwrap_or(DEFAULT_LIMIT)
            .clamp(1, MAXIMUM_LIMIT) as usize,
        unsaved: Arc::new(texts.unsaved),
        cancel,
    };
    // Open documents without a file come first: they are cheap, and a full
    // limit must not hide them.
    let (documents, more) = files::search_texts(
        &search.query,
        texts
            .untitled
            .into_iter()
            .map(|(identity, title, text)| ((identity, title), text)),
        search.limit,
        &search.cancel,
    )?;
    for ((identity, title), lines) in documents {
        search.limit -= lines.len();
        let _ = events.unbounded_send(Event::File(TextSearchFile {
            uri: None,
            document: Some(identity),
            directory: None,
            path: title,
            lines: protocol_lines(lines),
        }));
    }
    if more {
        return Ok(true);
    }
    for directory in &arguments.directories {
        let uri = files::normalize(providers, directory)
            .await
            .map_err(files::TextSearchError::from)?;
        let indexed = match indexed_uri(context, providers, directory).await {
            Some((index, uri)) => index.batches(&uri, policy).await,
            None => None,
        };
        let found = Arc::new(AtomicUsize::new(0));
        let sink = {
            let (found, events, directory) = (found.clone(), events.clone(), uri.to_string());
            move |file: files::TextSearchFile| {
                found.fetch_add(file.lines.len(), Ordering::Relaxed);
                let _ = events.unbounded_send(Event::File(TextSearchFile {
                    uri: Some(file.uri.to_string()),
                    document: None,
                    directory: Some(directory.clone()),
                    path: file.path,
                    lines: protocol_lines(file.lines),
                }));
            }
        };
        let more = match indexed {
            Some(batches) => {
                files::search_text_in(providers.clone(), &uri, batches, &search, sink).await?
            }
            None => files::search_text(providers.clone(), directory, policy, &search, sink).await?,
        };
        // Once the limit is reached, a later directory is searched with a
        // limit of zero, which only tells whether it has any match.
        if more {
            return Ok(true);
        }
        search.limit -= found.load(Ordering::Relaxed);
    }
    Ok(false)
}

fn protocol_lines(
    lines: Vec<knot_model::files::TextSearchLine>,
) -> Vec<knot_protocol::TextSearchLine> {
    lines
        .into_iter()
        .map(|line| knot_protocol::TextSearchLine {
            ranges: knot_model::matching::utf16_ranges(&line.text, &line.ranges),
            line: line.line,
            text: line.text,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;

    fn file(path: &str) -> Event {
        Event::File(TextSearchFile {
            uri: None,
            document: None,
            directory: None,
            path: path.into(),
            lines: Vec::new(),
        })
    }

    /// The paths and `more` of a batch.
    fn summary(batch: Option<TextSearchResult>) -> Option<(Vec<String>, bool)> {
        batch.map(|batch| {
            let paths = batch.files.into_iter().map(|file| file.path).collect();
            (paths, batch.more)
        })
    }

    #[gpui::test]
    async fn later_batches_gather_results_and_the_end_does_not_wait(cx: &mut TestAppContext) {
        let executor = cx.executor();
        let (events, mut batches) = Batches::new(Arc::default());
        let send = |event| events.unbounded_send(event).unwrap();

        send(file("a"));
        let first = batches.next(&executor).await.unwrap();
        assert_eq!(summary(first), Some((vec!["a".into()], false)));

        send(file("b"));
        {
            let mut second = Box::pin(batches.next(&executor));
            assert!((&mut second).now_or_never().is_none());
            send(file("c"));
            executor.advance_clock(BATCH_INTERVAL);
            let second = second.await.unwrap();
            assert_eq!(summary(second), Some((vec!["b".into(), "c".into()], false)));
        }

        send(file("d"));
        send(Event::End(Ok(true)));
        let last = batches.next(&executor).await.unwrap();
        assert_eq!(summary(last), Some((vec!["d".into()], true)));
        assert_eq!(batches.next(&executor).await.unwrap(), None);
    }

    #[gpui::test]
    async fn the_last_batch_may_only_tell_that_more_matched(cx: &mut TestAppContext) {
        let executor = cx.executor();
        let (events, mut batches) = Batches::new(Arc::default());
        events.unbounded_send(Event::End(Ok(true))).unwrap();
        let last = batches.next(&executor).await.unwrap();
        assert_eq!(summary(last), Some((Vec::new(), true)));
        assert_eq!(batches.next(&executor).await.unwrap(), None);
    }

    #[gpui::test]
    async fn a_stopped_search_rejects_the_waiting_read(cx: &mut TestAppContext) {
        let executor = cx.executor();
        let (events, mut batches) = Batches::new(Arc::default());
        let mut read = Box::pin(batches.next(&executor));
        assert!((&mut read).now_or_never().is_none());
        drop(events);
        assert!(matches!(
            read.await,
            Err(TextSearchError::Open(OpenError::Access(
                AccessError::Cancelled
            )))
        ));
    }
}
