//! Which spaces and tabs of a row an editor marks when it renders whitespace.

use std::ops::Range;

/// How much whitespace an editor marks; each mode shows what the previous one
/// shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum RenderWhitespace {
    None,
    /// Whitespace inside the selection.
    Selection,
    /// Trailing whitespace, plus whitespace inside the selection.
    #[default]
    Trailing,
    /// Every space and tab.
    All,
}

impl RenderWhitespace {
    /// The setting value that names this mode.
    pub fn name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Selection => "selection",
            Self::Trailing => "trailing",
            Self::All => "all",
        }
    }

    /// The mode a setting value names; unknown values mark nothing.
    pub fn parse(value: &str) -> Self {
        match value {
            "selection" => Self::Selection,
            "trailing" => Self::Trailing,
            "all" => Self::All,
            _ => Self::None,
        }
    }
}

/// The kind of character a marker stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WhitespaceKind {
    Space,
    Tab,
}

/// Where a line's trailing whitespace starts, as a byte offset into `line`.
/// A whitespace-only line is all trailing.
pub fn trailing_whitespace_start(line: &str) -> usize {
    line.strip_suffix('\r')
        .unwrap_or(line)
        .trim_end_matches([' ', '\t'])
        .len()
}

/// One character to mark.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WhitespaceMark {
    /// Its bytes in the line.
    pub range: Range<usize>,
    pub kind: WhitespaceKind,
    /// Whether it is part of the line's trailing whitespace, which the view
    /// highlights.
    pub trailing: bool,
}

/// The characters of a row to mark, as byte ranges of its line. `text` is the
/// row's text, which starts at byte `range.start` of the line;
/// `trailing_start` is where the line's trailing whitespace starts and
/// `selection` the part of the line the selection covers on this row.
pub fn whitespace_marks(
    text: &str,
    range: &Range<usize>,
    trailing_start: usize,
    selection: Option<Range<usize>>,
    mode: RenderWhitespace,
) -> Vec<WhitespaceMark> {
    if mode == RenderWhitespace::None {
        return Vec::new();
    }
    text.bytes()
        .enumerate()
        .filter_map(|(offset, byte)| {
            let kind = match byte {
                b' ' => WhitespaceKind::Space,
                b'\t' => WhitespaceKind::Tab,
                _ => return None,
            };
            let at = range.start + offset;
            let selected = selection.as_ref().is_some_and(|s| s.contains(&at));
            // Each mode shows what the previous one shows.
            let trailing = mode >= RenderWhitespace::Trailing && at >= trailing_start;
            let shown = (mode >= RenderWhitespace::Selection && selected)
                || trailing
                || mode == RenderWhitespace::All;
            shown.then_some(WhitespaceMark {
                range: at..at + 1,
                kind,
                trailing,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use RenderWhitespace::{All, Selection, Trailing};
    use WhitespaceKind::*;

    fn marks(
        text: &str,
        range: Range<usize>,
        selection: Option<Range<usize>>,
        mode: RenderWhitespace,
    ) -> Vec<(usize, WhitespaceKind)> {
        let line_trailing = trailing_whitespace_start(text);
        whitespace_marks(text, &range, line_trailing, selection, mode)
            .into_iter()
            .map(|mark| (mark.range.start, mark.kind))
            .collect()
    }

    fn starts(marks: Vec<WhitespaceMark>) -> Vec<(usize, WhitespaceKind)> {
        marks.into_iter().map(|m| (m.range.start, m.kind)).collect()
    }

    #[test]
    fn only_trailing_marks_are_flagged() {
        let marks = whitespace_marks(" a ", &(0..3), 2, None, All);
        assert_eq!(
            marks.iter().map(|m| m.trailing).collect::<Vec<_>>(),
            [false, true]
        );
        let marks = whitespace_marks(" a ", &(0..3), 2, Some(0..3), Selection);
        assert!(marks.iter().all(|m| !m.trailing));
    }

    #[test]
    fn none_marks_nothing() {
        assert!(marks(" a\t ", 0..4, Some(0..4), RenderWhitespace::None).is_empty());
    }

    #[test]
    fn all_marks_spaces_and_tabs() {
        assert_eq!(
            marks("\ta b ", 0..5, None, All),
            [(0, Tab), (2, Space), (4, Space)]
        );
    }

    #[test]
    fn trailing_marks_only_the_end() {
        assert_eq!(
            marks("a b \t", 0..5, None, Trailing),
            [(3, Space), (4, Tab)]
        );
    }

    #[test]
    fn whitespace_only_line_is_all_trailing() {
        assert_eq!(marks("  \t", 0..3, None, Trailing).len(), 3);
    }

    #[test]
    fn carriage_return_does_not_hide_trailing_whitespace() {
        assert_eq!(trailing_whitespace_start("a  \r"), 1);
    }

    #[test]
    fn selection_marks_inside_whitespace_only() {
        assert_eq!(marks(" a b ", 0..5, Some(1..4), Selection), [(2, Space)]);
    }

    #[test]
    fn trailing_adds_the_selection() {
        assert_eq!(
            marks(" a b ", 0..5, Some(0..2), Trailing),
            [(0, Space), (4, Space)]
        );
    }

    #[test]
    fn wrapped_row_inside_trailing_whitespace_is_all_trailing() {
        // The line is "ab    ": the second row "  " starts inside the trailing run.
        assert_eq!(
            starts(whitespace_marks("  ", &(4..6), 2, None, Trailing)),
            [(4, Space), (5, Space)]
        );
        // A first row ending inside it marks only its trailing part.
        assert_eq!(
            starts(whitespace_marks("ab  ", &(0..4), 2, None, Trailing)),
            [(2, Space), (3, Space)]
        );
    }

    #[test]
    fn wrapped_row_that_ends_before_trailing_marks_nothing() {
        assert!(whitespace_marks("a b", &(0..3), 10, None, Trailing).is_empty());
    }
}
