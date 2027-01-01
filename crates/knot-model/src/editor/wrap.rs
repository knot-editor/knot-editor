//! Soft wrap: where each buffer line breaks into the rows a view shows.
//!
//! Rows are measured in monospace cells rather than shaped. A character takes
//! its `unicode-width` cells, wide CJK and emoji two, and a tab advances to the
//! next stop from the start of its row. A row breaks after the last whitespace
//! that follows text on it, or inside a word wider than the row; whitespace may
//! hang past the edge, so a continuation row never starts with the spaces that
//! ended the row before it. Continuation rows are indented like the line's
//! first row when that leaves at least half the row for text.
//!
//! Inline text, an [`Inlay`], takes cells among a line's characters and
//! sticks to its neighbor: text before a character wraps with it, and text
//! after one stays on its row. The caret at inline text's column shows
//! before it, where typed text lands, and never inside it.

use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

use crate::buffer::{ColumnChange, LineChange};
use crate::theme::Highlight;

/// What a view wraps lines to.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WrapWidth {
    /// Cells per row, at least 1.
    pub columns: usize,
    pub tab_size: usize,
}

/// Where one line breaks.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct LineWrap {
    /// Byte offsets where continuation rows start, ascending.
    breaks: Vec<usize>,
    /// For each break, the offset of the grapheme that overflowed its row
    /// and so decided it: the furthest the wrap had read.
    decided: Vec<usize>,
    /// Cells continuation rows are indented by.
    indent: usize,
}

/// Text a view shows among a line's characters that is not in the buffer.
/// A line's inlays are ascending by column and, at one column, those after
/// the character before it come first, as they show.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Inlay {
    /// The byte column it sits at.
    pub column: usize,
    pub cells: usize,
    /// Whether it follows the character before `column` rather than
    /// preceding the one at it.
    pub after: bool,
}

/// The cells inline `text` takes.
pub fn inlay_cells(text: &str) -> usize {
    text.graphemes(true)
        .map(|grapheme| grapheme.width().min(2))
        .sum()
}

/// The inlays of `inlays` at `column` and on the side `after`, or on both
/// sides with `None`.
fn inlays_at(inlays: &[Inlay], column: usize, after: Option<bool>) -> impl Iterator<Item = &Inlay> {
    let start = inlays.partition_point(|inlay| inlay.column < column);
    inlays[start..]
        .iter()
        .take_while(move |inlay| inlay.column == column)
        .filter(move |inlay| after.is_none_or(|after| inlay.after == after))
}

/// The cells of [`inlays_at`].
fn cells_at(inlays: &[Inlay], column: usize, after: Option<bool>) -> usize {
    if inlays.is_empty() {
        return 0;
    }
    inlays_at(inlays, column, after)
        .map(|inlay| inlay.cells)
        .sum()
}

/// Whether inline text at byte `column`, `after` its range or before it,
/// shows on the row of the bytes `range` of its line; `last` says the row
/// ends the line. Inline text at a break goes with the character it sticks
/// to.
pub fn shows_on_row(column: usize, after: bool, range: &Range<usize>, last: bool) -> bool {
    (range.start..=range.end).contains(&column)
        && (column > range.start || range.start == 0 || !after)
        && (column < range.end || last || after)
}

/// Where the caret shows at each grapheme boundary of the bytes `range` of
/// `text`, a row of a line with inline text `inlays`, in cells from the
/// row's start: each boundary in order, the row's end included. `last` says
/// the row ends its line. At a column with inline text, the caret shows
/// before it.
pub fn caret_cells(
    text: &str,
    range: Range<usize>,
    last: bool,
    inlays: &[Inlay],
    tab_size: usize,
) -> Vec<(usize, usize)> {
    let tab_size = tab_size.max(1);
    let on_row = |inlay: &&Inlay| shows_on_row(inlay.column, inlay.after, &range, last);
    let mut boundaries = Vec::new();
    let mut used = 0;
    let mut column = range.start;
    let mut graphemes = text[range.clone()].grapheme_indices(true);
    loop {
        boundaries.push((column, used));
        if !inlays.is_empty() {
            used += inlays_at(inlays, column, None)
                .filter(on_row)
                .map(|inlay| inlay.cells)
                .sum::<usize>();
        }
        let Some((at, grapheme)) = graphemes.next() else {
            return boundaries;
        };
        used += cells(grapheme, used, tab_size);
        column = range.start + at + grapheme.len();
    }
}

/// The cells from the start of a row, as in [`caret_cells`], to the caret
/// at byte `col`, clamped to the row.
pub fn row_cells_before(
    text: &str,
    range: Range<usize>,
    last: bool,
    inlays: &[Inlay],
    col: usize,
    tab_size: usize,
) -> usize {
    let boundaries = caret_cells(text, range, last, inlays, tab_size);
    let at = boundaries.partition_point(|(column, _)| *column <= col);
    boundaries[at.saturating_sub(1)].1
}

/// The grapheme boundary of a row, as in [`caret_cells`], where the caret
/// shows nearest `column` cells from its start, the earlier on a tie. The
/// row's end counts only when it ends its line or is the row's start.
pub fn row_index_at_cells(
    text: &str,
    range: Range<usize>,
    last: bool,
    inlays: &[Inlay],
    column: usize,
    tab_size: usize,
) -> usize {
    let start = range.start;
    let end = range.end;
    caret_cells(text, range, last, inlays, tab_size)
        .into_iter()
        .filter(|(at, _)| last || *at == start || *at < end)
        .min_by_key(|(_, cells)| cells.abs_diff(column))
        .map_or(start, |(at, _)| at)
}

fn cells(grapheme: &str, column: usize, tab_size: usize) -> usize {
    if grapheme == "\t" {
        tab_size - column % tab_size
    } else {
        grapheme.width().min(2)
    }
}

/// The cells `text`, the start of a row, takes, with tabs expanded from the
/// row's start.
pub fn cells_before(text: &str, tab_size: usize) -> usize {
    let tab_size = tab_size.max(1);
    text.graphemes(true).fold(0, |column, grapheme| {
        column + cells(grapheme, column, tab_size)
    })
}

/// The grapheme of `text`, a row, that covers display cell `column` from its
/// start, the last one when the row is shorter, or 0 on an empty row. A tab
/// covers every cell up to its stop.
pub fn index_at_or_before_cells(text: &str, column: usize, tab_size: usize) -> usize {
    let tab_size = tab_size.max(1);
    let mut start = 0;
    let mut used: usize = 0;
    for (index, grapheme) in text.grapheme_indices(true) {
        if used > column {
            break;
        }
        start = index;
        used += cells(grapheme, used, tab_size);
    }
    start
}

/// Break `text`, one line without its terminator, into rows of `width`,
/// with inline text `inlays` among its characters.
pub fn wrap_line(text: &str, inlays: &[Inlay], width: WrapWidth) -> LineWrap {
    let columns = width.columns.max(1);
    let tab_size = width.tab_size.max(1);
    let leading = text
        .graphemes(true)
        .take_while(|grapheme| matches!(*grapheme, " " | "\t"))
        .fold(0, |column, grapheme| {
            column + cells(grapheme, column, tab_size)
        });
    let mut wrap = LineWrap {
        indent: if leading * 2 <= columns { leading } else { 0 },
        ..LineWrap::default()
    };
    wrap_rows(text, inlays, width, 0, &mut wrap, |_| false);
    if wrap.breaks.is_empty() {
        wrap.indent = 0;
    }
    wrap
}

