//! Text search over the visible files below a directory.
//!
//! The provider visits the files, on several threads where it can, and each
//! file is matched line by line where it is visited. Files start in path order
//! and finish in any order, so a file's lines wait until every file before it
//! is done, and the search hands them over in path order. Matching agrees with
//! [`BufferModel::find`](crate::buffer::BufferModel::find): both run one
//! [`FindQuery`], but a file is scanned line by line, so no match spans lines.

use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap},
    ops::Range,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

use globset::{Glob, GlobSet, GlobSetBuilder};
use grep_matcher::LineTerminator;
use grep_searcher::{BinaryDetection, Searcher, SearcherBuilder, Sink, SinkMatch};

use super::{ignore::segments, parse, walk_batches};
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

/// One text search, over any number of directories.
pub struct TextSearch {
    pub query: TextQuery,
    /// The most lines to find.
    pub limit: usize,
    /// Text searched in place of a file's stored bytes.
    pub unsaved: Arc<HashMap<ResourceUri, String>>,
    /// Set to stop the search with [`TextSearchError::Cancelled`].
    pub cancel: Arc<AtomicBool>,
}

/// Runs `search` below the directory, as for [`search_text_in`], over the
/// files [`walk_batches`] finds. The whole directory is walked first.
pub async fn search_text(
    providers: Arc<FileSystemProviderRegistry>,
    uri: &str,
    policy: &super::IgnorePolicy,
    search: &TextSearch,
    sink: impl FnMut(TextSearchFile) + Send + 'static,
) -> Result<bool, TextSearchError> {
    let directory = providers.normalize(parse(uri)?).await?;
    let batches = walk_batches(providers.clone(), uri, policy, &search.cancel).await?;
    search_text_in(providers, &directory, batches, search, sink).await
}

/// Runs `search` over the files of `batches`, all below `directory` and in
/// path order. Each file with matching lines is handed to `sink` as soon as
/// every file before it is done, so files arrive in path order, on any thread
/// but one at a time. The lines are the first ones in path order, up to the
/// limit; returns whether more matched. Files that cannot be read and binary
/// files are skipped.
pub async fn search_text_in(
    providers: Arc<FileSystemProviderRegistry>,
    directory: &ResourceUri,
    batches: Vec<FileBatch>,
    search: &TextSearch,
    sink: impl FnMut(TextSearchFile) + Send + 'static,
) -> Result<bool, TextSearchError> {
    let Some(query) = search.query.query.clone() else {
        return Ok(false);
    };
    let provider = providers.provider(directory)?;
    let depth = segments(directory).len();
    let globs = search.query.globs.clone();
    let batches = batches.into_iter().filter_map(move |mut batch| {
        let mut parent = segments(&batch.directory)[depth..].join("/");
        if !parent.is_empty() {
            parent.push('/');
        }
        batch
            .names
            .retain(|name| globs.admits(&format!("{parent}{name}")));
        (!batch.names.is_empty()).then_some(batch)
    });
    let job = Arc::new(Job {
        scan: Scan {
            query,
            limit: search.limit,
        },
        depth,
        unsaved: search.unsaved.clone(),
        cancel: search.cancel.clone(),
        found: AtomicUsize::new(0),
        ordered: Mutex::new(Ordered {
            next: 0,
            done: BTreeMap::new(),
            room: search.limit,
            more: false,
            sink: Box::new(sink),
        }),
    });
    let visitor = job.clone();
    provider
        .visit_files(
            Box::new(batches),
            Arc::new(move |number, uri, file| visitor.visit(number, uri, file)),
        )
        .await?;
    if search.cancel.load(Ordering::Relaxed) {
        return Err(TextSearchError::Cancelled);
    }
    let more = job.ordered.lock().unwrap().more;
    Ok(more)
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
    let scan = Scan {
        query: matcher,
        limit,
    };
    let mut found = Vec::new();
    let mut kept = 0;
    let mut more = false;
    for (key, text) in texts {
        if cancel.load(Ordering::Relaxed) {
            return Err(TextSearchError::Cancelled);
        }
        let mut lines = scan.search(&mut text.as_bytes());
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

/// One search of a directory, shared by the threads that visit its files.
struct Job {
    scan: Scan,
    /// The segments of the searched directory.
    depth: usize,
    unsaved: Arc<HashMap<ResourceUri, String>>,
    /// Set to stop the search.
    cancel: Arc<AtomicBool>,
    /// The lines of the files done so far; no file starts once they pass the
    /// limit. Files start in path order, so the ones started then hold the
    /// first lines.
    found: AtomicUsize,
    ordered: Mutex<Ordered>,
}

impl Job {
    /// Searches the file `number` in path order, or what replaces its
    /// contents; whether the search goes on.
    fn visit(
        &self,
        number: usize,
        uri: &ResourceUri,
        file: Option<&mut dyn std::io::Read>,
    ) -> bool {
        let lines = match (self.unsaved.get(uri), file) {
            (Some(text), _) => self.scan.search(&mut text.as_bytes()),
            (None, Some(file)) => self.scan.search(file),
            (None, None) => Vec::new(),
        };
        let found = self.found.fetch_add(lines.len(), Ordering::Relaxed) + lines.len();
        let file = (!lines.is_empty()).then(|| TextSearchFile {
            uri: uri.clone(),
            path: segments(uri)[self.depth..].join("/"),
            lines,
        });
        self.ordered.lock().unwrap().finish(number, file);
        found <= self.scan.limit && !self.cancel.load(Ordering::Relaxed)
    }
}

/// Puts the files of a search back in path order.
struct Ordered {
    /// The first file that is not done.
    next: usize,
    /// The files done after `next`, `None` for one without matching lines.
    done: BTreeMap<usize, Option<TextSearchFile>>,
    /// How many more lines the sink takes.
    room: usize,
    /// Whether a line did not fit.
    more: bool,
    sink: Box<dyn FnMut(TextSearchFile) + Send>,
}

impl Ordered {
    /// Records that the file `number` is done, and hands over the files that
    /// no longer wait for another.
    fn finish(&mut self, number: usize, file: Option<TextSearchFile>) {
        self.done.insert(number, file);
        while let Some(file) = self.done.remove(&self.next) {
            self.next += 1;
            let Some(mut file) = file else { continue };
            if file.lines.len() > self.room {
                file.lines.truncate(self.room);
                self.more = true;
            }
            self.room -= file.lines.len();
            if !file.lines.is_empty() {
                (self.sink)(file);
            }
        }
    }
}

/// Finds the matching lines of one text at a time.
struct Scan {
    query: FindQuery,
    /// A text's search stops at the first line past this many.
    limit: usize,
}

impl Scan {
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
            scan: self,
            lines: Vec::new(),
        };
        SEARCHER.with_borrow_mut(|searcher| {
            let _ = searcher.search_reader(self.query.matcher(), file, &mut sink);
        });
        sink.lines
    }
}

