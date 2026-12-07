//! Text search over the visible files below a directory.
//!
//! The provider visits the files, on several threads where it can, and each
//! file is matched line by line where it is visited. Matching agrees with
//! [`BufferModel::find`](crate::buffer::BufferModel::find): both run one
//! [`FindQuery`], but a file is scanned line by line, so no match spans lines.

use std::{
    cell::RefCell,
    collections::HashMap,
    ops::Range,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

use globset::{Glob, GlobSet, GlobSetBuilder};
use grep_matcher::LineTerminator;
use grep_searcher::{BinaryDetection, Searcher, SearcherBuilder, Sink, SinkMatch};

use futures::{SinkExt, Stream, StreamExt};

use super::{batch, ignore::segments, parse, walk_each};
use crate::{
    buffer::{FindOptions, FindQuery},
    filesystem::{FileBatch, FileSystemProviderRegistry, ResourceError},
    resource::ResourceUri,
};

/// Which files a text search reads.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct FileFilter {
    /// Search only files whose path below the directory, or one of its
    /// directories, matches one of these globs; every file when empty. A glob
    /// without a slash matches at any depth.
    pub include: Vec<String>,
    /// Skip files whose path below the directory, or one of its
    /// directories, matches one of these globs.
    pub exclude: Vec<String>,
}

/// Why a text search failed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TextSearchError {
    /// The regular expression did not parse; carries the parser's message.
    InvalidQuery(String),
    /// An include or exclude glob did not parse; carries the parser's message.
    InvalidGlob(String),
    /// The search was cancelled before it finished.
    Cancelled,
    Provider(ResourceError),
}

impl From<ResourceError> for TextSearchError {
    fn from(error: ResourceError) -> Self {
        Self::Provider(error)
    }
}

/// One matching line.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TextSearchLine {
    /// The zero-based line number.
    pub line: usize,
    /// The line without its terminator, invalid UTF-8 replaced, and cut to
    /// [`MAX_LINE_BYTES`]: a match that does not start in what is kept is not
    /// reported.
    pub text: String,
    /// The matched byte ranges of `text`, ascending and disjoint.
    pub ranges: Vec<Range<usize>>,
}

/// The matching lines of one file, in line order.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TextSearchFile {
    pub uri: ResourceUri,
    /// The path below the searched directory, with `/` separators.
    pub path: String,
    pub lines: Vec<TextSearchLine>,
}

/// The files with matching lines in path order, and whether more lines
/// matched than the limit allowed. Which files fill a capped result is
/// unspecified.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct TextSearchResults {
    pub files: Vec<TextSearchFile>,
    pub more: bool,
}

/// The most bytes of a matching line a result keeps.
pub const MAX_LINE_BYTES: usize = 4096;

/// A compiled query and file filter.
pub struct TextQuery {
    /// `None` for an empty query, which matches nothing.
    query: Option<FindQuery>,
    globs: Globs,
}

/// The include and exclude globs of a [`TextQuery`].
#[derive(Clone)]
struct Globs {
    include: Option<GlobSet>,
    exclude: Option<GlobSet>,
}

impl TextQuery {
    /// A query for the lines of files; a regular expression that needs a line
    /// break is invalid.
    pub fn new(
        pattern: &str,
        options: FindOptions,
        filter: &FileFilter,
    ) -> Result<Self, TextSearchError> {
        Ok(Self {
            query: FindQuery::for_files(pattern, options).map_err(TextSearchError::InvalidQuery)?,
            globs: Globs {
                include: globs(&filter.include)?,
                exclude: globs(&filter.exclude)?,
            },
        })
    }
}

impl Globs {
    /// Whether the file at `path` below the searched directory is searched.
    fn admits(&self, path: &str) -> bool {
        let matches = |set: &GlobSet| {
            set.is_match(path)
                || path
                    .match_indices('/')
                    .any(|(slash, _)| set.is_match(&path[..slash]))
        };
        self.include.as_ref().is_none_or(matches) && !self.exclude.as_ref().is_some_and(matches)
    }
}

/// The matched ranges of one line of text.
fn line_ranges(query: &FindQuery, text: &str) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    query.visit(text, 0..text.len(), |found| {
        ranges.push(found);
        true
    });
    ranges
}