/// Wrap `text`, a line without inline text, again after `change` replaced
/// bytes of it, given `old`, its wrap before. Breaks decided before the
/// change stay; wrapping resumes at the last of them and stops at the first
/// break past the change that the old wrap also had, moved by the change,
/// since every row after it is the same.
fn rewrap_line(old: LineWrap, text: &str, width: WrapWidth, change: ColumnChange) -> LineWrap {
    let kept = old
        .decided
        .iter()
        .position(|at| *at >= change.start)
        .unwrap_or(old.decided.len());
    if kept == 0 {
        return wrap_line(text, &[], width);
    }
    let moved = |at: &usize| at + change.new_end - change.old_end;
    let after = old.breaks.partition_point(|at| *at <= change.old_end);
    let mut wrap = LineWrap {
        breaks: old.breaks[..kept].to_vec(),
        decided: old.decided[..kept].to_vec(),
        indent: old.indent,
    };
    let mut resumed = None;
    wrap_rows(text, &[], width, old.breaks[kept - 1], &mut wrap, |start| {
        if start <= change.new_end {
            return false;
        }
        let before = start + change.old_end - change.new_end;
        resumed = old.breaks[after..]
            .binary_search(&before)
            .ok()
            .map(|index| after + index);
        resumed.is_some()
    });
    if let Some(index) = resumed {
        wrap.breaks
            .extend(old.breaks[index + 1..].iter().map(moved));
        wrap.decided
            .extend(old.decided[index + 1..].iter().map(moved));
    }
    wrap
}

/// Wrap `text`, with inline text `inlays`, from the row starting at
/// `row_start`, the line's first row at 0, pushing each break to `wrap`,
/// until the text ends or `resume` is true for a break. A character takes
/// the cells of the inline text sticking to it.
fn wrap_rows(
    text: &str,
    inlays: &[Inlay],
    width: WrapWidth,
    mut row_start: usize,
    wrap: &mut LineWrap,
    mut resume: impl FnMut(usize) -> bool,
) {
    let columns = width.columns.max(1);
    let tab_size = width.tab_size.max(1);
    let mut available = if row_start == 0 {
        columns
    } else {
        columns - wrap.indent
    };
    'rows: loop {
        // Inline text after a line's start sticks to no character.
        let mut used = if row_start == 0 {
            cells_at(inlays, 0, (!text.is_empty()).then_some(true))
        } else {
            0
        };
        // The offset after the last whitespace following text on this row.
        let mut opportunity: Option<usize> = None;
        let mut content = false;
        for (at, grapheme) in text[row_start..].grapheme_indices(true) {
            let at = row_start + at;
            let end = at + grapheme.len();
            let leading = cells_at(inlays, at, Some(false));
            // Inline text at the line's end sticks to its last character.
            let trailing = cells_at(inlays, end, (end < text.len()).then_some(true));
            let width = leading + cells(grapheme, used + leading, tab_size) + trailing;
            if leading + trailing == 0 && matches!(grapheme, " " | "\t") {
                used += width;
                if content {
                    opportunity = Some(at + grapheme.len());
                }
                continue;
            }
            if used + width > available && at > row_start {
                let start = opportunity.unwrap_or(at);
                wrap.breaks.push(start);
                wrap.decided.push(at);
                if resume(start) {
                    return;
                }
                row_start = start;
                available = columns - wrap.indent;
                continue 'rows;
            }
            used += width;
            content = true;
        }
        return;
    }
}

/// One line of a read-only block.
#[derive(Clone, Debug, PartialEq)]
pub struct BlockLine {
    pub text: String,
    /// Sorted, non-overlapping syntax highlights, as byte ranges of `text`.
    pub highlights: Vec<(Range<usize>, Highlight)>,
    /// Background marks over parts of the line: byte ranges of `text`, each
    /// with the color key it paints.
    pub marks: Vec<(Range<usize>, String)>,
    /// The decoration key whose background bands the line, if any.
    pub key: Option<String>,
}

/// Read-only lines shown above buffer line `line`, in rows that belong to no
/// buffer line.
#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub line: usize,
    pub lines: Vec<BlockLine>,
}

/// A block with the wrapping of each of its lines.
struct BlockEntry {
    block: Block,
    wraps: Vec<LineWrap>,
}

impl BlockEntry {
    fn new(block: Block, width: Option<WrapWidth>) -> Self {
        let mut entry = Self {
            block,
            wraps: Vec::new(),
        };
        entry.rewrap(width);
        entry
    }

    fn rewrap(&mut self, width: Option<WrapWidth>) {
        self.wraps = self
            .block
            .lines
            .iter()
            .map(|line| {
                width.map_or_else(LineWrap::default, |width| wrap_line(&line.text, &[], width))
            })
            .collect();
    }

    fn rows(&self) -> usize {
        self.wraps.iter().map(|wrap| wrap.breaks.len() + 1).sum()
    }
}

/// One row of a block, as [`WrapMap::block_row`] reports it.
#[derive(Debug, PartialEq)]
pub struct BlockRow<'a> {
    /// The buffer line the block sits above.
    pub line: usize,
    pub block_line: &'a BlockLine,
    /// The bytes of the block line's text that this row shows.
    pub range: Range<usize>,
    /// How many cells right of the text area's edge the row's text starts.
    pub indent: usize,
}

/// Rows reserved for content the view paints itself, above buffer line `line`
/// or, with `line` equal to the line count, below the last line. Opaque to the
/// map: `key` names the content.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zone {
    pub key: u64,
    pub line: usize,
    pub rows: usize,
}

/// One row of a zone, as [`WrapMap::zone_row`] reports it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ZoneRow {
    pub key: u64,
    /// The row's index within the zone.
    pub index: usize,
}

/// The rows of every line of one view's buffer. Lines a fold hides have no
/// rows. Without a width, hidden lines, blocks, or zones, each line is one row
/// and nothing is stored per line.
///
/// A line's rows are its zones' rows, then its block's rows, if it has one,
/// then the rows of its text. Zones at the line count come after the last
/// line's text. Zone and block rows belong to no line: [`Self::position`]
/// reports them as the first row of the line below (a zone below the last
/// line as its last text row), and [`Self::first_row`] and [`Self::rows`]
/// cover only a line's text.
pub struct WrapMap {
    width: Option<WrapWidth>,
    line_count: usize,
    /// Each line's breaks while wrapping.
    lines: Vec<LineWrap>,
    /// The first row of each line, then the row count, while wrapping or
    /// hiding lines.
    first_rows: Vec<usize>,
    /// The lines that have no rows, as ascending disjoint ranges.
    hidden: Vec<Range<usize>>,
    /// The hidden runs that show one row in place of their lines, ascending
    /// and disjoint; each lies within a hidden range.
    gaps: Vec<Range<usize>>,
    /// The blocks above lines, ascending by line, at most one per line.
    blocks: Vec<BlockEntry>,
    /// The zones, ascending by line, in the order they were set on a line.
    zones: Vec<Zone>,
    /// The inline text of the lines that have some, ascending by line: what
    /// each line's breaks were wrapped with.
    inlays: Vec<(usize, Vec<Inlay>)>,
}

impl WrapMap {
    pub fn new(line_count: usize) -> Self {
        Self {
            width: None,
            line_count,
            lines: Vec::new(),
            first_rows: Vec::new(),
            hidden: Vec::new(),
            gaps: Vec::new(),
            blocks: Vec::new(),
            zones: Vec::new(),
            inlays: Vec::new(),
        }
    }

    /// The inline text on `line`, as it shows.
    pub fn inlays(&self, line: usize) -> &[Inlay] {
        let at = self.inlays.partition_point(|(at, _)| *at < line);
        match self.inlays.get(at) {
            Some((at, inlays)) if *at == line => inlays,
            _ => &[],
        }
    }

    /// Show `inlays` among the lines' characters: each line that has some,
    /// ascending, with its inline text as it shows. Rewraps the lines whose
    /// inline text changed and returns whether any did.
    pub fn set_inlays(
        &mut self,
        inlays: Vec<(usize, Vec<Inlay>)>,
        text: impl Fn(usize) -> String,
    ) -> bool {
        if inlays == self.inlays {
            return false;
        }
        let old = std::mem::replace(&mut self.inlays, inlays);
        let Some(width) = self.width else {
            return true;
        };
        let mut changed: Vec<usize> = old
            .iter()
            .chain(&self.inlays)
            .map(|(line, _)| *line)
            .filter(|line| {
                let before = old
                    .binary_search_by_key(line, |(at, _)| *at)
                    .map_or(&[][..], |at| &old[at].1);
                before != self.inlays(*line)
            })
            .collect();
        changed.sort_unstable();
        changed.dedup();
        for &line in &changed {
            if line < self.lines.len() {
                self.lines[line] = wrap_line(&text(line), self.inlays(line), width);
            }
        }
        if let Some(&first) = changed.first() {
            self.rebuild_rows(first);
        }
        true
    }

