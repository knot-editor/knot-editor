//! Text objects from a language's `textobjects` query.
//!
//! Captures follow nvim-treesitter-textobjects: `@<object>.outer` is the
//! whole object and `@<object>.inner` its contents, for the objects of
//! [`TextObject`]. Captures starting with `_` are ignored. Several nodes a
//! match captures under one name make one range, from the first one's start
//! to the last one's end, so a pattern can span a body's statements or a
//! parameter with its comma. A match without an inner capture has no inner
//! range, and one without an outer capture uses its inner range. Every layer
//! contributes, so an injected `<script>` or code fence uses its own
//! language.

use std::ops::Range;

use tree_sitter::{Language, Query, QueryCursor};

use super::{Layer, StreamingIterator, SyntaxLanguageError, SyntaxQuery, SyntaxState, clamp};
use knot_core::buffer::TextSnapshot;

/// The objects a `textobjects` query can capture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TextObject {
    Function,
    Class,
    Parameter,
    Comment,
    Tag,
}

impl TextObject {
    /// Every object, in declaration order.
    pub const ALL: [TextObject; 5] = [
        Self::Function,
        Self::Class,
        Self::Parameter,
        Self::Comment,
        Self::Tag,
    ];

    /// The object's name in queries and the extension API.
    pub fn name(self) -> &'static str {
        match self {
            Self::Function => "function",
            Self::Class => "class",
            Self::Parameter => "parameter",
            Self::Comment => "comment",
            Self::Tag => "tag",
        }
    }

    /// The object a query or extension names.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|object| object.name() == name)
    }
}

/// One object in the text, as byte ranges.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextObjectMatch {
    pub outer: Range<usize>,
    /// `None` when the match has no contents, as an empty function body.
    pub inner: Option<Range<usize>>,
}

/// The positions of the objects before and after an offset.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextObjectNeighbors {
    /// The last start before the offset.
    pub previous_start: Option<usize>,
    /// The first start after the offset.
    pub next_start: Option<usize>,
    /// The last end, exclusive, before the offset.
    pub previous_end: Option<usize>,
    /// The first end, exclusive, after the offset.
    pub next_end: Option<usize>,
}

/// A compiled `textobjects` query.
pub struct TextObjectQuery {
    query: Query,
    /// What each capture is, by capture index; `None` for ignored captures.
    captures: Vec<Option<(TextObject, Part)>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Inner,
    Outer,
}

impl TextObjectQuery {
    /// Compile `source` against `grammar`; `None` when it has no patterns.
    pub(super) fn new(
        grammar: &Language,
        source: &str,
    ) -> Result<Option<Self>, SyntaxLanguageError> {
        let invalid = |message: String, row, column| SyntaxLanguageError::InvalidQuery {
            query: SyntaxQuery::TextObjects,
            message,
            row,
            column,
        };
        let query = Query::new(grammar, source)
            .map_err(|error| invalid(error.message, error.row, error.column))?;
        let captures = query
            .capture_names()
            .iter()
            .map(|name| {
                if name.starts_with('_') {
                    return Ok(None);
                }
                let parsed = name.split_once('.').and_then(|(object, part)| {
                    let part = match part {
                        "inner" => Part::Inner,
                        "outer" => Part::Outer,
                        _ => return None,
                    };
                    Some((TextObject::from_name(object)?, part))
                });
                parsed
                    .map(Some)
                    .ok_or_else(|| invalid(format!("unknown text object capture `{name}`"), 0, 0))
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok((query.pattern_count() > 0).then_some(Self { query, captures }))
    }
}

/// Every object in the text, by object.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct TextObjects {
    /// Indexed like [`TextObject::ALL`]: ordered by outer start, then
    /// outermost first, without repeated outer ranges.
    matches: [Vec<TextObjectMatch>; TextObject::ALL.len()],
    /// Whether some layer's query captures each object, indexed the same.
    defined: [bool; TextObject::ALL.len()],
}

impl TextObjects {
    /// Whether some parsed layer's query captures `object`, so its absence
    /// means there is none rather than that the language cannot tell.
    pub fn defines(&self, object: TextObject) -> bool {
        self.defined[object as usize]
    }