fn globs(patterns: &[String]) -> Result<Option<GlobSet>, TextSearchError> {
    let mut builder = GlobSetBuilder::new();
    let mut any = false;
    for pattern in patterns {
        let pattern = pattern.trim().trim_end_matches('/');
        if pattern.is_empty() {
            continue;
        }
        // As in a gitignore, a glob without a slash matches at any depth.
        let pattern = if pattern.contains('/') {
            pattern.to_owned()
        } else {
            format!("**/{pattern}")
        };
        let glob =
            Glob::new(&pattern).map_err(|error| TextSearchError::InvalidGlob(error.to_string()))?;
        builder.add(glob);
        any = true;
    }
    if !any {
        return Ok(None);
    }
    builder
        .build()
        .map(Some)
        .map_err(|error| TextSearchError::InvalidGlob(error.to_string()))
}

/// How many directories' files a walk finds before the search reads them.
const WALK_AHEAD: usize = 16;

/// The lines below the directory that match `query`, up to `limit`, as for
/// [`search_text_in`] over the files [`walk_each`] finds. The walk runs while
/// the files are searched, and stops once the search does.
pub async fn search_text(
    providers: Arc<FileSystemProviderRegistry>,
    uri: &str,
    query: &TextQuery,
    limit: usize,
    policy: &super::IgnorePolicy,
    unsaved: &HashMap<ResourceUri, String>,
    cancel: &Arc<AtomicBool>,
) -> Result<TextSearchResults, TextSearchError> {
    let directory = providers.normalize(parse(uri)?).await?;
    let (mut sender, receiver) = futures::channel::mpsc::channel(WALK_AHEAD);
    // The walk owns the sender, so the batches end with it.
    let walk = walk_each(
        providers.clone(),
        uri,
        policy,
        async move |directory, files| {
            !cancel.load(Ordering::Relaxed) && sender.send(batch(directory, files)).await.is_ok()
        },
    );
    let search = search_text_in(
        providers.clone(),
        &directory,
        receiver,
        query,
        limit,
        unsaved,
        cancel,
    );
    let (walked, found) = futures::join!(walk, search);
    walked?;
    found
}

/// The lines of the files of `batches`, all below `directory`, that match
/// `query`, up to `limit`. A file in `unsaved` is searched as the text given,
/// in place of its stored bytes. Files that cannot be read and binary files
/// are skipped. Setting `cancel` stops the search with
/// [`TextSearchError::Cancelled`].
pub async fn search_text_in(
    providers: Arc<FileSystemProviderRegistry>,
    directory: &ResourceUri,
    batches: impl Stream<Item = FileBatch> + Send + 'static,
    query: &TextQuery,
    limit: usize,
    unsaved: &HashMap<ResourceUri, String>,
    cancel: &Arc<AtomicBool>,
) -> Result<TextSearchResults, TextSearchError> {
    let Some(matcher) = query.query.clone() else {
        return Ok(TextSearchResults::default());
    };
    let provider = providers.provider(directory)?;
    let depth = segments(directory).len();
    // Unsaved texts by their path below the directory.
    let unsaved = unsaved
        .iter()
        .filter(|(uri, _)| uri.is_within(directory))
        .map(|(uri, text)| {
            (
                segments(uri)[depth..].join("/"),
                (uri.clone(), text.clone()),
            )
        })
        .collect::<HashMap<_, _>>();
    let job = Arc::new(Job {
        query: matcher,
        found: AtomicUsize::new(0),
        limit,
        depth,
        cancel: cancel.clone(),
        files: Mutex::new(Vec::new()),
    });
    // Each batch drops the files the globs exclude, and searches its files
    // with unsaved text in place.
    let globs = query.globs.clone();
    let visitor = job.clone();
    let batches = batches.filter_map(move |mut batch| {
        let mut parent = segments(&batch.directory)[depth..].join("/");
        if !parent.is_empty() {
            parent.push('/');
        }
        batch.names.retain(|name| {
            let path = format!("{parent}{name}");
            if !globs.admits(&path) {
                return false;
            }
            match unsaved.get(&path) {
                Some((uri, text)) => {
                    visitor.visit(uri, &mut text.as_bytes());
                    false
                }
                None => true,
            }
        });
        std::future::ready((!batch.names.is_empty()).then_some(batch))
    });
    let visitor = job.clone();
    provider
        .visit_files(
            Box::pin(batches),
            Arc::new(move |uri, file| visitor.visit(uri, file)),
        )
        .await?;
    if cancel.load(Ordering::Relaxed) {
        return Err(TextSearchError::Cancelled);
    }
    let mut results = TextSearchResults {
        files: std::mem::take(&mut job.files.lock().unwrap()),
        more: false,
    };
    results.files.sort_by(|a, b| a.path.cmp(&b.path));
    let mut kept = 0;
    results.files.retain_mut(|file| {
        let room = limit - kept;
        if file.lines.len() > room {
            file.lines.truncate(room);
            results.more = true;
        }
        kept += file.lines.len();
        !file.lines.is_empty()
    });
    Ok(results)
}