    /// Drop the inline text of the lines `change` replaced, which wrap
    /// without it until it is set again, and move the rest with their lines.
    fn follow_inlays(&mut self, old_count: usize, change: Option<LineChange>) {
        let line_count = self.line_count;
        let change = change.filter(|change| {
            change.old_end <= old_count
                && change.new_end <= line_count
                && old_count - change.old_end == line_count - change.new_end
        });
        let Some(change) = change else {
            self.inlays.clear();
            return;
        };
        self.inlays.retain_mut(|(line, _)| {
            if *line >= change.old_end {
                *line = *line + change.new_end - change.old_end;
                true
            } else {
                *line < change.first
            }
        });
    }

    /// Whether `first_rows` is stored, because rows are not the lines.
    fn mapped(&self) -> bool {
        self.width.is_some()
            || !self.hidden.is_empty()
            || !self.blocks.is_empty()
            || !self.zones.is_empty()
    }

    fn entry(&self, line: usize) -> Option<&BlockEntry> {
        let at = self.blocks.partition_point(|entry| entry.block.line < line);
        self.blocks.get(at).filter(|entry| entry.block.line == line)
    }

    /// The gap that starts at `line`.
    fn gap_at(&self, line: usize) -> Option<&Range<usize>> {
        let at = self.gaps.partition_point(|gap| gap.start < line);
        self.gaps.get(at).filter(|gap| gap.start == line)
    }

    /// Whether a gap starts at `line`.
    pub fn is_gap_start(&self, line: usize) -> bool {
        self.gap_at(line).is_some()
    }

    /// The rows before `line`'s text: the gap's one row for the first line of
    /// a gap, or the block above `line`, none while `line` is hidden.
    fn block_rows(&self, line: usize) -> usize {
        if self.gap_at(line).is_some() {
            return 1;
        }
        if self.blocks.is_empty() || self.is_hidden(line) {
            return 0;
        }
        self.entry(line).map_or(0, BlockEntry::rows)
    }

    /// The blocks, ascending by line.
    pub fn blocks(&self) -> impl Iterator<Item = &Block> {
        self.blocks.iter().map(|entry| &entry.block)
    }

    /// Show `blocks` above their lines: lines past the last clamp to it, and
    /// blocks on one line join in the order given. Returns whether the blocks
    /// changed.
    pub fn set_blocks(&mut self, blocks: Vec<Block>) -> bool {
        let entries = self.normalized(
            blocks
                .into_iter()
                .map(|block| BlockEntry::new(block, self.width))
                .collect(),
        );
        if entries.iter().map(|entry| &entry.block).eq(self.blocks()) {
            return false;
        }
        self.blocks = entries;
        self.rebuild_rows(0);
        true
    }

    /// `entries` clamped to the lines, ascending, and one per line.
    fn normalized(&self, mut entries: Vec<BlockEntry>) -> Vec<BlockEntry> {
        let last = self.line_count.saturating_sub(1);
        for entry in &mut entries {
            entry.block.line = entry.block.line.min(last);
        }
        entries.retain(|entry| !entry.block.lines.is_empty());
        entries.sort_by_key(|entry| entry.block.line);
        let mut merged: Vec<BlockEntry> = Vec::new();
        for entry in entries {
            match merged.last_mut() {
                Some(last) if last.block.line == entry.block.line => {
                    last.block.lines.extend(entry.block.lines);
                    last.wraps.extend(entry.wraps);
                }
                _ => merged.push(entry),
            }
        }
        merged
    }

    /// Move the blocks with the lines they sit above when `change` took
    /// `old_count` lines to `line_count`: a block above a replaced line stays
    /// at the start of the replacement.
    fn follow_blocks(&mut self, old_count: usize, change: Option<LineChange>) {
        if self.blocks.is_empty() && self.zones.is_empty() {
            return;
        }
        let line_count = self.line_count;
        let change = change.filter(|change| {
            change.old_end <= old_count
                && change.new_end <= line_count
                && old_count - change.old_end == line_count - change.new_end
        });
        if let Some(change) = change {
            let follow = |line: &mut usize| {
                if *line >= change.old_end {
                    *line = *line + change.new_end - change.old_end;
                } else if *line > change.first {
                    *line = change.first;
                }
            };
            for entry in &mut self.blocks {
                follow(&mut entry.block.line);
            }
            for zone in &mut self.zones {
                follow(&mut zone.line);
            }
        }
        let entries = std::mem::take(&mut self.blocks);
        self.blocks = self.normalized(entries);
        for zone in &mut self.zones {
            zone.line = zone.line.min(line_count);
        }
        // Clamping can only merge lines at the end, so the order holds.
    }

    /// The indexes in `zones` of the zones on `line`.
    fn zones_on(&self, line: usize) -> Range<usize> {
        let start = self.zones.partition_point(|zone| zone.line < line);
        let end = self.zones.partition_point(|zone| zone.line <= line);
        start..end
    }

    /// Whether the zones on `line` show: a zone below the last line goes with
    /// that line.
    fn zones_visible(&self, line: usize) -> bool {
        match line.checked_sub(self.line_count) {
            None => !self.is_hidden(line),
            Some(_) => self.line_count == 0 || !self.is_hidden(self.line_count - 1),
        }
    }

    /// The rows of the zones above `line`, or below the last line for the line
    /// count; none while hidden.
    fn zone_rows(&self, line: usize) -> usize {
        if self.zones.is_empty() || !self.zones_visible(line) {
            return 0;
        }
        self.zones[self.zones_on(line)]
            .iter()
            .map(|zone| zone.rows)
            .sum()
    }

    /// The first row after the last line's text, where zones below it begin.
    fn text_end(&self) -> usize {
        self.first_rows
            .get(self.line_count)
            .copied()
            .unwrap_or(self.line_count)
    }

    /// The zones, ascending by line.
    pub fn zones(&self) -> &[Zone] {
        &self.zones
    }

    /// Reserve `rows` rows for zone `key` above `line` (the line count means
    /// below the last line; further lines clamp to it). A new zone follows the
    /// others on its line; one that stays on its line keeps its place.
    /// Returns whether anything changed.
    pub fn set_zone(&mut self, key: u64, line: usize, rows: usize) -> bool {
        let line = line.min(self.line_count);
        let zone = Zone { key, line, rows };
        match self.zones.iter().position(|zone| zone.key == key) {
            Some(at) if self.zones[at] == zone => return false,
            Some(at) if self.zones[at].line == line => self.zones[at] = zone,
            found => {
                if let Some(at) = found {
                    self.zones.remove(at);
                }
                let at = self.zones.partition_point(|zone| zone.line <= line);
                self.zones.insert(at, zone);
            }
        }
        self.rebuild_rows(0);
        true
    }

    /// Drop zone `key`; false when there is none.
    pub fn remove_zone(&mut self, key: u64) -> bool {
        let Some(at) = self.zones.iter().position(|zone| zone.key == key) else {
            return false;
        };
        self.zones.remove(at);
        self.rebuild_rows(0);
        true
    }

