//! Line diffs between two texts: the hunks that turn one into the other.
//! Reload's minimal edits and the extension API's `knot.diff` share it, so
//! both agree on what changed.

use std::hash::{Hash, Hasher};
use std::ops::Range;

use imara_diff::{Algorithm, Diff, InternedInput, sources::lines};
use knot_protocol::{ByteRange, Decoration, DecorationStyle, GutterMark, GutterStyle};

use crate::editor::ViewDecoration;
use crate::theme::color;

/// How lines are compared.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct DiffOptions {
    /// Lines are equal when they match after removing all whitespace, which
    /// also ignores `\r\n` against `\n`.
    pub ignore_whitespace: bool,
}

/// One changed region: the lines of the old text replaced by the lines of the
/// new text. An empty `old` range is an insertion before `old.start`; an empty
/// `new` range is a deletion. Ranges are 0-based, half-open line indices.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LineHunk {
    pub old: Range<u32>,
    pub new: Range<u32>,
}

/// A line that compares by its text, or by its non-whitespace characters, and
/// reads as its full text to the diff's indentation heuristic.
#[derive(Default)]
struct Line<'a> {
    text: &'a str,
    ignore_whitespace: bool,
}

impl Line<'_> {
    fn significant(&self) -> impl Iterator<Item = char> + '_ {
        self.text
            .chars()
            .filter(|c| !self.ignore_whitespace || !c.is_whitespace())
    }
}

impl PartialEq for Line<'_> {
    fn eq(&self, other: &Self) -> bool {
        if self.ignore_whitespace {
            self.significant().eq(other.significant())
        } else {
            self.text == other.text
        }
    }
}

impl Eq for Line<'_> {}

impl Hash for Line<'_> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        for c in self.significant() {
            c.hash(state);
        }
    }
}

impl AsRef<[u8]> for Line<'_> {
    fn as_ref(&self) -> &[u8] {
        self.text.as_bytes()
    }
}

/// The hunks, ascending and disjoint, that turn `old` into `new`, comparing
/// lines per `options`.
pub fn line_hunks(old: &str, new: &str, options: DiffOptions) -> Vec<LineHunk> {
    let ignore_whitespace = options.ignore_whitespace;
    let wrap = move |text| Line {
        text,
        ignore_whitespace,
    };
    let mut input = InternedInput::default();
    input.update_before(lines(old).map(wrap));
    input.update_after(lines(new).map(wrap));
    let mut diff = Diff::compute(Algorithm::Histogram, &input);
    diff.postprocess_lines(&input);
    diff.hunks()
        .map(|hunk| LineHunk {
            old: hunk.before,
            new: hunk.after,
        })
        .collect()
}

/// The changed byte ranges of the old and the new text.
pub type InlineRanges = (Vec<Range<usize>>, Vec<Range<usize>>);

/// Hunks with more lines than this on either side keep only their line band.
pub const INLINE_HUNK_MAX_LINES: u32 = 100;

/// The byte spans of the tokens of `text`: a run of word characters (Unicode
/// alphanumerics and `_`), a run of whitespace, a line break, or any other
/// single character. With `ignore_whitespace`, whitespace and line breaks are
/// left out.
fn token_spans(text: &str, ignore_whitespace: bool) -> Vec<Range<usize>> {
    #[derive(PartialEq)]
    enum Class {
        Word,
        Space,
        Other,
    }
    let class = |c: char| {
        if c.is_alphanumeric() || c == '_' {
            Class::Word
        } else if c.is_whitespace() {
            Class::Space
        } else {
            Class::Other
        }
    };
    let mut spans = Vec::new();
    let mut at = 0;
    while at < text.len() {
        let rest = &text[at..];
        let first = rest.chars().next().unwrap_or_default();
        let (len, is_space) = if rest.starts_with("\r\n") {
            (2, true)
        } else if first == '\n' {
            (1, true)
        } else {
            let kind = class(first);
            let mut len = first.len_utf8();
            if kind != Class::Other {
                for c in rest[len..].chars() {
                    if class(c) != kind || c == '\n' || rest[len..].starts_with("\r\n") {
                        break;
                    }
                    len += c.len_utf8();
                }
            }
            (len, kind == Class::Space)
        };
        if !(ignore_whitespace && is_space) {
            spans.push(at..at + len);
        }
        at += len;
    }
    spans
}