/// The matching lines of one text, with the key that names it.
pub type TextLines<K> = (K, Vec<TextSearchLine>);

/// The lines of the texts of open documents that have no file, as extra
/// inputs beside the files [`search_text_in`] reads: each text with the key
/// that names it, searched in order up to `limit` lines, with whether more
/// lines matched. They are skipped when the query has include globs, which
/// match paths.
pub fn search_texts<K>(
    query: &TextQuery,
    texts: impl IntoIterator<Item = (K, String)>,
    limit: usize,
    cancel: &Arc<AtomicBool>,
) -> Result<(Vec<TextLines<K>>, bool), TextSearchError> {
    let Some(matcher) = query
        .query
        .clone()
        .filter(|_| query.globs.include.is_none())
    else {
        return Ok((Vec::new(), false));
    };
    let job = Job {
        query: matcher,
        found: AtomicUsize::new(0),
        limit,
        depth: 0,
        cancel: cancel.clone(),
        files: Mutex::new(Vec::new()),
    };
    let mut found = Vec::new();
    let mut kept = 0;
    let mut more = false;
    for (key, text) in texts {
        if cancel.load(Ordering::Relaxed) {
            return Err(TextSearchError::Cancelled);
        }
        let mut lines = job.search(&mut text.as_bytes());
        let room = limit - kept;
        if lines.len() > room {
            lines.truncate(room);
            more = true;
        }
        kept += lines.len();
        if !lines.is_empty() {
            found.push((key, lines));
        }
        if more {
            break;
        }
    }
    Ok((found, more))
}

/// One search, shared by the threads that visit its files.
struct Job {
    query: FindQuery,
    /// The lines found so far by every worker; searching stops past `limit`.
    found: AtomicUsize,
    limit: usize,
    /// The segments of the searched directory.
    depth: usize,
    /// Set to stop the search.
    cancel: Arc<AtomicBool>,
    files: Mutex<Vec<TextSearchFile>>,
}

impl Job {
    /// Searches the contents of one file; whether the search goes on.
    fn visit(&self, uri: &ResourceUri, file: &mut dyn std::io::Read) -> bool {
        let lines = self.search(file);
        if !lines.is_empty() {
            self.files.lock().unwrap().push(TextSearchFile {
                uri: uri.clone(),
                path: segments(uri)[self.depth..].join("/"),
                lines,
            });
        }
        self.found.load(Ordering::Relaxed) <= self.limit && !self.cancel.load(Ordering::Relaxed)
    }

    fn search(&self, file: &mut dyn std::io::Read) -> Vec<TextSearchLine> {
        thread_local! {
            static SEARCHER: RefCell<Searcher> = RefCell::new(
                SearcherBuilder::new()
                    .line_terminator(LineTerminator::crlf())
                    .line_number(true)
                    .binary_detection(BinaryDetection::quit(0))
                    .build(),
            );
        }
        let mut sink = Collect {
            job: self,
            lines: Vec::new(),
        };
        SEARCHER.with_borrow_mut(|searcher| {
            let _ = searcher.search_reader(self.query.matcher(), file, &mut sink);
        });
        sink.lines
    }
}

struct Collect<'a> {
    job: &'a Job,
    lines: Vec<TextSearchLine>,
}

