//! Text search over the visible files below a directory.
//!
//! The provider visits the files, on several threads where it can, and each
//! file is matched line by line where it is visited. Matching agrees with
//! [`BufferModel::find`](crate::buffer::BufferModel::find) as far as a
//! line-oriented search allows: the same case folding, and whole words by the
//! editor's word classes, but no match spans lines.

use std::{
    cell::RefCell,
    ops::Range,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

use globset::{Glob, GlobSet, GlobSetBuilder};
use grep_matcher::{LineTerminator, Matcher};
use grep_regex::{RegexMatcher, RegexMatcherBuilder};
use grep_searcher::{BinaryDetection, Searcher, SearcherBuilder, Sink, SinkMatch};

use super::{ignore::segments, parse, walk};
use crate::{
    buffer::bounded,
    filesystem::{FileSystemProviderRegistry, ResourceEntry, ResourceError},
    resource::ResourceUri,
};

/// How a text search matches and which files it reads.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct TextSearchOptions {
    /// Compare characters exactly; otherwise by their simple case fold.
    pub case_sensitive: bool,
    /// Accept a match only at word boundaries, by the editor's word classes.
    pub whole_word: bool,
    /// Read the query as a Rust `regex` pattern; `^` and `$` match at line
    /// boundaries, and a pattern that needs a line break is invalid.
    pub regex: bool,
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
    /// The line without its terminator, invalid UTF-8 replaced.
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

/// A compiled query and file filter.
pub struct TextQuery {
    /// `None` for an empty query, which matches nothing.
    matcher: Option<RegexMatcher>,
    whole_word: bool,
    include: Option<GlobSet>,
    exclude: Option<GlobSet>,
}

impl TextQuery {
    pub fn new(query: &str, options: &TextSearchOptions) -> Result<Self, TextSearchError> {
        let matcher = if query.is_empty() {
            None
        } else {
            let matcher = RegexMatcherBuilder::new()
                .case_insensitive(!options.case_sensitive)
                .fixed_strings(!options.regex)
                .crlf(true)
                .build(query)
                .map_err(|error| TextSearchError::InvalidQuery(error.to_string()))?;
            Some(matcher)
        };
        Ok(Self {
            matcher,
            whole_word: options.whole_word,
            include: globs(&options.include)?,
            exclude: globs(&options.exclude)?,
        })
    }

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
fn line_ranges(matcher: &RegexMatcher, whole_word: bool, text: &str) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    let _ = matcher.find_iter(text.as_bytes(), |found| {
        if !whole_word || bounded(text, found.start(), found.end(), None, None) {
            ranges.push(found.start()..found.end());
        }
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

/// The lines below the directory that match `query`, up to `limit`, over the
/// files [`walk`] finds.
pub async fn search_text(
    providers: Arc<FileSystemProviderRegistry>,
    uri: &str,
    query: &TextQuery,
    limit: usize,
    policy: &super::IgnorePolicy,
) -> Result<TextSearchResults, TextSearchError> {
    let directory = providers.normalize(parse(uri)?).await?;
    let files = walk(providers.clone(), uri, policy).await?;
    search_text_in(providers, &directory, files, query, limit).await
}

/// The lines of `files`, all below `directory`, that match `query`, up to
/// `limit`. Files that cannot be read and binary files are skipped.
pub async fn search_text_in(
    providers: Arc<FileSystemProviderRegistry>,
    directory: &ResourceUri,
    files: Vec<ResourceEntry>,
    query: &TextQuery,
    limit: usize,
) -> Result<TextSearchResults, TextSearchError> {
    let Some(matcher) = query.matcher.clone() else {
        return Ok(TextSearchResults::default());
    };
    let provider = providers.provider(directory)?;
    let depth = segments(directory).len();
    let uris = files
        .into_iter()
        .filter(|file| query.admits(&segments(&file.uri)[depth..].join("/")))
        .map(|file| file.uri)
        .collect();
    let job = Arc::new(Job {
        matcher,
        whole_word: query.whole_word,
        found: AtomicUsize::new(0),
        limit,
        files: Mutex::new(Vec::new()),
    });
    let visitor = job.clone();
    provider
        .visit_files(
            uris,
            Arc::new(move |uri, bytes| {
                let lines = visitor.search(bytes);
                if !lines.is_empty() {
                    let path = segments(uri)[depth..].join("/");
                    visitor.files.lock().unwrap().push(TextSearchFile {
                        uri: uri.clone(),
                        path,
                        lines,
                    });
                }
                visitor.found.load(Ordering::Relaxed) <= visitor.limit
            }),
        )
        .await?;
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

/// One search, shared by the threads that visit its files.
struct Job {
    matcher: RegexMatcher,
    whole_word: bool,
    /// The lines found so far by every worker; searching stops past `limit`.
    found: AtomicUsize,
    limit: usize,
    files: Mutex<Vec<TextSearchFile>>,
}

impl Job {
    fn search(&self, bytes: &[u8]) -> Vec<TextSearchLine> {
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
            let _ = searcher.search_slice(&self.matcher, bytes, &mut sink);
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
        let text = String::from_utf8_lossy(bytes).into_owned();
        let ranges = line_ranges(&job.matcher, job.whole_word, &text);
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
    use crate::{files::IgnorePolicy, filesystem::MemoryFileSystemProvider};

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
        options: TextSearchOptions,
        limit: usize,
    ) -> TextSearchResults {
        let query = TextQuery::new(query, &options).unwrap();
        pollster::block_on(search_text(
            providers.clone(),
            "mem://t/",
            &query,
            limit,
            &IgnorePolicy::default(),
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

    fn sensitive() -> TextSearchOptions {
        TextSearchOptions {
            case_sensitive: true,
            ..TextSearchOptions::default()
        }
    }

    #[test]
    fn literal_matches_fold_case_unless_sensitive() {
        let providers = memory(&[
            ("a.txt", b"Foo foo\nnone\r\nFOO.*\n"),
            ("b/c.txt", "ſtraße".as_bytes()),
        ]);
        assert_eq!(
            rows(&search(
                &providers,
                "foo",
                TextSearchOptions::default(),
                100
            )),
            ["a.txt:0:[Foo] [foo]", "a.txt:2:[FOO].*"]
        );
        assert_eq!(
            rows(&search(&providers, "foo", sensitive(), 100)),
            ["a.txt:0:Foo [foo]"]
        );
        assert_eq!(
            rows(&search(
                &providers,
                "O.*",
                TextSearchOptions::default(),
                100
            )),
            ["a.txt:2:FO[O.*]"]
        );
        assert_eq!(
            rows(&search(
                &providers,
                "STRASSE",
                TextSearchOptions::default(),
                100
            )),
            Vec::<String>::new()
        );
        assert_eq!(
            rows(&search(
                &providers,
                "Stra",
                TextSearchOptions::default(),
                100
            )),
            ["b/c.txt:0:[ſtra]ße"]
        );
        let results = search(&providers, "foo", sensitive(), 100);
        assert_eq!(results.files[0].uri.to_string(), "mem://t/a.txt");
    }

    #[test]
    fn whole_words_follow_the_editor_word_classes() {
        let providers = memory(&[("a.txt", b"err errno $err err$ my_err err-1\n")]);
        let options = TextSearchOptions {
            whole_word: true,
            ..sensitive()
        };
        assert_eq!(
            rows(&search(&providers, "err", options.clone(), 100)),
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
        let options = TextSearchOptions {
            regex: true,
            ..sensitive()
        };
        assert_eq!(
            rows(&search(&providers, r"^fn\s+\w+", options.clone(), 100)),
            ["a.txt:0:[fn main]() {}", "a.txt:1:[fn  helper]()"]
        );
        assert_eq!(
            rows(&search(&providers, r"\{\}$", options.clone(), 100)),
            ["a.txt:0:fn main() [{}]"]
        );
        assert!(matches!(
            TextQuery::new("(", &options),
            Err(TextSearchError::InvalidQuery(_))
        ));
        assert!(matches!(
            TextQuery::new(r"a\nb", &options),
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
            let options = TextSearchOptions {
                include: include.iter().map(|glob| glob.to_string()).collect(),
                exclude: exclude.iter().map(|glob| glob.to_string()).collect(),
                ..TextSearchOptions::default()
            };
            search(&providers, "x", options, 100)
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
                &TextSearchOptions {
                    include: vec!["a[".into()],
                    ..TextSearchOptions::default()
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
    fn an_empty_query_matches_nothing() {
        let providers = memory(&[("a.txt", b"x\n")]);
        assert_eq!(
            search(&providers, "", TextSearchOptions::default(), 100),
            TextSearchResults::default()
        );
    }
}