    /// The rows each shown zone covers, ascending; a zone with no rows or
    /// under a fold is left out.
    pub fn zone_frames(&self) -> impl Iterator<Item = (u64, Range<usize>)> + '_ {
        let mut start = 0;
        let mut line = usize::MAX;
        self.zones.iter().filter_map(move |zone| {
            if zone.line != line {
                line = zone.line;
                start = if line >= self.line_count {
                    self.text_end()
                } else {
                    self.group_start(line)
                };
            }
            let range = start..start + zone.rows;
            if self.zones_visible(zone.line) {
                start += zone.rows;
                (zone.rows > 0).then_some((zone.key, range))
            } else {
                None
            }
        })
    }

    /// The part of a zone that `row` shows, or `None` for another row.
    pub fn zone_row(&self, row: usize) -> Option<ZoneRow> {
        if self.zones.is_empty() || row >= self.row_count() {
            return None;
        }
        let (line, mut index) = if row >= self.text_end() {
            (self.line_count, row - self.text_end())
        } else {
            let (line, _) = self.position(row);
            (line, row.checked_sub(self.group_start(line))?)
        };
        if index >= self.zone_rows(line) {
            return None;
        }
        for zone in &self.zones[self.zones_on(line)] {
            if index < zone.rows {
                return Some(ZoneRow {
                    key: zone.key,
                    index,
                });
            }
            index -= zone.rows;
        }
        None
    }

    /// Whether `line` has no rows.
    pub fn is_hidden(&self, line: usize) -> bool {
        self.hidden_range(line).is_some()
    }

    /// The run of hidden lines holding `line`.
    pub fn hidden_range(&self, line: usize) -> Option<Range<usize>> {
        let at = self.hidden.partition_point(|range| range.end <= line);
        self.hidden
            .get(at)
            .filter(|range| range.start <= line)
            .cloned()
    }

    /// Give the lines in `hidden`, ascending and disjoint, no rows.
    pub fn set_hidden(&mut self, hidden: Vec<Range<usize>>) {
        self.set_hidden_with_gaps(hidden, Vec::new());
    }

    /// Give the lines in `hidden` no rows, except one row for each of `gaps`:
    /// ascending, disjoint runs of lines within `hidden`.
    pub fn set_hidden_with_gaps(&mut self, hidden: Vec<Range<usize>>, gaps: Vec<Range<usize>>) {
        if hidden == self.hidden && gaps == self.gaps {
            return;
        }
        self.hidden = hidden;
        self.gaps = gaps;
        self.rebuild_rows(0);
    }

    /// The lines of the gap that `row` shows, or `None` for another row.
    pub fn gap_row(&self, row: usize) -> Option<Range<usize>> {
        let at = self
            .gaps
            .partition_point(|gap| self.first_rows[gap.start] <= row);
        let gap = self.gaps.get(at.checked_sub(1)?)?;
        (self.first_rows[gap.start] == row).then(|| gap.clone())
    }

    /// Recompute the first rows of the lines from `first` on.
    fn rebuild_rows(&mut self, first: usize) {
        if !self.mapped() {
            self.first_rows = Vec::new();
            return;
        }
        // Hidden lines and blocks are not tracked by the lines that changed.
        let first = if self.hidden.is_empty() && self.blocks.is_empty() && self.zones.is_empty() {
            first
        } else {
            0
        };
        self.first_rows.resize(self.line_count + 1, 0);
        for line in first..self.line_count {
            let rows = if self.is_hidden(line) {
                self.block_rows(line)
            } else {
                self.zone_rows(line)
                    + self.block_rows(line)
                    + self.lines.get(line).map_or(0, |wrap| wrap.breaks.len())
                    + 1
            };
            self.first_rows[line + 1] = self.first_rows[line] + rows;
        }
    }

    pub fn width(&self) -> Option<WrapWidth> {
        self.width
    }

    pub fn row_count(&self) -> usize {
        match self.first_rows.last() {
            Some(end) => end + self.zone_rows(self.line_count),
            None => self.line_count,
        }
    }

    /// The first row of `line`'s text, below its zones and block.
    pub fn first_row(&self, line: usize) -> usize {
        if self.mapped() {
            let line = line.min(self.line_count);
            self.first_rows[line] + self.zone_rows(line) + self.block_rows(line)
        } else {
            line
        }
    }

    /// Where `line`'s rows begin, its zones' first.
    fn group_start(&self, line: usize) -> usize {
        if self.mapped() {
            self.first_rows[line.min(self.line_count)]
        } else {
            line
        }
    }

    /// The rows of `line`'s text.
    pub fn rows(&self, line: usize) -> Range<usize> {
        self.first_row(line)..self.group_start(line + 1)
    }

    /// The line `row` belongs to and its index among that line's text rows.
    /// A block or zone row reports the first row of the line below it.
    pub fn position(&self, row: usize) -> (usize, usize) {
        let row = row.min(self.row_count().saturating_sub(1));
        if !self.mapped() {
            return (row, 0);
        }
        let row = row.min(self.text_end().saturating_sub(1));
        let line = self.first_rows[..self.line_count].partition_point(|first| *first <= row) - 1;
        // A gap's row reports the line below the gap, or the row above it
        // when the text ends there.
        if let Some(gap) = self.gap_at(line) {
            return match row {
                _ if gap.end < self.line_count => (gap.end, 0),
                0 => (0, 0),
                _ => self.position(row - 1),
            };
        }
        (line, row.saturating_sub(self.first_row(line)))
    }

    /// The part of a block that `row` shows, or `None` for a row of text.
    pub fn block_row(&self, row: usize) -> Option<BlockRow<'_>> {
        if self.blocks.is_empty() || row >= self.text_end() {
            return None;
        }
        let (line, _) = self.position(row);
        let mut index = row
            .checked_sub(self.group_start(line))?
            .checked_sub(self.zone_rows(line))?;
        let entry = self.entry(line).filter(|_| index < self.block_rows(line))?;
        for (block_line, wrap) in entry.block.lines.iter().zip(&entry.wraps) {
            let rows = wrap.breaks.len() + 1;
            if index < rows {
                let start = if index == 0 {
                    0
                } else {
                    wrap.breaks[index - 1]
                };
                return Some(BlockRow {
                    line,
                    block_line,
                    range: start
                        ..wrap
                            .breaks
                            .get(index)
                            .copied()
                            .unwrap_or(block_line.text.len()),
                    indent: if index == 0 { 0 } else { wrap.indent },
                });
            }
            index -= rows;
        }
        None
    }

    /// The row of text nearest `row`: `row` itself unless it shows a block or
    /// zone, then the first row of the line below it, or with `forward` false
    /// the last row of the line above, falling back to the first when none. A
    /// row below the last line's text is that text's last row.
    pub fn text_row(&self, row: usize, forward: bool) -> usize {
        let row = row.min(self.row_count().saturating_sub(1));
        if self.mapped() && row >= self.text_end() {
            return self.text_end().saturating_sub(1);
        }
        if let Some(gap) = self.gap_row(row) {
            return match row {
                _ if forward && gap.end < self.line_count => self.first_row(gap.end),
                0 => self.first_row(gap.end.min(self.line_count - 1)),
                _ => row - 1,
            };
        }
        if self.block_row(row).is_none() && self.zone_row(row).is_none() {
            return row;
        }
        let (line, _) = self.position(row);
        match self.group_start(line) {
            0 => self.first_row(line),
            start if !forward => start - 1,
            _ => self.first_row(line),
        }
    }

    /// The row showing byte `col` of `line`. An offset where a row breaks
    /// starts the next row.
    pub fn row_of(&self, line: usize, col: usize) -> usize {
        self.first_row(line)
            + self
                .lines
                .get(line)
                .map_or(0, |wrap| wrap.breaks.partition_point(|at| *at <= col))
    }

    /// The bytes of `line` that its row `sub` shows, for a line with `len`
    /// bytes of content.
    pub fn row_range(&self, line: usize, sub: usize, len: usize) -> Range<usize> {
        let breaks = self.lines.get(line).map_or(&[][..], |wrap| &wrap.breaks);
        let start = if sub == 0 { 0 } else { breaks[sub - 1] };
        start..breaks.get(sub).copied().unwrap_or(len)
    }

    /// Cells row `sub` of `line` is indented by.
    pub fn indent(&self, line: usize, sub: usize) -> usize {
        match self.lines.get(line) {
            Some(wrap) if sub > 0 => wrap.indent,
            _ => 0,
        }
    }

    /// Wrap to `width`, or stop wrapping with `None`, rebuilding every line
    /// when it changes. Returns whether it changed.
    pub fn set_width(
        &mut self,
        width: Option<WrapWidth>,
        line_count: usize,
        text: impl Fn(usize) -> String,
    ) -> bool {
        if width == self.width {
            return false;
        }
        self.width = width;
        for entry in &mut self.blocks {
            entry.rewrap(width);
        }
        if line_count == self.line_count {
            self.wrap_all(text);
        } else {
            self.edit(line_count, None, text);
        }
        true
    }

    /// Wrap every line again, with its inline text.
    fn wrap_all(&mut self, text: impl Fn(usize) -> String) {
        self.lines = match self.width {
            Some(width) => (0..self.line_count)
                .map(|line| wrap_line(&text(line), self.inlays(line), width))
                .collect(),
            None => Vec::new(),
        };
        self.rebuild_rows(0);
    }

    /// Follow commits that left `line_count` lines, rewrapping the lines
    /// `change` covers, or every line without one.
    pub fn edit(
        &mut self,
        line_count: usize,
        change: Option<LineChange>,
        text: impl Fn(usize) -> String,
    ) {
        let old_count = self.line_count;
        self.line_count = line_count;
        self.follow_blocks(old_count, change);
        // A change within one line rewraps from where it changed, unless the
        // line had inline text.
        let inline = change.is_some_and(|change| !self.inlays(change.first).is_empty());
        self.follow_inlays(old_count, change);
        let Some(width) = self.width else {
            self.lines = Vec::new();
            self.rebuild_rows(0);
            return;
        };
        // The changed lines have no inline text until it is set again.
        let wrap = |line| wrap_line(&text(line), &[], width);
        if let Some(change) = change
            && !inline
            && let Some(columns) = change.columns
            && self.lines.len() == old_count
            && let Some(old) = self.lines.get_mut(change.first)
        {
            let old = std::mem::take(old);
            self.lines[change.first] = rewrap_line(old, &text(change.first), width, columns);
            self.rebuild_rows(change.first);
            return;
        }
        let change = change.filter(|change| {
            let fits = self.lines.len() == old_count
                && change.old_end <= old_count
                && change.new_end <= line_count
                && old_count - change.old_end == line_count - change.new_end;
            debug_assert!(
                fits,
                "{change:?} does not take {old_count} lines to {line_count}"
            );
            fits
        });
        let Some(change) = change else {
            self.wrap_all(text);
            return;
        };
        self.lines.splice(
            change.first..change.old_end,
            (change.first..change.new_end).map(wrap),
        );
        self.rebuild_rows(change.first);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    impl WrapMap {
        pub fn lines(&self) -> &[LineWrap] {
            &self.lines
        }
    }
    use crate::buffer::BufferModel;

    fn rows(text: &str, columns: usize) -> Vec<&str> {
        rows_with(text, &[], columns)
    }

    /// `text` broken into rows `columns` wide with inline text `inlays`.
    fn rows_with<'a>(text: &'a str, inlays: &[Inlay], columns: usize) -> Vec<&'a str> {
        let wrap = wrap_line(
            text,
            inlays,
            WrapWidth {
                columns,
                tab_size: 4,
            },
        );
        let mut starts = vec![0];
        starts.extend(&wrap.breaks);
        starts.push(text.len());
        starts
            .windows(2)
            .map(|pair| &text[pair[0]..pair[1]])
            .collect()
    }

    #[test]
    fn breaks_after_the_last_whitespace_that_fits() {
        assert_eq!(rows("short", 10), ["short"]);
        assert_eq!(
            rows("one two three four", 9),
            ["one two ", "three ", "four"]
        );
        assert_eq!(rows("exactly ten", 11), ["exactly ten"]);
        // Whitespace hangs past the edge rather than starting a row.
        assert_eq!(rows("abcd     efg", 4), ["abcd     ", "efg"]);
        assert_eq!(rows("", 4), [""]);
    }

    #[test]
    fn breaks_inside_a_word_wider_than_the_row() {
        assert_eq!(rows("abcdefghij", 4), ["abcd", "efgh", "ij"]);
        assert_eq!(rows("ab cdefghijk", 4), ["ab ", "cdef", "ghij", "k"]);
        assert_eq!(rows("abc", 1), ["a", "b", "c"]);
    }

    #[test]
    fn wide_characters_take_two_cells_and_tabs_reach_the_next_stop() {
        assert_eq!(rows("日本語の文", 4), ["日本", "語の", "文"]);
        assert_eq!(rows("a日本", 4), ["a日", "本"]);
        assert_eq!(rows("👩‍💻👩‍💻👩‍💻", 4), ["👩‍💻👩‍💻", "👩‍💻"]);
        // A tab after one cell takes three.
        assert_eq!(rows("x\tyz w", 6), ["x\tyz ", "w"]);
        assert_eq!(rows("ab\tc", 4), ["ab\t", "c"]);
    }

    fn before(column: usize, cells: usize) -> Inlay {
        Inlay {
            column,
            cells,
            after: false,
        }
    }

    fn after(column: usize, cells: usize) -> Inlay {
        Inlay {
            column,
            cells,
            after: true,
        }
    }

    #[test]
    fn inline_text_wraps_with_the_character_it_sticks_to() {
        // `b: ` before `y` no longer fits, so it starts the next row with it.
        assert_eq!(rows("f(x, y)", 8), ["f(x, y)"]);
        assert_eq!(rows_with("f(x, y)", &[before(5, 3)], 8), ["f(x, ", "y)"]);
        // `: i32` after `x` stays on its row.
        assert_eq!(
            rows_with("let x = 1", &[after(5, 5)], 10),
            ["let x ", "= 1"]
        );
        // Inline text at the line's ends sticks to its first and last
        // characters.
        assert_eq!(rows_with("ab", &[after(2, 3)], 3), ["a", "b"]);
        assert_eq!(rows_with("ab", &[before(2, 3)], 3), ["a", "b"]);
        assert_eq!(rows_with("ab", &[after(0, 2)], 3), ["a", "b"]);
        // Inline text on whitespace does not hang past the edge.
        assert_eq!(rows("ab cd", 4), ["ab ", "cd"]);
        assert_eq!(rows_with("ab cd", &[before(2, 2)], 4), ["ab", " c", "d"]);
        assert_eq!(rows_with("", &[before(0, 9)], 3), [""]);
        // A tab reaches its stop past the inline text before it.
        assert_eq!(rows_with("a\tb", &[before(1, 2)], 5), ["a\tb"]);
    }

    #[test]
    fn the_caret_shows_beside_inline_text_never_inside_it() {
        let cells = |inlays: &[Inlay], range: Range<usize>, last| {
            caret_cells("f(x)", range, last, inlays, 4)
        };
        // At the text's column, on either side of a character, the caret
        // shows before it.
        for inlays in [[before(2, 3)], [after(2, 3)]] {
            assert_eq!(
                cells(&inlays, 0..4, true),
                [(0, 0), (1, 1), (2, 2), (3, 6), (4, 7)]
            );
        }
        assert_eq!(cells(&[after(2, 2), before(2, 3)], 0..4, true)[3], (3, 8));
        // At a break, text before a character is on its row and text after
        // one on the row above; the line's end holds both.
        assert_eq!(cells(&[before(2, 3)], 2..4, true), [(2, 0), (3, 4), (4, 5)]);
        assert_eq!(cells(&[after(2, 3)], 2..4, true), [(2, 0), (3, 1), (4, 2)]);
        assert_eq!(cells(&[after(2, 3)], 0..2, false), [(0, 0), (1, 1), (2, 2)]);
        assert_eq!(cells(&[before(2, 3)], 0..4, true)[3], (3, 6));
        assert_eq!(cells(&[before(0, 3)], 0..4, true)[1], (1, 4));

        let inlays = [before(2, 3)];
        let at = |column| row_index_at_cells("f(x)", 0..4, true, &inlays, column, 4);
        // A cell inside the text goes to its nearer edge, the earlier on a
        // tie.
        assert_eq!([at(2), at(3), at(4), at(5)], [2, 2, 2, 3]);
        assert_eq!(at(6), 3);
        assert_eq!(row_cells_before("f(x)", 0..4, true, &inlays, 3, 4), 6);
        // A row's end belongs to the next row unless it ends the line.
        assert_eq!(row_index_at_cells("f(x)", 0..2, false, &[], 9, 4), 1);
    }

    #[test]
    fn the_character_covering_a_cell_is_found_at_or_before_it() {
        // 日 covers cells 1 and 2, 本 cells 3 and 4.
        assert_eq!(index_at_or_before_cells("a日本", 0, 4), 0);
        assert_eq!(index_at_or_before_cells("a日本", 2, 4), 1);
        assert_eq!(index_at_or_before_cells("a日本", 3, 4), 4);
        assert_eq!(index_at_or_before_cells("a日本", 10, 4), 4);
        // A tab covers the cells up to its stop, so cell 2 lands on it.
        assert_eq!(index_at_or_before_cells("\tb", 2, 4), 0);
        assert_eq!(index_at_or_before_cells("\tb", 4, 4), 1);
        assert_eq!(index_at_or_before_cells("", 3, 4), 0);
    }

    #[test]
    fn continuation_rows_keep_the_first_rows_indentation_when_it_fits() {
        let width = WrapWidth {
            columns: 10,
            tab_size: 4,
        };
        let wrap = wrap_line("    aaa bb ccc", &[], width);
        assert_eq!(wrap.breaks, [11]);
        assert_eq!(wrap.indent, 4);
        // Rows after the first have eight cells left.
        let wrap = wrap_line("  aaa bbbbbbbbb", &[], width);
        assert_eq!(wrap.breaks, [6, 14]);
        assert_eq!(wrap.indent, 2);
        // An indent over half the row leaves continuations at column 0.
        let wrap = wrap_line("      aaa bbb", &[], width);
        assert_eq!((wrap.breaks.as_slice(), wrap.indent), (&[10][..], 0));
        let tabs = wrap_line("\taaa bb ccc", &[], width);
        assert_eq!((tabs.breaks.as_slice(), tabs.indent), (&[8][..], 4));
        // An unwrapped line keeps no indent.
        assert_eq!(wrap_line("    a", &[], width).indent, 0);
    }

    #[test]
    fn maps_rows_to_lines_and_positions() {
        let text = ["one two three", "", "four"];
        let mut map = WrapMap::new(3);
        assert_eq!(
            (map.row_count(), map.position(2), map.row_of(0, 9)),
            (3, (2, 0), 0)
        );
        let width = WrapWidth {
            columns: 8,
            tab_size: 4,
        };
        assert!(map.set_width(Some(width), 3, |line| text[line].into()));
        assert!(!map.set_width(Some(width), 3, |line| text[line].into()));
        assert_eq!(map.row_count(), 4);
        assert_eq!(map.rows(0), 0..2);
        assert_eq!(map.rows(2), 3..4);
        assert_eq!(map.position(1), (0, 1));
        assert_eq!(map.position(3), (2, 0));
        assert_eq!(map.row_of(0, 7), 0);
        assert_eq!(map.row_of(0, 8), 1);
        assert_eq!(map.row_of(0, 13), 1);
        assert_eq!(map.row_range(0, 0, 13), 0..8);
        assert_eq!(map.row_range(0, 1, 13), 8..13);
        assert_eq!(map.row_range(1, 0, 0), 0..0);
        map.set_width(None, 3, |line| text[line].into());
        assert_eq!((map.row_count(), map.lines().len()), (3, 0));
    }

    #[test]
    #[allow(clippy::single_range_in_vec_init)]
    fn hidden_lines_have_no_rows() {
        let text = ["one two three", "b", "c", "four", "five"];
        let mut map = WrapMap::new(5);
        map.set_hidden([1..3].into());
        assert_eq!(map.row_count(), 3);
        assert!(map.is_hidden(2) && !map.is_hidden(3));
        assert_eq!(map.rows(1), 1..1);
        assert_eq!(map.rows(3), 1..2);
        assert_eq!(
            (map.position(0), map.position(1), map.position(2)),
            ((0, 0), (3, 0), (4, 0))
        );
        // Hidden lines stay mapped while wrapping, and a trailing run has no
        // rows at the end.
        let width = WrapWidth {
            columns: 8,
            tab_size: 4,
        };
        map.set_width(Some(width), 5, |line| text[line].into());
        assert_eq!(map.row_count(), 4);
        assert_eq!(map.position(2), (3, 0));
        map.set_hidden([3..5].into());
        assert_eq!((map.row_count(), map.position(3)), (4, (2, 0)));
        assert_eq!(map.rows(4), 4..4);
        // Edits keep the hidden lines hidden, and showing them again restores
        // the plain mapping.
        map.edit(4, None, |line| text[line].into());
        assert_eq!(map.row_count(), 4);
        map.set_hidden(Vec::new());
        map.set_width(None, 4, |line| text[line].into());
        assert_eq!((map.row_count(), map.position(2)), (4, (2, 0)));
    }

    #[test]
    #[allow(clippy::single_range_in_vec_init)]
    fn a_gap_is_one_row_that_belongs_to_no_line() {
        let text = ["one two three", "b", "c", "four", "five"];
        let mut map = WrapMap::new(5);
        map.set_hidden_with_gaps([1..3].into(), [1..3].into());
        assert_eq!(map.row_count(), 4);
        assert_eq!(map.rows(1), 2..2);
        assert_eq!(map.gap_row(1), Some(1..3));
        assert_eq!((map.gap_row(0), map.gap_row(2)), (None, None));
        assert_eq!(map.position(1), (3, 0));
        assert!(map.block_row(1).is_none() && map.zone_row(1).is_none());
        assert_eq!((map.text_row(1, true), map.text_row(1, false)), (2, 0));
        // Wrapping keeps the gap's row, and a gap ending the text reports the
        // text row above it.
        let width = WrapWidth {
            columns: 8,
            tab_size: 4,
        };
        map.set_width(Some(width), 5, |line| text[line].into());
        assert_eq!(map.gap_row(2), Some(1..3));
        map.set_hidden_with_gaps([3..5].into(), [3..5].into());
        assert_eq!(map.gap_row(4), Some(3..5));
        assert_eq!(map.position(4), map.position(3));
        assert_eq!(map.row_count(), 5);
        // Without a gap the hidden lines have no row at all.
        map.set_hidden([3..5].into());
        assert_eq!((map.row_count(), map.gap_row(4)), (4, None));
    }

    fn block(line: usize, texts: &[&str]) -> Block {
        Block {
            line,
            lines: texts
                .iter()
                .map(|text| BlockLine {
                    text: (*text).into(),
                    highlights: Vec::new(),
                    marks: Vec::new(),
                    key: None,
                })
                .collect(),
        }
    }

    #[test]
    fn block_rows_sit_above_their_line_and_belong_to_none() {
        let mut map = WrapMap::new(4);
        assert!(map.set_blocks(vec![block(2, &["x", "y"]), block(0, &["z"])]));
        assert!(!map.set_blocks(vec![block(0, &["z"]), block(2, &["x", "y"])]));
        // z, l0, l1, x, y, l2, l3
        assert_eq!(map.row_count(), 7);
        assert_eq!((map.first_row(0), map.rows(0)), (1, 1..2));
        assert_eq!(map.rows(1), 2..3);
        assert_eq!((map.first_row(2), map.rows(2)), (5, 5..6));
        assert_eq!(map.rows(3), 6..7);
        assert_eq!(map.row_of(2, 0), 5);
        let positions: Vec<_> = (0..7).map(|row| map.position(row)).collect();
        assert_eq!(
            positions,
            [(0, 0), (0, 0), (1, 0), (2, 0), (2, 0), (2, 0), (3, 0)]
        );
        let shown: Vec<_> = (0..7)
            .map(|row| map.block_row(row).map(|row| row.block_line.text.as_str()))
            .collect();
        assert_eq!(
            shown,
            [Some("z"), None, None, Some("x"), Some("y"), None, None]
        );
        // A step onto a block row goes on in its direction.
        assert_eq!(map.text_row(3, true), 5);
        assert_eq!(map.text_row(4, false), 2);
        assert_eq!(map.text_row(0, false), 1);
        assert_eq!(map.text_row(2, false), 2);
        // Blocks past the last line clamp to it, and ones on a line join.
        map.set_blocks(vec![block(9, &["a"]), block(3, &["b"])]);
        assert_eq!(map.blocks().map(|b| b.line).collect::<Vec<_>>(), [3]);
        assert_eq!(map.blocks().next().unwrap().lines.len(), 2);
        map.set_blocks(Vec::new());
        assert_eq!((map.row_count(), map.rows(2)), (4, 2..3));
    }

    #[test]
    #[allow(clippy::single_range_in_vec_init)]
    fn block_rows_wrap_and_hide_with_their_line() {
        let text = ["one", "two", "three", "four"];
        let width = WrapWidth {
            columns: 8,
            tab_size: 4,
        };
        let mut map = WrapMap::new(4);
        map.set_blocks(vec![block(1, &["aaa bbb ccc ddd", "e"]), block(3, &["f"])]);
        map.set_width(Some(width), 4, |line| text[line].into());
        // The first block line wraps into two rows.
        assert_eq!(map.row_count(), 4 + 3 + 1);
        let rows: Vec<_> = (1..4)
            .map(|row| map.block_row(row).map(|row| row.range))
            .collect();
        assert_eq!(rows, [Some(0..8), Some(8..15), Some(0..1)]);
        assert_eq!(map.rows(1), 4..5);
        // A fold hides the blocks above its lines.
        map.set_hidden([1..3].into());
        assert_eq!(map.row_count(), 1 + 2);
        assert_eq!((map.rows(1), map.rows(3)), (1..1, 2..3));
        assert!(map.block_row(1).is_some());
        assert_eq!(map.position(1), (3, 0));
        map.set_hidden(Vec::new());
        assert_eq!(map.row_count(), 8);
        // Narrowing the width rewraps blocks.
        map.set_width(None, 4, |line| text[line].into());
        assert_eq!(map.row_count(), 4 + 2 + 1);
    }

    #[test]
    fn blocks_follow_their_lines_through_edits() {
        let text = ["a", "b", "c", "d", "e"];
        let at = |map: &WrapMap| map.blocks().map(|block| block.line).collect::<Vec<_>>();
        let change = |first, old_end, new_end| {
            Some(LineChange {
                first,
                old_end,
                new_end,
                columns: None,
            })
        };
        let mut map = WrapMap::new(5);
        map.set_blocks(vec![block(1, &["x"]), block(3, &["y"])]);
        // A line inserted above shifts both; one inserted in between, only
        // the lower.
        map.edit(6, change(0, 1, 2), |line| text[line.min(4)].into());
        assert_eq!(at(&map), [2, 4]);
        map.edit(7, change(3, 3, 4), |line| text[line.min(4)].into());
        assert_eq!(at(&map), [2, 5]);
        // Lines replaced under a block keep it at the replacement's start.
        map.edit(5, change(1, 3, 1), |line| text[line.min(4)].into());
        assert_eq!(at(&map), [1, 3]);
        // Merging replaced lines joins their blocks.
        map.edit(3, change(0, 4, 2), |line| text[line.min(4)].into());
        assert_eq!(at(&map), [0]);
        assert_eq!(map.blocks().next().unwrap().lines.len(), 2);
        // An edit that is not described clamps them to the text.
        map.edit(1, None, |line| text[line].into());
        assert_eq!((at(&map), map.row_count()), (vec![0], 3));
    }

    fn frames(map: &WrapMap) -> Vec<(u64, Range<usize>)> {
        map.zone_frames().collect()
    }

    fn zone_lines(map: &WrapMap) -> Vec<(u64, usize)> {
        map.zones()
            .iter()
            .map(|zone| (zone.key, zone.line))
            .collect()
    }

    #[test]
    fn zone_rows_sit_above_their_line_or_below_the_last_and_belong_to_none() {
        let mut map = WrapMap::new(4);
        assert!(map.set_zone(1, 2, 2));
        assert!(map.set_zone(2, 4, 1));
        assert!(!map.set_zone(2, 4, 1));
        // l0, l1, z, z, l2, l3, z
        assert_eq!(map.row_count(), 7);
        assert_eq!((map.first_row(2), map.rows(2)), (4, 4..5));
        assert_eq!(map.rows(3), 5..6);
        assert_eq!(frames(&map), [(1, 2..4), (2, 6..7)]);
        let zone_at = |row| map.zone_row(row).map(|zone| (zone.key, zone.index));
        assert_eq!(
            (0..8).map(zone_at).collect::<Vec<_>>(),
            [
                None,
                None,
                Some((1, 0)),
                Some((1, 1)),
                None,
                None,
                Some((2, 0)),
                None
            ]
        );
        // A zone row reports the line below; one past the end, the last text row.
        assert_eq!([map.position(2), map.position(3)], [(2, 0), (2, 0)]);
        assert_eq!(map.position(6), (3, 0));
        // A step onto a zone row goes on in its direction, or back at the end.
        assert_eq!(map.text_row(2, true), 4);
        assert_eq!(map.text_row(3, false), 1);
        assert_eq!(map.text_row(6, true), 5);
        assert_eq!(map.text_row(6, false), 5);
        assert_eq!(map.text_row(4, true), 4);
        // Rows resize in place and zones drop by key.
        assert!(map.set_zone(1, 2, 3));
        assert_eq!(map.row_count(), 8);
        assert!(map.remove_zone(1));
        assert!(!map.remove_zone(1));
        assert_eq!((map.row_count(), frames(&map)), (5, vec![(2, 4..5)]));
        // Lines past the count clamp to the end.
        assert!(map.set_zone(3, 9, 0));
        assert_eq!(zone_lines(&map), [(2, 4), (3, 4)]);
        // A zone without rows has no frame.
        assert_eq!(frames(&map), [(2, 4..5)]);
    }

    #[test]
    fn a_lines_rows_are_its_zones_then_its_block_then_its_text() {
        let mut map = WrapMap::new(4);
        map.set_blocks(vec![block(2, &["x"])]);
        map.set_zone(1, 2, 2);
        map.set_zone(2, 2, 1);
        map.set_zone(3, 0, 1);
        // z, l0, l1, z1, z1, z2, x, l2, l3
        assert_eq!(map.row_count(), 9);
        assert_eq!(frames(&map), [(3, 0..1), (1, 3..5), (2, 5..6)]);
        assert_eq!(map.first_row(2), 7);
        assert!(map.block_row(6).is_some());
        assert!(
            (0..9)
                .filter(|row| *row != 6)
                .all(|row| map.block_row(row).is_none())
        );
        assert_eq!(map.zone_row(5).map(|zone| zone.key), Some(2));
        assert!(map.zone_row(6).is_none());
        // Moving a zone to another line puts it after that line's zones.
        map.set_zone(3, 2, 1);
        assert_eq!(zone_lines(&map), [(1, 2), (2, 2), (3, 2)]);
        // Staying on its line keeps its place.
        map.set_zone(1, 2, 4);
        assert_eq!(zone_lines(&map), [(1, 2), (2, 2), (3, 2)]);
    }

    #[test]
    #[allow(clippy::single_range_in_vec_init)]
    fn zones_hide_with_their_line_and_ignore_wrapping() {
        let text = ["aaa bbb ccc ddd", "b", "c", "d"];
        let mut map = WrapMap::new(4);
        map.set_zone(1, 1, 2);
        map.set_zone(2, 4, 1);
        let wrap = WrapWidth {
            columns: 7,
            tab_size: 4,
        };
        map.set_width(Some(wrap), 4, |line| text[line].into());
        // The first line wraps into two rows.
        assert_eq!(frames(&map), [(1, 2..4), (2, 7..8)]);
        // A fold hides the zones above its lines, and the end zone with the
        // last line.
        map.set_hidden(vec![1..2]);
        assert_eq!(frames(&map), [(2, 4..5)]);
        map.set_hidden(vec![3..4]);
        assert_eq!(frames(&map), [(1, 2..4)]);
        assert_eq!(map.row_count(), 6);
        assert!(map.zone_row(5).is_none());
        map.set_hidden(Vec::new());
        map.set_width(None, 4, |line| text[line].into());
        assert_eq!(frames(&map), [(1, 1..3), (2, 6..7)]);
    }

    #[test]
    fn zones_follow_their_lines_through_edits() {
        let text = ["a", "b", "c", "d", "e"];
        let change = |first, old_end, new_end| {
            Some(LineChange {
                first,
                old_end,
                new_end,
                columns: None,
            })
        };
        let mut map = WrapMap::new(5);
        map.set_zone(1, 1, 1);
        map.set_zone(2, 3, 1);
        map.set_zone(3, 5, 1);
        // A line inserted above shifts all, the end zone too.
        map.edit(6, change(0, 1, 2), |line| text[line.min(4)].into());
        assert_eq!(zone_lines(&map), [(1, 2), (2, 4), (3, 6)]);
        // Lines inserted at the end keep the end zone below them.
        map.edit(8, change(6, 6, 8), |line| text[line.min(4)].into());
        assert_eq!(zone_lines(&map), [(1, 2), (2, 4), (3, 8)]);
        // Deleting a zone's line moves it to the start of the edit.
        map.edit(5, change(1, 4, 1), |line| text[line.min(4)].into());
        assert_eq!(zone_lines(&map), [(1, 1), (2, 1), (3, 5)]);
        assert_eq!(map.row_count(), 8);
        // Deleting the last lines keeps the end zone at the end.
        map.edit(3, change(2, 4, 2), |line| text[line.min(4)].into());
        assert_eq!(zone_lines(&map), [(1, 1), (2, 1), (3, 3)]);
        // An edit that is not described clamps them to the text.
        map.edit(1, None, |line| text[line].into());
        assert_eq!(zone_lines(&map), [(1, 1), (2, 1), (3, 1)]);
        assert_eq!(map.row_count(), 4);
    }

    /// Inline text that follows a line's text, as a language server's hints
    /// do: two cells before each `b` and one after each `é`.
    fn hints(text: &str) -> Vec<Inlay> {
        let mut inlays = Vec::new();
        for (at, character) in text.char_indices() {
            match character {
                'b' => inlays.push(before(at, 2)),
                'é' => inlays.push(after(at + character.len_utf8(), 1)),
                _ => {}
            }
        }
        inlays.sort_by_key(|inlay| (inlay.column, !inlay.after));
        inlays
    }

    /// The [`hints`] of every line that has some.
    fn line_hints(line_count: usize, text: impl Fn(usize) -> String) -> Vec<(usize, Vec<Inlay>)> {
        (0..line_count)
            .map(|line| (line, hints(&text(line))))
            .filter(|(_, inlays)| !inlays.is_empty())
            .collect()
    }

    #[test]
    fn rewrapping_changed_lines_matches_a_full_rebuild() {
        rewrap_lines(false);
    }

    #[test]
    fn rewrapping_lines_with_inline_text_matches_a_full_rebuild() {
        rewrap_lines(true);
    }

    /// Edit lines, setting their [`hints`] again after each edit with
    /// `inline`, and check the map against one built whole.
    fn rewrap_lines(inline: bool) {
        let width = WrapWidth {
            columns: 7,
            tab_size: 4,
        };
        let line = |model: &BufferModel, line: usize| {
            let range = model.line_range(line);
            model.read(range).trim_end_matches(['\n', '\r']).to_owned()
        };
        let mut model =
            BufferModel::from_text("alpha beta gamma\n\tdelta\nepsilon zeta eta\ntheta");
        let mut map = WrapMap::new(model.line_count());
        map.set_width(Some(width), model.line_count(), |at| line(&model, at));
        let hinted = |map: &mut WrapMap, model: &BufferModel| {
            if inline {
                map.set_inlays(line_hints(model.line_count(), |at| line(model, at)), |at| {
                    line(model, at)
                });
            }
        };
        hinted(&mut map, &model);
        type Edit = (fn(&BufferModel) -> Range<usize>, &'static str);
        let edits: [Edit; 8] = [
            (|_| 6..6, "and more words "),
            (
                |model| model.line_range(1).start..model.line_range(2).end,
                "",
            ),
            (|_| 3..3, "\nsplit across\nthree lines here\n"),
            (|model| model.len()..model.len(), "\n\n trailing words"),
            (|_| 0..10, ""),
            (|model| 2..model.len() - 3, "x"),
            (|model| 0..model.len(), "a b c d e f g h\n日本語の文章\n"),
            (|_| 2..2, "é bé b\nbb"),
        ];
        for (range, text) in edits {
            let revision = model.revision();
            let range = range(&model);
            model.replace(range, text).unwrap();
            // Several commits between syncs compose.
            model.replace(0..0, "z ").unwrap();
            let change = model.line_changes_since(revision);
            assert!(change.is_some());
            map.edit(model.line_count(), change, |at| line(&model, at));
            hinted(&mut map, &model);
            let mut full = WrapMap::new(model.line_count());
            hinted(&mut full, &model);
            full.set_width(Some(width), model.line_count(), |at| line(&model, at));
            assert_eq!(map.lines(), full.lines(), "after {text:?}");
            assert_eq!(map.first_rows, full.first_rows);
            assert_eq!(map.inlays, full.inlays);
        }
        assert_eq!(model.line_changes_since(model.revision()), None);
        assert!(model.line_changes_since(0).is_some());
        for _ in 0..64 {
            model.replace(0..0, "x").unwrap();
        }
        assert_eq!(model.line_changes_since(0), None);
    }

    /// A replacement of characters `at..at + removed` of a line by `text`.
    type LineEdit = (usize, usize, String);

    /// Edit one line, setting its [`hints`] again after each edit with
    /// `inline`, and check its wrap against wrapping it whole.
    fn rewrap_after(original: &str, edits: &[Vec<LineEdit>], columns: usize, inline: bool) {
        let width = WrapWidth {
            columns,
            tab_size: 4,
        };
        let mut model = BufferModel::from_text(original);
        let mut map = WrapMap::new(1);
        map.set_width(Some(width), 1, |_| model.text());
        let inlays = |text: &str| if inline { hints(text) } else { Vec::new() };
        let hinted = |map: &mut WrapMap, text: String| {
            let inlays = inlays(&text);
            let lines = if inlays.is_empty() {
                Vec::new()
            } else {
                vec![(0, inlays)]
            };
            map.set_inlays(lines, |_| text.clone());
        };
        hinted(&mut map, model.text());
        for commits in edits {
            let revision = model.revision();
            for (at, removed, text) in commits {
                let current = model.text();
                let offset = |chars: usize| {
                    current
                        .char_indices()
                        .nth(chars)
                        .map_or(current.len(), |(offset, _)| offset)
                };
                let start = offset(*at);
                let end = offset(at + removed).max(start);
                model.replace(start..end, text).unwrap();
            }
            let change = model.line_changes_since(revision);
            if model.revision() != revision {
                assert!(change.is_some_and(|change| change.columns.is_some()));
            }
            map.edit(1, change, |_| model.text());
            hinted(&mut map, model.text());
            let text = model.text();
            assert_eq!(map.lines()[0], wrap_line(&text, &inlays(&text), width));
        }
    }

    proptest::proptest! {
        #![proptest_config(proptest::prelude::ProptestConfig::with_cases(256))]

        /// Rewrapping a line after edits within it, one commit or several,
        /// matches wrapping it whole, with or without inline text.
        #[test]
        fn rewrapping_one_line_matches_wrapping_it_whole(
            original in "[ab \t é漢]{0,300}",
            edits in proptest::collection::vec(
                proptest::collection::vec(
                    (0..320usize, 0..6usize, "[ab \t é漢]{0,8}"),
                    1..4,
                ),
                1..6,
            ),
            columns in 1..24usize,
            inline: bool,
        ) {
            rewrap_after(&original, &edits, columns, inline);
        }
    }
}