    /// The matches of `object` whose outer range holds `range`, innermost
    /// first. An empty range holds at an offset inside the outer range,
    /// not at its end.
    pub fn enclosing(&self, object: TextObject, range: Range<usize>) -> Vec<TextObjectMatch> {
        let mut enclosing: Vec<TextObjectMatch> = self.matches[object as usize]
            .iter()
            .take_while(|found| found.outer.start <= range.start)
            .filter(|found| {
                range.end <= found.outer.end && (!range.is_empty() || range.start < found.outer.end)
            })
            .cloned()
            .collect();
        enclosing.sort_by_key(|found| found.outer.len());
        enclosing
    }

    /// The starts and ends of `object`'s outer ranges nearest `offset`.
    pub fn neighbors(&self, object: TextObject, offset: usize) -> TextObjectNeighbors {
        let matches = &self.matches[object as usize];
        let starts = matches.iter().map(|found| found.outer.start);
        let ends = matches.iter().map(|found| found.outer.end);
        TextObjectNeighbors {
            previous_start: starts.clone().filter(|&start| start < offset).max(),
            next_start: starts.filter(|&start| start > offset).min(),
            previous_end: ends.clone().filter(|&end| end < offset).max(),
            next_end: ends.filter(|&end| end > offset).min(),
        }
    }
}

impl SyntaxState {
    /// Every object the `textobjects` queries of every layer capture.
    pub fn text_objects(&self, text: &TextSnapshot) -> TextObjects {
        let mut objects = TextObjects::default();
        collect(&self.root, text, &mut objects);
        for matches in &mut objects.matches {
            matches.sort_by_key(|found| (found.outer.start, std::cmp::Reverse(found.outer.end)));
            // Patterns may capture the same object separately; the first
            // with contents gives them.
            matches.dedup_by(|later, kept| {
                let same = later.outer == kept.outer;
                if same && kept.inner.is_none() {
                    kept.inner = later.inner.take();
                }
                same
            });
        }
        objects
    }
}

/// Push the matches of `layer` and its injections.
fn collect(layer: &Layer, text: &TextSnapshot, objects: &mut TextObjects) {
    if let (Some(query), Some(tree)) = (&layer.language.textobjects, &layer.tree) {
        for (object, _) in query.captures.iter().flatten() {
            objects.defined[*object as usize] = true;
        }
        let mut cursor = QueryCursor::new();
        let node_text = |node: tree_sitter::Node| {
            text.chunks(clamp(node.byte_range(), text))
                .map(str::as_bytes)
        };
        let mut matches = cursor.matches(&query.query, tree.root_node(), node_text);
        while let Some(found) = matches.next() {
            // The outer and inner span of each object the match captures.
            let mut spans: Vec<(TextObject, Option<Range<usize>>, Option<Range<usize>>)> =
                Vec::new();
            for capture in found.captures() {
                let Some((object, part)) = query.captures[capture.index as usize] else {
                    continue;
                };
                let range = clamp(capture.node.byte_range(), text);
                let index = match spans.iter().position(|(seen, ..)| *seen == object) {
                    Some(index) => index,
                    None => {
                        spans.push((object, None, None));
                        spans.len() - 1
                    }
                };
                let (_, outer, inner) = &mut spans[index];
                let span = match part {
                    Part::Outer => outer,
                    Part::Inner => inner,
                };
                *span = Some(match span.take() {
                    Some(span) => span.start.min(range.start)..span.end.max(range.end),
                    None => range,
                });
            }
            for (object, outer, inner) in spans {
                let Some(outer) = outer.or_else(|| inner.clone()) else {
                    continue;
                };
                objects.matches[object as usize].push(TextObjectMatch { outer, inner });
            }
        }
    }
    for injection in &layer.injections {
        collect(&layer.current(injection), text, objects);
    }
}

#[cfg(test)]
mod tests;
