//! The compiled query that buffer find and file search share.
//!
//! One pattern and [`FindOptions`] compile to one grep-regex matcher. Buffers
//! compile it so a regular expression can span lines; files compile it for
//! grep-searcher's line-oriented scan, where a pattern that needs a line break
//! is invalid.

use std::ops::Range;

use grep_matcher::Matcher;
use grep_regex::{RegexMatcher, RegexMatcherBuilder};

use crate::editor::{WordClass, word_class};

/// How a search compares text with its query.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct FindOptions {
    /// Compare characters exactly; otherwise by their simple case fold.
    pub case_sensitive: bool,
    /// Accept a match only at word boundaries, by the editor's word classes.
    pub whole_word: bool,
    /// Read the query as a Rust `regex` pattern in multi-line mode: `^` and
    /// `$` match at line boundaries and, in a buffer, `\n` matches across
    /// lines. Otherwise the query is literal text.
    pub regex: bool,
    /// Keep at most one match starting on each line. After a match spanning
    /// lines, the line it ends on is a candidate again, past the match's end.
    pub per_line: bool,
}

/// A compiled query.
#[derive(Clone)]
pub struct FindQuery {
    matcher: RegexMatcher,
    options: FindOptions,
}

impl FindQuery {
    /// The query for matching text held in a buffer, or `None` for an empty
    /// pattern, which matches nothing. The error is the parser's message.
    pub fn for_buffer(pattern: &str, options: FindOptions) -> Result<Option<Self>, String> {
        Self::build(pattern, options, false)
    }

    /// The query for matching the lines of a file, with the same result as
    /// [`Self::for_buffer`]. A pattern that needs a line break is invalid.
    pub fn for_files(pattern: &str, options: FindOptions) -> Result<Option<Self>, String> {
        Self::build(pattern, options, true)
    }

    fn build(pattern: &str, options: FindOptions, files: bool) -> Result<Option<Self>, String> {
        if pattern.is_empty() {
            return Ok(None);
        }
        let matcher = RegexMatcherBuilder::new()
            .case_insensitive(!options.case_sensitive)
            .fixed_strings(!options.regex)
            .multi_line(true)
            .crlf(files)
            .build(pattern)
            .map_err(|error| error.to_string())?;
        Ok(Some(Self { matcher, options }))
    }

    pub(crate) fn matcher(&self) -> &RegexMatcher {
        &self.matcher
    }

    /// Call `visit` with each non-overlapping match of the query that lies
    /// inside `span` of `text`, in order, until it returns `false`. The text
    /// outside the span is context for anchors and word boundaries only, and a
    /// match cannot run past the span. Empty matches are kept, except one
    /// that starts where the previous match ended. Whole words and `per_line`
    /// filter the matches.
    pub fn visit(
        &self,
        text: &str,
        span: Range<usize>,
        mut visit: impl FnMut(Range<usize>) -> bool,
    ) {
        let mut lines = PerLine::new(self.options);
        let mut at = span.start;
        let mut previous_end = None;
        while at <= span.end {
            let Ok(Some(found)) = self.matcher.find_at(text.as_bytes(), at) else {
                return;
            };
            let (start, end) = (found.start(), found.end());
            if end > span.end {
                return;
            }
            at = if start == end {
                end + text[end..].chars().next().map_or(1, char::len_utf8)
            } else {
                end
            };
            if start == end && previous_end == Some(start) {
                continue;
            }
            previous_end = Some(end);
            if self.options.whole_word && !bounded(text, start, end) {
                continue;
            }
            if !lines.accepts(text, start, end) {
                continue;
            }
            if !visit(start..end) {
                return;
            }
        }
    }
}

/// Whether the match `start..end` of `text` sits at word boundaries. A match
/// edge that is not itself a word character is a boundary.
fn bounded(text: &str, start: usize, end: usize) -> bool {
    let is_word = |character: char| word_class(character) == WordClass::Word;
    let first = text[start..].chars().next();
    let last = text[..end].chars().next_back();
    let previous = text[..start].chars().next_back();
    let next = text[end..].chars().next();
    let left = !first.is_some_and(is_word) || !previous.is_some_and(is_word);
    let right = !last.is_some_and(is_word) || !next.is_some_and(is_word);
    left && right
}

/// Which matches `per_line` keeps.
struct PerLine {
    enabled: bool,
    /// Matches starting before this offset of the searched text are dropped.
    skip_before: usize,
}

impl PerLine {
    fn new(options: FindOptions) -> Self {
        Self {
            enabled: options.per_line,
            skip_before: 0,
        }
    }

    /// Whether the match `start..end` of `text` is kept; a kept match moves
    /// the next candidate to the next line, or past its end when it spans
    /// lines.
    fn accepts(&mut self, text: &str, start: usize, end: usize) -> bool {
        if !self.enabled {
            return true;
        }
        if start < self.skip_before {
            return false;
        }
        self.skip_before = if text[start..end].contains('\n') {
            end
        } else {
            text[start..]
                .find('\n')
                .map_or(text.len(), |newline| start + newline + 1)
        };
        true
    }
}