/// A token that compares by its text.
#[derive(Clone, Copy, Default, Eq, Hash, PartialEq)]
struct Token<'a>(&'a str);

/// The byte ranges of `old` and `new` that differ, comparing word tokens: the
/// changed tokens, merged, and split so none includes a line break. With
/// `ignore_whitespace`, whitespace is neither compared nor highlighted. A side
/// that only lacks text has no range there.
pub fn inline_ranges(old: &str, new: &str, options: DiffOptions) -> InlineRanges {
    let ignore_whitespace = options.ignore_whitespace;
    let old_spans = token_spans(old, ignore_whitespace);
    let new_spans = token_spans(new, ignore_whitespace);
    let mut input = InternedInput::default();
    input.update_before(old_spans.iter().map(|span| Token(&old[span.clone()])));
    input.update_after(new_spans.iter().map(|span| Token(&new[span.clone()])));
    let diff = Diff::compute(Algorithm::Histogram, &input);
    let mut old_ranges = Vec::new();
    let mut new_ranges = Vec::new();
    for hunk in diff.hunks() {
        for (text, spans, tokens, ranges) in [
            (old, &old_spans, hunk.before, &mut old_ranges),
            (new, &new_spans, hunk.after, &mut new_ranges),
        ] {
            if tokens.is_empty() {
                continue;
            }
            let start = spans[tokens.start as usize].start;
            let end = spans[tokens.end as usize - 1].end;
            split_at_breaks(text, start..end, ignore_whitespace, ranges);
        }
    }
    (old_ranges, new_ranges)
}

/// Pushes `range` of `text` split at line breaks, leaving out empty pieces and,
/// when `trim` is set, the whitespace around each piece.
fn split_at_breaks(text: &str, range: Range<usize>, trim: bool, out: &mut Vec<Range<usize>>) {
    let mut offset = range.start;
    for piece in text[range].split_inclusive('\n') {
        let mut piece_range = offset..offset + piece.len();
        offset = piece_range.end;
        let mut slice = piece.trim_end_matches(['\n', '\r']);
        piece_range.end = piece_range.start + slice.len();
        if trim {
            let trimmed = slice.trim_start();
            piece_range.start += slice.len() - trimmed.len();
            slice = trimmed.trim_end();
            piece_range.end = piece_range.start + slice.len();
        }
        if !slice.is_empty() {
            out.push(piece_range);
        }
    }
}

/// The inner changes of one replacement `hunk` of `old` against `new`, as byte
/// ranges absolute in each text, or `None` for an insertion, a removal, or a
/// hunk over [`INLINE_HUNK_MAX_LINES`] lines on either side.
pub fn hunk_inline_ranges(
    old: &str,
    new: &str,
    hunk: &LineHunk,
    options: DiffOptions,
) -> Option<InlineRanges> {
    let within =
        |lines: &Range<u32>| (1..=INLINE_HUNK_MAX_LINES).contains(&(lines.end - lines.start));
    if !within(&hunk.old) || !within(&hunk.new) {
        return None;
    }
    let old_span = line_span(old, &hunk.old);
    let new_span = line_span(new, &hunk.new);
    let (mut old_ranges, mut new_ranges) =
        inline_ranges(&old[old_span.clone()], &new[new_span.clone()], options);
    for range in &mut old_ranges {
        *range = range.start + old_span.start..range.end + old_span.start;
    }
    for range in &mut new_ranges {
        *range = range.start + new_span.start..range.end + new_span.start;
    }
    Some((old_ranges, new_ranges))
}

/// The byte span of the non-empty line range `lines` of `text`.
fn line_span(text: &str, lines: &Range<u32>) -> Range<usize> {
    let mut starts = vec![0];
    starts.extend(text.match_indices('\n').map(|(index, _)| index + 1));
    let offset = |line: u32| starts.get(line as usize).copied().unwrap_or(text.len());
    offset(lines.start)..offset(lines.end)
}