impl Sink for Collect<'_> {
    type Error = std::io::Error;

    fn matched(&mut self, _: &Searcher, found: &SinkMatch<'_>) -> Result<bool, Self::Error> {
        let job = self.job;
        let bytes = found.bytes();
        let bytes = bytes.strip_suffix(b"\n").unwrap_or(bytes);
        let bytes = bytes.strip_suffix(b"\r").unwrap_or(bytes);
        let mut text = String::from_utf8_lossy(bytes).into_owned();
        let mut ranges = line_ranges(&job.query, &text);
        if text.len() > MAX_LINE_BYTES {
            let cut = (0..=MAX_LINE_BYTES)
                .rev()
                .find(|&at| text.is_char_boundary(at))
                .unwrap_or(0);
            text.truncate(cut);
            ranges.retain(|range| range.start < cut);
            if let Some(last) = ranges.last_mut() {
                last.end = last.end.min(cut);
            }
        }
        if ranges.is_empty() {
            return Ok(true);
        }
        self.lines.push(TextSearchLine {
            line: found.line_number().map_or(0, |line| line as usize - 1),
            text,
            ranges,
        });
        Ok(job.found.fetch_add(1, Ordering::Relaxed) < job.limit)
    }

    fn binary_data(&mut self, _: &Searcher, _: u64) -> Result<bool, Self::Error> {
        self.lines.clear();
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        files::IgnorePolicy,
        filesystem::{
            FileSystemProvider, MemoryFileSystemProvider, ProviderFuture, ResourceEntry,
            ResourceFile, ResourceStat, ResourceVersion,
        },
    };

    fn memory(files: &[(&str, &[u8])]) -> Arc<FileSystemProviderRegistry> {
        let provider = Arc::new(
            MemoryFileSystemProvider::new(ResourceUri::parse("mem://t/").unwrap()).unwrap(),
        );
        for (path, bytes) in files {
            if let Some((directory, _)) = path.rsplit_once('/') {
                provider
                    .seed_directory(ResourceUri::parse(&format!("mem://t/{directory}")).unwrap())
                    .unwrap();
            }
            let uri = ResourceUri::parse(&format!("mem://t/{path}")).unwrap();
            provider.seed_file(uri, *bytes).unwrap();
        }
        let mut providers = FileSystemProviderRegistry::default();
        providers.register("mem", provider).unwrap();
        Arc::new(providers)
    }

    fn search(
        providers: &Arc<FileSystemProviderRegistry>,
        query: &str,
        options: FindOptions,
        limit: usize,
    ) -> TextSearchResults {
        search_in(providers, query, options, &FileFilter::default(), limit)
    }

    fn search_in(
        providers: &Arc<FileSystemProviderRegistry>,
        query: &str,
        options: FindOptions,
        filter: &FileFilter,
        limit: usize,
    ) -> TextSearchResults {
        let query = TextQuery::new(query, options, filter).unwrap();
        pollster::block_on(search_text(
            providers.clone(),
            "mem://t/",
            &query,
            limit,
            &IgnorePolicy::default(),
            &HashMap::new(),
            &Arc::default(),
        ))
        .unwrap()
    }

    /// `path:line:text` for each matching line, with each match in brackets.
    fn rows(results: &TextSearchResults) -> Vec<String> {
        let mut rows = Vec::new();
        for file in &results.files {
            for line in &file.lines {
                let mut text = String::new();
                let mut at = 0;
                for range in &line.ranges {
                    text.push_str(&line.text[at..range.start]);
                    text.push('[');
                    text.push_str(&line.text[range.clone()]);
                    text.push(']');
                    at = range.end;
                }
                text.push_str(&line.text[at..]);
                rows.push(format!("{}:{}:{text}", file.path, line.line));
            }
        }
        rows
    }

    fn sensitive() -> FindOptions {
        FindOptions {
            case_sensitive: true,
            ..FindOptions::default()
        }
    }

    #[test]
    fn literal_matches_fold_case_unless_sensitive() {
        let providers = memory(&[
            ("a.txt", b"Foo foo\nnone\r\nFOO.*\n"),
            ("b/c.txt", "ſtraße".as_bytes()),
        ]);
        assert_eq!(
            rows(&search(&providers, "foo", FindOptions::default(), 100)),
            ["a.txt:0:[Foo] [foo]", "a.txt:2:[FOO].*"]
        );
        assert_eq!(
            rows(&search(&providers, "foo", sensitive(), 100)),
            ["a.txt:0:Foo [foo]"]
        );
        assert_eq!(
            rows(&search(&providers, "O.*", FindOptions::default(), 100)),
            ["a.txt:2:FO[O.*]"]
        );
        assert_eq!(
            rows(&search(&providers, "STRASSE", FindOptions::default(), 100)),
            Vec::<String>::new()
        );
        assert_eq!(
            rows(&search(&providers, "Stra", FindOptions::default(), 100)),
            ["b/c.txt:0:[ſtra]ße"]
        );
        let results = search(&providers, "foo", sensitive(), 100);
        assert_eq!(results.files[0].uri.to_string(), "mem://t/a.txt");
    }

    #[test]
    fn whole_words_follow_the_editor_word_classes() {
        let providers = memory(&[("a.txt", b"err errno $err err$ my_err err-1\n")]);
        let options = FindOptions {
            whole_word: true,
            ..sensitive()
        };
        assert_eq!(
            rows(&search(&providers, "err", options, 100)),
            ["a.txt:0:[err] errno $[err] [err]$ my_err [err]-1"]
        );
        assert_eq!(
            rows(&search(&providers, "-1", options, 100)),
            ["a.txt:0:err errno $err err$ my_err err[-1]"]
        );
    }

    #[test]
    fn regex_matches_within_lines() {
        let providers = memory(&[("a.txt", b"fn main() {}\r\nfn  helper()\nlet fn_x = 1;\n")]);
        let options = FindOptions {
            regex: true,
            ..sensitive()
        };
        assert_eq!(
            rows(&search(&providers, r"^fn\s+\w+", options, 100)),
            ["a.txt:0:[fn main]() {}", "a.txt:1:[fn  helper]()"]
        );
        assert_eq!(
            rows(&search(&providers, r"\{\}$", options, 100)),
            ["a.txt:0:fn main() [{}]"]
        );
        assert!(matches!(
            TextQuery::new("(", options, &FileFilter::default()),
            Err(TextSearchError::InvalidQuery(_))
        ));
        assert!(matches!(
            TextQuery::new(r"a\nb", options, &FileFilter::default()),
            Err(TextSearchError::InvalidQuery(_))
        ));
    }

    #[test]
    fn globs_include_and_exclude_files_and_directories() {
        let providers = memory(&[
            ("a.rs", b"x"),
            ("a.txt", b"x"),
            ("src/b.rs", b"x"),
            ("src/gen/c.rs", b"x"),
            ("docs/d.md", b"x"),
        ]);
        let found = |include: &[&str], exclude: &[&str]| {
            let filter = FileFilter {
                include: include.iter().map(|glob| glob.to_string()).collect(),
                exclude: exclude.iter().map(|glob| glob.to_string()).collect(),
            };
            search_in(&providers, "x", FindOptions::default(), &filter, 100)
                .files
                .into_iter()
                .map(|file| file.path)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            found(&[], &[]),
            ["a.rs", "a.txt", "docs/d.md", "src/b.rs", "src/gen/c.rs"]
        );
        assert_eq!(found(&["*.rs"], &[]), ["a.rs", "src/b.rs", "src/gen/c.rs"]);
        assert_eq!(found(&["src/"], &["gen"]), ["src/b.rs"]);
        assert_eq!(found(&[" ", "docs"], &["src/**"]), ["docs/d.md"]);
        assert!(matches!(
            TextQuery::new(
                "x",
                FindOptions::default(),
                &FileFilter {
                    include: vec!["a[".into()],
                    ..FileFilter::default()
                }
            ),
            Err(TextSearchError::InvalidGlob(_))
        ));
    }

    #[test]
    fn ignored_hidden_and_binary_files_are_not_searched() {
        let providers = memory(&[
            (".git/config", b"needle"),
            (".gitignore", b"*.log\n"),
            ("x.log", b"needle"),
            ("a.txt", b"needle"),
            ("blob.bin", b"needle\0\x01\x02"),
            ("bom.txt", b"\xef\xbb\xbfneedle"),
            ("latin1.txt", b"caf\xe9 needle"),
        ]);
        assert_eq!(
            rows(&search(&providers, "needle", sensitive(), 100)),
            [
                "a.txt:0:[needle]",
                "bom.txt:0:[needle]",
                "latin1.txt:0:caf\u{fffd} [needle]"
            ]
        );
    }

    #[test]
    fn the_limit_keeps_lines_in_path_order_and_reports_more() {
        let providers = memory(&[
            ("a.txt", b"x\nx\n"),
            ("b.txt", b"x\nx\n"),
            ("c.txt", b"x\n"),
        ]);
        let all = search(&providers, "x", sensitive(), 5);
        assert_eq!(rows(&all).len(), 5);
        assert!(!all.more);
        let capped = search(&providers, "x", sensitive(), 3);
        assert_eq!(rows(&capped), ["a.txt:0:[x]", "a.txt:1:[x]", "b.txt:0:[x]"]);
        assert!(capped.more);
        assert_eq!(search(&providers, "x", sensitive(), 0).files, []);
    }

    fn run_in(
        providers: &Arc<FileSystemProviderRegistry>,
        query: &TextQuery,
        unsaved: &HashMap<ResourceUri, String>,
        cancel: &Arc<AtomicBool>,
    ) -> Result<TextSearchResults, TextSearchError> {
        pollster::block_on(search_text(
            providers.clone(),
            "mem://t/",
            query,
            100,
            &IgnorePolicy::default(),
            unsaved,
            cancel,
        ))
    }

    #[test]
    fn unsaved_text_replaces_the_stored_file() {
        let providers = memory(&[("a.txt", b"stored needle\n"), ("b.txt", b"other\n")]);
        let query = TextQuery::new("needle", sensitive(), &FileFilter::default()).unwrap();
        let unsaved = HashMap::from([
            (
                ResourceUri::parse("mem://t/a.txt").unwrap(),
                "edited\nneedle again\n".to_owned(),
            ),
            (
                ResourceUri::parse("mem://t/b.txt").unwrap(),
                "no more\r\nneedle\n".to_owned(),
            ),
            (
                ResourceUri::parse("mem://t/new.txt").unwrap(),
                "needle in an unknown file".to_owned(),
            ),
        ]);
        let results = run_in(&providers, &query, &unsaved, &Arc::default()).unwrap();
        assert_eq!(
            rows(&results),
            ["a.txt:1:[needle] again", "b.txt:1:[needle]"]
        );
    }

    #[test]
    fn texts_without_files_are_searched_in_order_up_to_the_limit() {
        let query = TextQuery::new("needle", sensitive(), &FileFilter::default()).unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        let texts = || {
            [
                (1, "needle\nno\nneedle".to_owned()),
                (2, "none".to_owned()),
                (3, "a needle\r\n".to_owned()),
            ]
        };
        let (found, more) = search_texts(&query, texts(), 10, &cancel).unwrap();
        let lines = |found: &[(i32, Vec<TextSearchLine>)]| {
            found
                .iter()
                .map(|(key, lines)| (*key, lines.iter().map(|line| line.line).collect::<Vec<_>>()))
                .collect::<Vec<_>>()
        };
        assert_eq!(lines(&found), [(1, vec![0, 2]), (3, vec![0])]);
        assert!(!more);
        let (found, more) = search_texts(&query, texts(), 2, &cancel).unwrap();
        assert_eq!(lines(&found), [(1, vec![0, 2])]);
        assert!(more);
        let (found, more) = search_texts(&query, texts(), 3, &cancel).unwrap();
        assert_eq!(lines(&found).len(), 2);
        assert!(!more);
        let (found, more) = search_texts(&query, texts(), 1, &cancel).unwrap();
        assert_eq!(lines(&found), [(1, vec![0])]);
        assert!(more);
        let included = FileFilter {
            include: vec!["*.txt".into()],
            ..FileFilter::default()
        };
        let query = TextQuery::new("needle", sensitive(), &included).unwrap();
        assert_eq!(
            search_texts(&query, texts(), 10, &cancel),
            Ok((Vec::new(), false))
        );
        cancel.store(true, Ordering::Relaxed);
        let query = TextQuery::new("needle", sensitive(), &FileFilter::default()).unwrap();
        assert_eq!(
            search_texts(&query, texts(), 10, &cancel),
            Err(TextSearchError::Cancelled)
        );
    }

    #[test]
    fn a_cancelled_search_fails() {
        let providers = memory(&[("a.txt", b"needle\n")]);
        let query = TextQuery::new("needle", sensitive(), &FileFilter::default()).unwrap();
        let cancel = Arc::new(AtomicBool::new(true));
        assert_eq!(
            run_in(&providers, &query, &HashMap::new(), &cancel),
            Err(TextSearchError::Cancelled)
        );
    }

    /// A memory provider that counts the directories it enumerates.
    struct Counting {
        inner: MemoryFileSystemProvider,
        enumerated: AtomicUsize,
    }

    impl FileSystemProvider for Counting {
        fn normalize(&self, uri: ResourceUri) -> ProviderFuture<'_, ResourceUri> {
            self.inner.normalize(uri)
        }
        fn enumerate(&self, uri: ResourceUri) -> ProviderFuture<'_, Vec<ResourceEntry>> {
            self.enumerated.fetch_add(1, Ordering::Relaxed);
            self.inner.enumerate(uri)
        }
        fn read(&self, uri: ResourceUri) -> ProviderFuture<'_, ResourceFile> {
            self.inner.read(uri)
        }
        fn create(&self, uri: ResourceUri, bytes: Vec<u8>) -> ProviderFuture<'_, ResourceVersion> {
            self.inner.create(uri, bytes)
        }
        fn replace(
            &self,
            uri: ResourceUri,
            expected: ResourceVersion,
            bytes: Vec<u8>,
        ) -> ProviderFuture<'_, ResourceVersion> {
            self.inner.replace(uri, expected, bytes)
        }
        fn stat(&self, uri: ResourceUri) -> ProviderFuture<'_, ResourceStat> {
            self.inner.stat(uri)
        }
        fn create_directory(&self, uri: ResourceUri) -> ProviderFuture<'_, ()> {
            self.inner.create_directory(uri)
        }
        fn rename(&self, from: ResourceUri, to: ResourceUri) -> ProviderFuture<'_, ()> {
            self.inner.rename(from, to)
        }
        fn copy(&self, from: ResourceUri, to: ResourceUri) -> ProviderFuture<'_, ()> {
            self.inner.copy(from, to)
        }
        fn delete(&self, uri: ResourceUri, permanent: bool) -> ProviderFuture<'_, ()> {
            self.inner.delete(uri, permanent)
        }
    }

    #[test]
    fn a_capped_or_cancelled_search_stops_walking() {
        const DIRECTORIES: usize = 500;
        let inner = MemoryFileSystemProvider::new(ResourceUri::parse("mem://t/").unwrap()).unwrap();
        for n in 0..DIRECTORIES {
            let directory = format!("mem://t/d{n}");
            inner
                .seed_directory(ResourceUri::parse(&directory).unwrap())
                .unwrap();
            let file = ResourceUri::parse(&format!("{directory}/a.txt")).unwrap();
            inner.seed_file(file, b"needle\n").unwrap();
        }
        let provider = Arc::new(Counting {
            inner,
            enumerated: AtomicUsize::new(0),
        });
        let mut providers = FileSystemProviderRegistry::default();
        providers.register("mem", provider.clone()).unwrap();
        let providers = Arc::new(providers);
        let query = TextQuery::new("needle", sensitive(), &FileFilter::default()).unwrap();
        let search = |limit, cancel: bool| {
            provider.enumerated.store(0, Ordering::Relaxed);
            let found = pollster::block_on(search_text(
                providers.clone(),
                "mem://t/",
                &query,
                limit,
                &IgnorePolicy::default(),
                &HashMap::new(),
                &Arc::new(AtomicBool::new(cancel)),
            ));
            (found, provider.enumerated.load(Ordering::Relaxed))
        };

        let (found, enumerated) = search(usize::MAX, false);
        assert_eq!(found.unwrap().files.len(), DIRECTORIES);
        assert_eq!(enumerated, DIRECTORIES + 1);

        let (found, enumerated) = search(1, false);
        assert!(found.unwrap().more);
        assert!(enumerated < DIRECTORIES / 5, "{enumerated} enumerated");

        let (found, enumerated) = search(usize::MAX, true);
        assert_eq!(found, Err(TextSearchError::Cancelled));
        assert!(enumerated < DIRECTORIES / 5, "{enumerated} enumerated");
    }

    #[test]
    fn long_lines_are_cut_and_lose_the_matches_past_the_cut() {
        let long = format!("needle {}é needle", "x".repeat(MAX_LINE_BYTES));
        let only_far = format!("{} needle", "y".repeat(MAX_LINE_BYTES + 10));
        let providers = memory(&[("a.txt", long.as_bytes()), ("b.txt", only_far.as_bytes())]);
        let results = search(&providers, "needle", sensitive(), 100);
        assert_eq!(results.files.len(), 1);
        let line = &results.files[0].lines[0];
        assert_eq!(line.text.len(), MAX_LINE_BYTES);
        assert_eq!(line.ranges, vec![0..6]);
    }

    #[test]
    fn an_empty_query_matches_nothing() {
        let providers = memory(&[("a.txt", b"x\n")]);
        assert_eq!(
            search(&providers, "", FindOptions::default(), 100),
            TextSearchResults::default()
        );
    }
}
