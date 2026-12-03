//! Literal and regular-expression text search over a buffer.

use std::ops::Range;

use grep_matcher::{Captures, Matcher};
use knot_protocol::ByteRange;
use regex_automata::util::interpolate;

use super::{
    BufferAccessError, BufferModel,
    query::{FindOptions, FindQuery},
};

/// The most matches one search returns, whatever limit it asks for.
pub const MAX_FIND_MATCHES: usize = 100_000;

/// Why a search failed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FindError {
    Access(BufferAccessError),
    /// The regular expression did not parse; carries the parser's message.
    InvalidQuery(String),
}

impl From<BufferAccessError> for FindError {
    fn from(error: BufferAccessError) -> Self {
        Self::Access(error)
    }
}

/// The edits of a replacement and whether more matches followed the last.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Replacements {
    pub edits: Vec<knot_protocol::TextEdit>,
    pub more: bool,
}

/// What a replacement did.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReplaceOutcome {
    /// The matches replaced.
    pub count: usize,
    /// Whether more matches followed the last replaced.
    pub more: bool,
    /// Whether the text, and so the revision, changed: not when every
    /// replacement equals its match.
    pub changed: bool,
}

/// The matches of a search in order, and whether more followed the last.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FindMatches {
    pub ranges: Vec<Range<usize>>,
    pub more: bool,
}

impl BufferModel {
    /// The non-overlapping matches of `query` inside `range` (the whole
    /// buffer when absent), up to `limit` capped at [`MAX_FIND_MATCHES`].
    /// Matches lie wholly inside the range, and a whole-word match is judged
    /// against the buffer text around the range, not its edges; so are the
    /// anchors and word boundaries of a regular expression, whose empty
    /// matches are kept. An empty query matches nothing.
    pub fn find(
        &self,
        query: &str,
        options: FindOptions,
        range: Option<ByteRange>,
        limit: usize,
    ) -> Result<FindMatches, FindError> {
        let range = self.checked_range(range.unwrap_or(ByteRange {
            start_byte_offset: 0,
            end_byte_offset: self.len(),
        }))?;
        let limit = limit.min(MAX_FIND_MATCHES);
        let mut found = FindMatches {
            ranges: Vec::new(),
            more: false,
        };
        let Some(query) = FindQuery::for_buffer(query, options).map_err(FindError::InvalidQuery)?
        else {
            return Ok(found);
        };
        if limit == 0 {
            return Ok(found);
        }
        let (window_start, text, span) = self.window(&range);
        query.visit(&text, span, |matched| {
            if found.ranges.len() == limit {
                found.more = true;
                return false;
            }
            found
                .ranges
                .push(window_start + matched.start..window_start + matched.end);
            true
        });
        Ok(found)
    }

    /// The text of `range` with one character of context on each side, which
    /// is all an anchor or a word boundary can look at: where it starts in
    /// the buffer, the text, and `range` within it.
    fn window(&self, range: &Range<usize>) -> (usize, String, Range<usize>) {
        let start = range.start - self.char_before(range.start).map_or(0, char::len_utf8);
        let end = range.end + self.char_after(range.end).map_or(0, char::len_utf8);
        (
            start,
            self.read(start..end),
            range.start - start..range.end - start,
        )
    }

    /// The edits that replace the non-overlapping matches of `query` inside
    /// `range` (the whole buffer when absent) with `replacement`, up to
    /// `limit` capped at [`MAX_FIND_MATCHES`]; matching is [`Self::find`]'s.
    /// A literal query inserts the replacement as typed. A pattern expands
    /// `$1`, `${name}` and `$$` from the match's groups, and `\n`, `\t` and
    /// `\\` to a line break, a tab and a backslash; `\u` and `\l` change the
    /// next character to upper or lower case, `\U` and `\L` everything up to
    /// `\E` or `\e` (or the replacement's end), over literal text and
    /// expanded groups alike. The edits are ascending
    /// and disjoint, in the buffer's current coordinates.
    pub fn replace_matches(
        &self,
        query: &str,
        replacement: &str,
        options: FindOptions,
        range: Option<ByteRange>,
        limit: usize,
    ) -> Result<Replacements, FindError> {
        if !options.regex {
            let found = self.find(query, options, range, limit)?;
            return Ok(Replacements {
                edits: found
                    .ranges
                    .into_iter()
                    .map(|range| edit(range, replacement.to_owned()))
                    .collect(),
                more: found.more,
            });
        }

        let range = self.checked_range(range.unwrap_or(ByteRange {
            start_byte_offset: 0,
            end_byte_offset: self.len(),
        }))?;
        let limit = limit.min(MAX_FIND_MATCHES);
        let mut replaced = Replacements {
            edits: Vec::new(),
            more: false,
        };
        if query.is_empty() {
            return Ok(replaced);
        }
        let Some(query) = FindQuery::for_buffer(query, options).map_err(FindError::InvalidQuery)?
        else {
            return Ok(replaced);
        };
        if limit == 0 {
            return Ok(replaced);
        }
        let template = parse_template(replacement);
        let (window_start, text, span) = self.window(&range);
        let matcher = query.matcher();
        let mut captures = matcher
            .new_captures()
            .map_err(|error| FindError::InvalidQuery(error.to_string()))?;
        query.visit(&text, span, |matched| {
            if replaced.edits.len() == limit {
                replaced.more = true;
                return false;
            }
            if matcher
                .captures_at(text.as_bytes(), matched.start, &mut captures)
                .is_err()
            {
                return false;
            }
            let expanded = expand(&template, matcher, &captures, &text);
            replaced.edits.push(edit(
                window_start + matched.start..window_start + matched.end,
                expanded,
            ));
            true
        });
        Ok(replaced)
    }