/// Which text of a comparison a view shows.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DiffSide {
    Original,
    Modified,
}

/// The first line, on `side`, of the hunk nearest `line` in the direction
/// asked, wrapping at the ends, or `None` without hunks. A hunk with no lines
/// on this side starts at the line that follows where they would be.
pub fn adjacent_hunk(hunks: &[LineHunk], side: DiffSide, line: u32, forward: bool) -> Option<u32> {
    let mut starts = hunks.iter().map(|hunk| match side {
        DiffSide::Original => hunk.old.start,
        DiffSide::Modified => hunk.new.start,
    });
    if forward {
        starts.clone().find(|&start| start > line).or(starts.next())
    } else {
        starts
            .clone()
            .rfind(|&start| start < line)
            .or(starts.next_back())
    }
}

/// Where the line `line` of one side's text lies in the other's, so two views
/// scroll together. Lines outside hunks keep their distance from the nearest
/// hunk above; lines inside a hunk map proportionally onto the other side's
/// lines of it. Fractional lines map continuously, except past a hunk with no
/// lines on this side, which the other side's lines of it are skipped over.
pub fn map_line(hunks: &[LineHunk], from: DiffSide, line: f32) -> f32 {
    let mut offset = 0.;
    for hunk in hunks {
        let (this, other) = match from {
            DiffSide::Original => (&hunk.old, &hunk.new),
            DiffSide::Modified => (&hunk.new, &hunk.old),
        };
        if line < this.start as f32 {
            break;
        }
        if line < this.end as f32 {
            let length = (this.end - this.start) as f32;
            let within = (line - this.start as f32) / length;
            return other.start as f32 + within * (other.end - other.start) as f32;
        }
        offset = other.end as f32 - this.end as f32;
    }
    (line + offset).max(0.)
}