struct Collect<'a> {
    scan: &'a Scan,
    lines: Vec<TextSearchLine>,
}

impl Sink for Collect<'_> {
    type Error = std::io::Error;

    fn matched(&mut self, _: &Searcher, found: &SinkMatch<'_>) -> Result<bool, Self::Error> {
        let bytes = found.bytes();
        let bytes = bytes.strip_suffix(b"\n").unwrap_or(bytes);
        let bytes = bytes.strip_suffix(b"\r").unwrap_or(bytes);
        let mut text = String::from_utf8_lossy(bytes).into_owned();
        let mut ranges = line_ranges(&self.scan.query, &text);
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
        Ok(self.lines.len() <= self.scan.limit)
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

    /// What a search handed over, in order, and whether more lines matched.
    #[derive(Debug, Default, Eq, PartialEq)]
    struct Found {
        files: Vec<TextSearchFile>,
        more: bool,
    }

    /// Runs `search` below `mem://t/`.
    fn run(
        providers: &Arc<FileSystemProviderRegistry>,
        search: &TextSearch,
    ) -> Result<Found, TextSearchError> {
        let (sender, files) = std::sync::mpsc::channel();
        let more = pollster::block_on(search_text(
            providers.clone(),
            "mem://t/",
            &IgnorePolicy::default(),
            search,
            move |file| sender.send(file).unwrap(),
        ))?;
        Ok(Found {
            files: files.try_iter().collect(),
            more,
        })
    }

    fn text_search(query: TextQuery, limit: usize) -> TextSearch {
        TextSearch {
            query,
            limit,
            unsaved: Arc::default(),
            cancel: Arc::default(),
        }
    }

    fn needle(limit: usize) -> TextSearch {
        let query = TextQuery::new("needle", sensitive(), &FileFilter::default()).unwrap();
        text_search(query, limit)
    }

    fn registry(provider: Arc<dyn FileSystemProvider>) -> Arc<FileSystemProviderRegistry> {
        let mut providers = FileSystemProviderRegistry::default();
        providers.register("mem", provider).unwrap();
        Arc::new(providers)
    }

    fn memory(files: &[(&str, &[u8])]) -> Arc<FileSystemProviderRegistry> {
        registry(Arc::new(memory_provider(files)))
    }

    fn memory_provider(files: &[(&str, &[u8])]) -> MemoryFileSystemProvider {
        let provider =
            MemoryFileSystemProvider::new(ResourceUri::parse("mem://t/").unwrap()).unwrap();
        for (path, bytes) in files {
            if let Some((directory, _)) = path.rsplit_once('/') {
                provider
                    .seed_directory(ResourceUri::parse(&format!("mem://t/{directory}")).unwrap())
                    .unwrap();
            }
            let uri = ResourceUri::parse(&format!("mem://t/{path}")).unwrap();
            provider.seed_file(uri, *bytes).unwrap();
        }
        provider
    }

    fn search(
        providers: &Arc<FileSystemProviderRegistry>,
        query: &str,
        options: FindOptions,
        limit: usize,
    ) -> Found {
        search_in(providers, query, options, &FileFilter::default(), limit)
    }

    fn search_in(
        providers: &Arc<FileSystemProviderRegistry>,
        query: &str,
        options: FindOptions,
        filter: &FileFilter,
        limit: usize,
    ) -> Found {
        let query = TextQuery::new(query, options, filter).unwrap();
        run(providers, &text_search(query, limit)).unwrap()
    }

    /// `path:line:text` for each matching line, with each match in brackets.
    fn rows(results: &Found) -> Vec<String> {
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

    #[test]
    fn what_a_directory_holds_comes_before_a_file_named_after_it() {
        let providers = memory(&[
            ("a.txt", b"x"),
            ("a/z.txt", b"x"),
            ("a/b/c.txt", b"x"),
            ("a/b.txt", b"x"),
            ("Z.txt", b"x"),
            ("b.txt", b"x"),
        ]);
        let paths = |found: Found| {
            found
                .files
                .into_iter()
                .map(|file| file.path)
                .collect::<Vec<_>>()
        };
        let expected = ["Z.txt", "a/b/c.txt", "a/b.txt", "a/z.txt", "a.txt", "b.txt"];
        assert_eq!(paths(search(&providers, "x", sensitive(), 100)), expected);
        assert_eq!(
            paths(search(&providers, "x", sensitive(), 3)),
            expected[..3]
        );
    }

    #[test]
    fn unsaved_text_replaces_the_stored_file() {
        let providers = memory(&[("a.txt", b"stored needle\n"), ("b.txt", b"other\n")]);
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
        let search = TextSearch {
            unsaved: Arc::new(unsaved),
            ..needle(100)
        };
        let results = run(&providers, &search).unwrap();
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
        let search = needle(100);
        search.cancel.store(true, Ordering::Relaxed);
        assert_eq!(run(&providers, &search), Err(TextSearchError::Cancelled));
    }

    /// Runs a needle search with `limit` over files `f0`, `f1`, ... that hold
    /// `lines` each and finish in the order of `finish`, which names every file
    /// that starts. `None` is a file that cannot be read. Returns what had
    /// been handed over after each finished file, as `path:line`, and whether
    /// more lines matched.
    fn finishing(
        lines: &[Option<&[u8]>],
        finish: &[usize],
        limit: usize,
    ) -> (Vec<Vec<String>>, bool) {
        let (sender, files) = std::sync::mpsc::channel::<TextSearchFile>();
        let job = Job {
            scan: Scan {
                query: needle(limit).query.query.unwrap(),
                limit,
            },
            depth: 0,
            unsaved: Arc::default(),
            cancel: Arc::default(),
            found: AtomicUsize::new(0),
            ordered: Mutex::new(Ordered {
                next: 0,
                done: BTreeMap::new(),
                room: limit,
                more: false,
                sink: Box::new(move |file| sender.send(file).unwrap()),
            }),
        };
        let mut steps = Vec::new();
        for &number in finish {
            let uri = ResourceUri::parse(&format!("mem://t/f{number}")).unwrap();
            match lines[number] {
                Some(mut bytes) => job.visit(number, &uri, Some(&mut bytes)),
                None => job.visit(number, &uri, None),
            };
            steps.push(
                files
                    .try_iter()
                    .flat_map(|file| {
                        file.lines
                            .iter()
                            .map(|line| format!("{}:{}", file.path, line.line))
                            .collect::<Vec<_>>()
                    })
                    .collect(),
            );
        }
        let more = job.ordered.lock().unwrap().more;
        (steps, more)
    }

    #[test]
    fn files_wait_for_the_ones_before_them() {
        let one: Option<&[u8]> = Some(b"needle");
        let (steps, more) = finishing(&[one, one, one, one], &[2, 0, 3, 1], 100);
        assert_eq!(
            steps,
            [vec![], vec!["f0:0"], vec![], vec!["f1:0", "f2:0", "f3:0"]]
        );
        assert!(!more);
    }

    #[test]
    fn files_without_matches_do_not_hold_back_later_ones() {
        let one: Option<&[u8]> = Some(b"needle");
        let files = [None, Some(&b"needle\0"[..]), Some(&b"other"[..]), one];
        let (steps, _) = finishing(&files, &[3, 2, 1, 0], 100);
        assert_eq!(steps, [vec![], vec![], vec![], vec!["f3:0"]]);
    }

    #[test]
    fn a_capped_search_keeps_the_first_lines_whatever_finishes_first() {
        let two: Option<&[u8]> = Some(b"needle\nneedle");
        let (steps, more) = finishing(&[two, two, two], &[2, 1, 0], 3);
        assert_eq!(steps, [vec![], vec![], vec!["f0:0", "f0:1", "f1:0"]]);
        assert!(more);
        let (steps, more) = finishing(&[two, two], &[1, 0], 4);
        assert_eq!(steps[1].len(), 4);
        assert!(!more);
    }

    /// A file that turns out to be binary after enough matching lines does not
    /// count towards the limit.
    #[test]
    fn a_binary_file_leaves_the_limit_to_later_files() {
        let mut binary = b"needle\n".repeat(20_000);
        binary.push(0);
        let providers = memory(&[("a.bin", &binary), ("b.txt", b"needle\n")]);
        let found = run(&providers, &needle(30_000)).unwrap();
        assert_eq!(rows(&found), ["b.txt:0:[needle]"]);
        assert!(!found.more);
    }

    #[test]
    fn unreadable_files_are_skipped_unless_they_have_unsaved_text() {
        let provider = memory_provider(&[("c.txt", b"needle")]);
        let directory = ResourceUri::parse("mem://t/").unwrap();
        let batches = vec![FileBatch {
            directory: directory.clone(),
            names: vec!["a.txt".into(), "b.txt".into(), "c.txt".into()],
        }];
        let search = TextSearch {
            unsaved: Arc::new(HashMap::from([(
                ResourceUri::parse("mem://t/b.txt").unwrap(),
                "needle in b".to_owned(),
            )])),
            ..needle(100)
        };
        let (sender, files) = std::sync::mpsc::channel();
        let more = pollster::block_on(search_text_in(
            registry(Arc::new(provider)),
            &directory,
            batches,
            &search,
            move |file| sender.send(file).unwrap(),
        ))
        .unwrap();
        let found = Found {
            files: files.try_iter().collect(),
            more,
        };
        assert_eq!(rows(&found), ["b.txt:0:[needle] in b", "c.txt:0:[needle]"]);
    }

    /// A memory provider that counts the directories it enumerates and the
    /// text files it reads.
    struct Counting {
        inner: MemoryFileSystemProvider,
        enumerated: AtomicUsize,
        read: AtomicUsize,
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
            // The walk also reads ignore rules.
            if uri.as_url().path().ends_with(".txt") {
                self.read.fetch_add(1, Ordering::Relaxed);
            }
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
    fn a_capped_or_cancelled_search_stops_early() {
        const DIRECTORIES: usize = 500;
        let paths = (0..DIRECTORIES)
            .map(|n| format!("d{n}/a.txt"))
            .collect::<Vec<_>>();
        let files = paths
            .iter()
            .map(|path| (path.as_str(), &b"needle\n"[..]))
            .collect::<Vec<_>>();
        let provider = Arc::new(Counting {
            inner: memory_provider(&files),
            enumerated: AtomicUsize::new(0),
            read: AtomicUsize::new(0),
        });
        let providers = registry(provider.clone());
        let read = || provider.read.swap(0, Ordering::Relaxed);
        let enumerated = || provider.enumerated.swap(0, Ordering::Relaxed);

        let found = run(&providers, &needle(usize::MAX)).unwrap();
        assert_eq!(found.files.len(), DIRECTORIES);
        assert_eq!((enumerated(), read()), (DIRECTORIES + 1, DIRECTORIES));

        assert!(run(&providers, &needle(1)).unwrap().more);
        assert_eq!(enumerated(), DIRECTORIES + 1);
        let started = read();
        assert!(started < DIRECTORIES / 5, "{started} read");

        // Cancelled by its first result.
        let search = needle(usize::MAX);
        let cancel = search.cancel.clone();
        let result = pollster::block_on(search_text(
            providers.clone(),
            "mem://t/",
            &IgnorePolicy::default(),
            &search,
            move |_| cancel.store(true, Ordering::Relaxed),
        ));
        assert_eq!(result, Err(TextSearchError::Cancelled));
        enumerated();
        let started = read();
        assert!(started < DIRECTORIES / 5, "{started} read");

        // Cancelled before the walk.
        assert_eq!(run(&providers, &search), Err(TextSearchError::Cancelled));
        let (walked, started) = (enumerated(), read());
        assert!(walked < DIRECTORIES / 5, "{walked} enumerated");
        assert!(started < DIRECTORIES / 5, "{started} read");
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
            Found::default()
        );
    }
}