    /// Replace the matches [`Self::replace_matches`] finds as one commit that
    /// the revision check `if_revision` (the current one when absent) guards;
    /// the buffer is untouched when nothing matches.
    pub fn find_and_replace(
        &mut self,
        query: &str,
        replacement: &str,
        options: FindOptions,
        range: Option<ByteRange>,
        limit: usize,
        if_revision: Option<u64>,
    ) -> Result<ReplaceOutcome, FindError> {
        let if_revision = if_revision.unwrap_or(self.revision());
        if if_revision != self.revision() {
            return Err(BufferAccessError::RevisionConflict.into());
        }
        let replaced = self.replace_matches(query, replacement, options, range, limit)?;
        let count = replaced.edits.len();
        let changed = self.apply_edits(&replaced.edits, if_revision)?;
        Ok(ReplaceOutcome {
            count,
            more: replaced.more,
            changed,
        })
    }

    fn char_before(&self, offset: usize) -> Option<char> {
        let mut start = offset.checked_sub(1)?;
        while !self.is_char_boundary(start) {
            start -= 1;
        }
        self.read(start..offset).chars().next()
    }

    fn char_after(&self, offset: usize) -> Option<char> {
        if offset >= self.len() {
            return None;
        }
        let mut end = offset + 1;
        while !self.is_char_boundary(end) {
            end += 1;
        }
        self.read(offset..end).chars().next()
    }
}

fn edit(range: Range<usize>, text: String) -> knot_protocol::TextEdit {
    knot_protocol::TextEdit {
        range: ByteRange {
            start_byte_offset: range.start,
            end_byte_offset: range.end,
        },
        text,
    }
}

/// A part of a replacement template.
enum Piece {
    /// Text with `$` references still to expand.
    Text(String),
    /// A case escape.
    Case(char),
}

/// `replacement` split at its case escapes, with `\n`, `\t` and `\\` replaced
/// by their characters; any other backslash stays.
fn parse_template(replacement: &str) -> Vec<Piece> {
    let mut pieces = Vec::new();
    let mut text = String::with_capacity(replacement.len());
    let mut characters = replacement.chars().peekable();
    while let Some(character) = characters.next() {
        let escaped = match (character, characters.peek()) {
            ('\\', Some('n')) => '\n',
            ('\\', Some('t')) => '\t',
            ('\\', Some('\\')) => '\\',
            ('\\', Some(&case @ ('u' | 'U' | 'l' | 'L' | 'e' | 'E'))) => {
                characters.next();
                if !text.is_empty() {
                    pieces.push(Piece::Text(std::mem::take(&mut text)));
                }
                pieces.push(Piece::Case(case));
                continue;
            }
            _ => {
                text.push(character);
                continue;
            }
        };
        characters.next();
        text.push(escaped);
    }
    if !text.is_empty() {
        pieces.push(Piece::Text(text));
    }
    pieces
}

/// The replacement for one match: the template with its groups expanded and
/// its case escapes applied.
fn expand(
    template: &[Piece],
    matcher: &grep_regex::RegexMatcher,
    captures: &grep_regex::RegexCaptures,
    text: &str,
) -> String {
    let mut expanded = String::new();
    let mut next: Option<char> = None;
    let mut rest: Option<char> = None;
    for piece in template {
        let piece = match piece {
            Piece::Case(case) => {
                match case {
                    'u' | 'l' => next = Some(*case),
                    'U' | 'L' => rest = Some(*case),
                    _ => rest = None,
                }
                continue;
            }
            Piece::Text(piece) => piece,
        };
        let mut part = String::new();
        interpolate::string(
            piece,
            |index, dst| {
                if let Some(group) = captures.get(index) {
                    dst.push_str(&text[group.start()..group.end()]);
                }
            },
            |name| matcher.capture_index(name),
            &mut part,
        );
        for character in part.chars() {
            match next.take().or(rest) {
                Some('u' | 'U') => expanded.extend(character.to_uppercase()),
                Some(_) => expanded.extend(character.to_lowercase()),
                None => expanded.push(character),
            }
        }
    }
    expanded
}