/// The decorations that mark `hunks` on one side's `text`: a `line` band per
/// hunk, in `diff.removed.background` for lines only the original has,
/// `diff.added.background` for lines only the modified text has, and
/// `diff.modified.background` for lines both have. Where the side has no lines
/// of a hunk, a deletion wedge in the gutter, in the solid `diff.added` or
/// `diff.removed`, marks the boundary the other side's lines belong to.
pub fn hunk_decorations(hunks: &[LineHunk], side: DiffSide, text: &str) -> Vec<ViewDecoration> {
    let mut starts = vec![0];
    starts.extend(text.match_indices('\n').map(|(index, _)| index + 1));
    if text.ends_with('\n') || text.is_empty() {
        starts.pop();
    }
    // The byte offset where `line` begins; the end of the text past the last.
    let offset = |line: u32| starts.get(line as usize).copied().unwrap_or(text.len());
    hunks
        .iter()
        .map(|hunk| {
            let (lines, other) = match side {
                DiffSide::Original => (&hunk.old, &hunk.new),
                DiffSide::Modified => (&hunk.new, &hunk.old),
            };
            let range = ByteRange {
                start_byte_offset: offset(lines.start),
                end_byte_offset: offset(lines.end),
            };
            if lines.is_empty() {
                // The wedge takes the color of what the other side holds here.
                let key = match side {
                    DiffSide::Original => color::DIFF_ADDED,
                    DiffSide::Modified => color::DIFF_REMOVED,
                };
                return ViewDecoration {
                    range,
                    decoration: None,
                    gutter: Some(GutterMark::new(key, GutterStyle::Deletion)),
                    virtual_text: None,
                };
            }
            let key = match (other.is_empty(), side) {
                (false, _) => color::DIFF_MODIFIED_BACKGROUND,
                (true, DiffSide::Original) => color::DIFF_REMOVED_BACKGROUND,
                (true, DiffSide::Modified) => color::DIFF_ADDED_BACKGROUND,
            };
            ViewDecoration {
                range,
                decoration: Some(Decoration::new(key, DecorationStyle::Line)),
                gutter: None,
                virtual_text: None,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hunks(old: &str, new: &str) -> Vec<(Range<u32>, Range<u32>)> {
        line_hunks(old, new, DiffOptions::default())
            .into_iter()
            .map(|hunk| (hunk.old, hunk.new))
            .collect()
    }

    fn hunks_ignoring_whitespace(old: &str, new: &str) -> Vec<(Range<u32>, Range<u32>)> {
        let options = DiffOptions {
            ignore_whitespace: true,
        };
        line_hunks(old, new, options)
            .into_iter()
            .map(|hunk| (hunk.old, hunk.new))
            .collect()
    }

    #[test]
    fn insertion_has_an_empty_old_range() {
        assert_eq!(hunks("a\nc\n", "a\nb\nc\n"), [(1..1, 1..2)]);
    }

    #[test]
    fn deletion_has_an_empty_new_range() {
        assert_eq!(hunks("a\nb\nc\n", "a\nc\n"), [(1..2, 1..1)]);
    }

    #[test]
    fn modification_replaces_lines() {
        assert_eq!(hunks("a\nb\nc\n", "a\nB\nc\n"), [(1..2, 1..2)]);
    }

    #[test]
    fn separate_changes_are_separate_hunks() {
        assert_eq!(
            hunks("a\nb\nc\nd\n", "a\nB\nc\nd\ne\n"),
            [(1..2, 1..2), (4..4, 4..5)]
        );
    }

    #[test]
    fn identical_and_empty_texts_have_no_hunks() {
        assert!(hunks("", "").is_empty());
        assert!(hunks("same\n", "same\n").is_empty());
    }

    #[test]
    fn empty_against_text() {
        assert_eq!(hunks("", "a\nb\n"), [(0..0, 0..2)]);
        assert_eq!(hunks("a\nb\n", ""), [(0..2, 0..0)]);
    }

    #[test]
    fn trailing_newline_changes_the_last_line() {
        assert_eq!(hunks("a\nb", "a\nb\n"), [(1..2, 1..2)]);
        assert_eq!(hunks("a\nb\n", "a\nb"), [(1..2, 1..2)]);
    }

    #[test]
    fn terminators_compare_exactly_by_default() {
        assert_eq!(hunks("a\r\nb\r\n", "a\nb\n"), [(0..2, 0..2)]);
        assert_eq!(hunks("a\r\nb\r\nc\r\n", "a\r\nx\r\nc\r\n"), [(1..2, 1..2)]);
    }

    #[test]
    fn whitespace_changes_are_hunks_by_default() {
        assert_eq!(hunks("a b\nc\n", "a  b\nc\n"), [(0..1, 0..1)]);
    }

    #[test]
    fn ignoring_whitespace_skips_whitespace_only_changes() {
        assert!(hunks_ignoring_whitespace("a b\nc\n", "a  b\n\tc\n").is_empty());
        assert!(hunks_ignoring_whitespace("a\r\nb\r\n", "a\nb\n").is_empty());
        assert!(hunks_ignoring_whitespace("a\nb", "a\nb\n").is_empty());
    }

    #[test]
    fn ignoring_whitespace_keeps_real_changes() {
        assert_eq!(
            hunks_ignoring_whitespace("a b\nc\nd\n", "a  b\nC\nd\n"),
            [(1..2, 1..2)]
        );
    }

    fn mapped(old: &str, new: &str, from: DiffSide, line: f32) -> f32 {
        map_line(&line_hunks(old, new, DiffOptions::default()), from, line)
    }

    #[test]
    fn the_adjacent_hunk_starts_after_or_before_the_line_and_wraps() {
        // Hunks start at lines 1 and 4 (a deletion) of the modified text.
        let found = line_hunks(
            "a\nb\nc\nd\ne\nf\n",
            "a\nB\nc\nd\nf\n",
            DiffOptions::default(),
        );
        let starts: Vec<u32> = found.iter().map(|hunk| hunk.new.start).collect();
        assert_eq!(starts, [1, 4]);
        let next = |line| adjacent_hunk(&found, DiffSide::Modified, line, true);
        let previous = |line| adjacent_hunk(&found, DiffSide::Modified, line, false);
        assert_eq!(
            (next(0), next(1), next(2), next(4)),
            (Some(1), Some(4), Some(4), Some(1))
        );
        assert_eq!(
            (previous(5), previous(4), previous(2), previous(1)),
            (Some(4), Some(1), Some(1), Some(4))
        );
        // On the original side the hunks start at lines 1 and 4.
        let old = |line| adjacent_hunk(&found, DiffSide::Original, line, true);
        assert_eq!((old(0), old(1), old(4)), (Some(1), Some(4), Some(1)));
        assert_eq!(adjacent_hunk(&[], DiffSide::Original, 0, true), None);
        assert_eq!(adjacent_hunk(&[], DiffSide::Original, 0, false), None);
    }

    #[test]
    fn lines_outside_hunks_keep_their_distance() {
        // One line inserted at line 1 of the modified text.
        let (old, new) = ("a\nc\nd\n", "a\nb\nc\nd\n");
        assert_eq!(mapped(old, new, DiffSide::Original, 0.), 0.);
        assert_eq!(mapped(old, new, DiffSide::Original, 1.), 2.);
        assert_eq!(mapped(old, new, DiffSide::Original, 2.5), 3.5);
        assert_eq!(mapped(old, new, DiffSide::Modified, 0.5), 0.5);
        assert_eq!(mapped(old, new, DiffSide::Modified, 2.), 1.);
        assert_eq!(mapped(old, new, DiffSide::Modified, 3.), 2.);
    }

    #[test]
    fn lines_inside_a_hunk_map_proportionally() {
        // Two lines become four: lines 1..3 against 1..5.
        let (old, new) = ("a\nb\nc\nd\n", "a\nX\nY\nZ\nW\nd\n");
        assert_eq!(mapped(old, new, DiffSide::Original, 1.), 1.);
        assert_eq!(mapped(old, new, DiffSide::Original, 2.), 3.);
        assert_eq!(mapped(old, new, DiffSide::Modified, 2.), 1.5);
        assert_eq!(mapped(old, new, DiffSide::Modified, 5.), 3.);
    }

    #[test]
    fn a_hunk_without_lines_on_this_side_is_skipped_over() {
        let (old, new) = ("a\nd\n", "a\nb\nc\nd\n");
        assert_eq!(mapped(old, new, DiffSide::Original, 1.), 3.);
        assert_eq!(mapped(old, new, DiffSide::Original, 0.5), 0.5);
        assert_eq!(mapped(old, new, DiffSide::Modified, 1.), 1.);
        assert_eq!(mapped(old, new, DiffSide::Modified, 2.), 1.);
    }

    #[test]
    fn mapping_with_empty_sides_and_no_hunks() {
        assert_eq!(map_line(&[], DiffSide::Original, 3.5), 3.5);
        assert_eq!(mapped("", "a\nb\n", DiffSide::Modified, 1.), 0.);
        assert_eq!(mapped("", "a\nb\n", DiffSide::Original, 0.), 2.);
        assert_eq!(mapped("a\nb\n", "", DiffSide::Original, 1.), 0.);
    }

    #[test]
    fn mapping_beyond_the_last_line_keeps_the_offset() {
        let (old, new) = ("a\n", "x\ny\na\n");
        assert_eq!(mapped(old, new, DiffSide::Original, 4.), 6.);
    }

    /// The bands and wedges as (byte range, decoration key, wedge key).
    fn marks(
        old: &str,
        new: &str,
        side: DiffSide,
    ) -> Vec<(Range<usize>, Option<String>, Option<String>)> {
        let hunks = line_hunks(old, new, DiffOptions::default());
        let text = if side == DiffSide::Original { old } else { new };
        hunk_decorations(&hunks, side, text)
            .into_iter()
            .map(|item| {
                (
                    item.range.start_byte_offset..item.range.end_byte_offset,
                    item.decoration.map(|decoration| decoration.color),
                    item.gutter.map(|mark| mark.color),
                )
            })
            .collect()
    }

    fn band(range: Range<usize>, key: &str) -> (Range<usize>, Option<String>, Option<String>) {
        (range, Some(key.to_owned()), None)
    }

    fn wedge(offset: usize, key: &str) -> (Range<usize>, Option<String>, Option<String>) {
        (offset..offset, None, Some(key.to_owned()))
    }

    #[test]
    fn a_replaced_line_is_modified_on_both_sides() {
        let (old, new) = ("a\nb\nc\n", "a\nB\nc\n");
        assert_eq!(
            marks(old, new, DiffSide::Original),
            [band(2..4, "diff.modified.background")]
        );
        assert_eq!(
            marks(old, new, DiffSide::Modified),
            [band(2..4, "diff.modified.background")]
        );
    }

    #[test]
    fn an_insertion_is_added_with_a_wedge_on_the_original() {
        let (old, new) = ("a\nc\n", "a\nb\nc\n");
        assert_eq!(
            marks(old, new, DiffSide::Original),
            [wedge(2, "diff.added")]
        );
        assert_eq!(
            marks(old, new, DiffSide::Modified),
            [band(2..4, "diff.added.background")]
        );
    }

    #[test]
    fn a_deletion_is_removed_with_a_wedge_on_the_modified_side() {
        let (old, new) = ("a\nb\nc\n", "a\nc\n");
        assert_eq!(
            marks(old, new, DiffSide::Original),
            [band(2..4, "diff.removed.background")]
        );
        assert_eq!(
            marks(old, new, DiffSide::Modified),
            [wedge(2, "diff.removed")]
        );
    }

    #[test]
    fn an_empty_side_gets_a_wedge_at_the_start() {
        assert_eq!(
            marks("", "a\nb\n", DiffSide::Original),
            [wedge(0, "diff.added")]
        );
        assert_eq!(
            marks("", "a\nb\n", DiffSide::Modified),
            [band(0..4, "diff.added.background")]
        );
        assert_eq!(
            marks("a\n", "", DiffSide::Modified),
            [wedge(0, "diff.removed")]
        );
    }

    #[test]
    fn a_final_line_without_a_newline_ends_at_the_text() {
        let (old, new) = ("a\nb", "a\nb\nc");
        assert_eq!(
            marks(old, new, DiffSide::Original),
            [band(2..3, "diff.modified.background")]
        );
        assert_eq!(
            marks(old, new, DiffSide::Modified),
            [band(2..5, "diff.modified.background")]
        );
        assert_eq!(
            marks("a", "a\nb", DiffSide::Original),
            [band(0..1, "diff.modified.background")]
        );
        assert_eq!(
            marks("a\nb", "a\nb\n", DiffSide::Original),
            [band(2..3, "diff.modified.background")]
        );
        assert_eq!(
            marks("a\n", "a\nb", DiffSide::Original),
            [wedge(2, "diff.added")]
        );
    }

    fn texts<'a>(text: &'a str, ranges: &[Range<usize>]) -> Vec<&'a str> {
        ranges.iter().map(|range| &text[range.clone()]).collect()
    }

    fn inner(old: &str, new: &str, ignore_whitespace: bool) -> (Vec<String>, Vec<String>) {
        let options = DiffOptions { ignore_whitespace };
        let (old_ranges, new_ranges) = inline_ranges(old, new, options);
        let strings = |text: &str, ranges: &[Range<usize>]| {
            texts(text, ranges).into_iter().map(str::to_owned).collect()
        };
        (strings(old, &old_ranges), strings(new, &new_ranges))
    }

    fn tokens(text: &str, ignore_whitespace: bool) -> Vec<&str> {
        texts(text, &token_spans(text, ignore_whitespace))
    }

    #[test]
    fn tokens_are_words_spaces_breaks_and_single_characters() {
        assert_eq!(
            tokens("foo_1.bar(x)  \n\r\n", false),
            ["foo_1", ".", "bar", "(", "x", ")", "  ", "\n", "\r\n"]
        );
        assert_eq!(tokens("héllo wörld", false), ["héllo", " ", "wörld"]);
        assert_eq!(tokens("a\t b", false), ["a", "\t ", "b"]);
        assert_eq!(tokens("a  \n b\r\n", true), ["a", "b"]);
        assert!(tokens("", false).is_empty());
    }

    #[test]
    fn a_renamed_identifier_is_the_only_range() {
        let (old, new) = inner("let foo = bar;\n", "let baz = bar;\n", false);
        assert_eq!((old, new), (vec!["foo".into()], vec!["baz".into()]));
    }

    #[test]
    fn text_one_side_lacks_has_no_range_there() {
        let (old, new) = inner("f(a)\n", "f(a, b)\n", false);
        assert_eq!(old, Vec::<String>::new());
        assert_eq!(new, [", b"]);
    }

    #[test]
    fn a_split_line_matches_its_words() {
        let (old, new) = inner("a b c\n", "a\nb c\n", false);
        assert_eq!((old, new), (vec![" ".into()], Vec::<String>::new()));
    }

    #[test]
    fn a_joined_line_matches_its_words() {
        let (old, new) = inner("one\ntwo\n", "one two\n", false);
        assert_eq!((old, new), (Vec::<String>::new(), vec![" ".into()]));
    }

    #[test]
    fn ranges_never_span_a_line_break() {
        let (old, new) = inner("a\nb\nc\n", "a\nX\nY\nc\n", false);
        assert_eq!(old, ["b"]);
        assert_eq!(new, ["X", "Y"]);
        let (old, _) = inner("a\r\nb\r\nc\r\n", "a\r\nX\r\nc\r\n", false);
        assert_eq!(old, ["b"]);
    }

    #[test]
    fn ranges_are_byte_offsets_of_multibyte_text() {
        let (old, new) = inline_ranges("é😀 a\n", "é😀 b\n", DiffOptions::default());
        assert_eq!((old.len(), old[0].start, old[0].end), (1, 7, 8));
        assert_eq!((new.len(), new[0].start, new[0].end), (1, 7, 8));
    }

    #[test]
    fn ignoring_whitespace_never_highlights_it() {
        let options = DiffOptions {
            ignore_whitespace: true,
        };
        let (old, new) = inline_ranges("a  b\n", "a b\n", options);
        assert!(old.is_empty() && new.is_empty());
        let (old, new) = inner("  foo bar\n", "\tbaz  bar\n", true);
        assert_eq!((old, new), (vec!["foo".into()], vec!["baz".into()]));
        let (old, new) = inner("a b\n", "a  c\n", false);
        assert_eq!((old, new), (vec![" b".into()], vec!["  c".into()]));
    }

    #[test]
    fn hunk_ranges_are_absolute_in_each_text() {
        let old = "keep\nlet foo = 1;\nend\n";
        let new = "keep\nlet bar = 1;\nend\nmore\n";
        let hunk = &line_hunks(old, new, DiffOptions::default())[0];
        let (old_ranges, new_ranges) =
            hunk_inline_ranges(old, new, hunk, DiffOptions::default()).unwrap();
        assert_eq!(texts(old, &old_ranges), ["foo"]);
        assert_eq!(texts(new, &new_ranges), ["bar"]);
        assert_eq!(old_ranges[0], 9..12);
    }

    #[test]
    fn insertions_removals_and_large_hunks_have_no_ranges() {
        let options = DiffOptions::default();
        let hunk = &line_hunks("a\n", "a\nb\n", options)[0];
        assert!(hunk_inline_ranges("a\n", "a\nb\n", hunk, options).is_none());
        let hunk = &line_hunks("a\nb\n", "a\n", options)[0];
        assert!(hunk_inline_ranges("a\nb\n", "a\n", hunk, options).is_none());
        let many = |word: &str, count: u32| {
            (0..count)
                .map(|line| format!("{word}{line}\n"))
                .collect::<String>()
        };
        let old = many("o", INLINE_HUNK_MAX_LINES);
        let new = many("n", INLINE_HUNK_MAX_LINES);
        let hunk = &line_hunks(&old, &new, options)[0];
        assert!(hunk_inline_ranges(&old, &new, hunk, options).is_some());
        let old = many("o", INLINE_HUNK_MAX_LINES + 1);
        let new = "n\n".to_owned();
        let hunk = &line_hunks(&old, &new, options)[0];
        assert!(hunk_inline_ranges(&old, &new, hunk, options).is_none());
    }
}
