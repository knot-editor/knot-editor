//! Folding: collapsed line regions. A collapsed fold keeps its first line
//! visible, with a placeholder after it, and hides the lines through its last
//! from rows, painting, and the caret. A hidden fold hides every line of its
//! range and shows one row in their place.
//!
//! A view holds its collapsed folds as anchored byte ranges from the start of
//! the first line to the end of the last line's content, so edits keep a fold
//! over the same text. Folds are per view and never recorded in the buffer.

use super::*;
use std::sync::Arc;

/// One collapsed fold.
pub struct Fold {
    range: Option<AnchoredRangeId>,
    /// The fold's lines, from its first through its last, as of the last
    /// refresh; `None` once an edit left fewer than two lines.
    lines: Option<Range<usize>>,
    /// Whether the fold hides its first line too, behind a row of its own.
    hidden: bool,
}

/// Which hidden lines of a hidden fold to show again.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FoldReveal {
    /// The lines at the start of the fold, above its row.
    Above,
    /// The lines at the end of the fold, below its row.
    Below,
    /// Every line: the fold goes away.
    All,
}

impl EditorState {
    /// The collapsed folds as line ranges, the first line to one past the
    /// last, ordered by first line and then outermost first.
    pub fn folds(&self) -> Vec<Range<usize>> {
        let mut folds: Vec<Range<usize>> = self
            .folds
            .iter()
            .filter_map(|fold| fold.lines.clone())
            .collect();
        folds.sort_by_key(|lines| (lines.start, std::cmp::Reverse(lines.end)));
        folds
    }

    /// The collapsed folds as byte ranges, from the start of the first line to
    /// the end of the last line's content, ordered like [`Self::folds`].
    pub(crate) fn fold_bytes(&self, model: &BufferModel) -> Vec<Range<usize>> {
        let mut bytes: Vec<Range<usize>> = self
            .folds
            .iter()
            .filter(|fold| fold.lines.is_some() && !fold.hidden)
            .filter_map(|fold| model.resolve_view_position(fold.range))
            .collect();
        bytes.sort_by_key(|range| (range.start, std::cmp::Reverse(range.end)));
        bytes
    }

    /// Replace the collapsed folds with those over the byte ranges `bytes`,
    /// clamped to the text; ranges left within one line are dropped. Hidden
    /// folds stay.
    pub(crate) fn restore_folds(&mut self, bytes: &[Range<usize>], buffer: &mut BufferModel) {
        self.unfold_where(buffer, |_, hidden| !hidden);
        let model = &*buffer;
        let line = |offset: usize| {
            let mut offset = offset.min(model.len());
            while !model.is_char_boundary(offset) {
                offset -= 1;
            }
            flat_byte_to_position(model, offset).0
        };
        let lines: Vec<Range<usize>> = bytes
            .iter()
            .map(|range| line(range.start)..line(range.end) + 1)
            .collect();
        self.fold_all_of(&lines, false, buffer);
    }

    /// Whether `line` is the first line of a collapsed fold.
    pub fn is_fold_start(&self, line: usize) -> bool {
        self.folds
            .iter()
            .any(|fold| fold.lines.as_ref().is_some_and(|lines| lines.start == line))
    }

    /// Resolve every fold against `model` and hide their lines.
    pub(crate) fn sync_folds(&mut self, model: &BufferModel) {
        if self.folds.is_empty() {
            return;
        }
        for fold in &mut self.folds {
            fold.lines = model
                .resolve_view_position(fold.range)
                .map(|range| {
                    let first = flat_byte_to_position(model, range.start).0;
                    let last = flat_byte_to_position(model, range.end).0;
                    first..last + 1
                })
                .filter(|lines| lines.len() > if fold.hidden { 0 } else { 1 });
        }
        let runs = |hidden: Option<bool>| {
            let mut runs: Vec<Range<usize>> = self
                .folds
                .iter()
                .filter(|fold| hidden.is_none_or(|hidden| fold.hidden == hidden))
                .filter_map(|fold| {
                    let lines = fold.lines.as_ref()?;
                    Some(if fold.hidden {
                        lines.clone()
                    } else {
                        lines.start + 1..lines.end
                    })
                })
                .collect();
            runs.sort_by_key(|lines| lines.start);
            let mut merged: Vec<Range<usize>> = Vec::new();
            for lines in runs {
                match merged.last_mut() {
                    Some(last) if lines.start <= last.end => last.end = last.end.max(lines.end),
                    _ => merged.push(lines),
                }
            }
            merged
        };
        let (all, gaps) = (runs(None), runs(Some(true)));
        self.wrap.set_hidden_with_gaps(all, gaps);
    }

    /// Collapse the lines `lines`, from the first through one before the end,
    /// keeping the first visible. Does nothing for a fold already collapsed.
    /// Returns whether `lines` is a range of at least two lines in the text.
    pub fn fold(&mut self, lines: Range<usize>, buffer: &mut BufferModel) -> bool {
        let valid = lines.len() >= 2 && lines.end <= buffer.line_count();
        if valid {
            self.fold_all_of(&[lines], false, buffer);
        }
        valid
    }

    /// Hide the lines `lines` behind a row of their own, as [`Self::fold`]
    /// does for a collapsed fold. Returns whether `lines` is a non-empty range
    /// within the text.
    pub fn fold_hidden(&mut self, lines: Range<usize>, buffer: &mut BufferModel) -> bool {
        let valid = !lines.is_empty() && lines.end <= buffer.line_count();
        if valid {
            self.fold_all_of(&[lines], true, buffer);
        }
        valid
    }

    /// The folds as line ranges with whether each is hidden, in the order of
    /// [`Self::folds`].
    pub fn fold_list(&self) -> Vec<(Range<usize>, bool)> {
        let mut folds: Vec<(Range<usize>, bool)> = self
            .folds
            .iter()
            .filter_map(|fold| Some((fold.lines.clone()?, fold.hidden)))
            .collect();
        folds.sort_by_key(|(lines, _)| (lines.start, std::cmp::Reverse(lines.end)));
        folds
    }

    /// The hidden folds as line ranges, in the order of [`Self::folds`].
    pub fn hidden_folds(&self) -> Vec<Range<usize>> {
        let mut folds = self.fold_list();
        folds.retain(|(_, hidden)| *hidden);
        folds.into_iter().map(|(lines, _)| lines).collect()
    }

    /// Show again `count` lines (at least one) of the hidden fold over
    /// `lines`, from the start or the end; the fold goes away when none
    /// would stay hidden.
    pub fn reveal_fold(
        &mut self,
        lines: &Range<usize>,
        reveal: FoldReveal,
        count: usize,
        buffer: &mut BufferModel,
    ) {
        let count = count.max(1);
        let rest = match reveal {
            FoldReveal::Above => lines.start.saturating_add(count)..lines.end,
            FoldReveal::Below => lines.start..lines.end.saturating_sub(count),
            FoldReveal::All => lines.start..lines.start,
        };
        if rest.is_empty() {
            self.unfold_where(buffer, |fold, hidden| hidden && fold == lines);
            return;
        }
        let top = self.top_offset(&*buffer);
        let Some(at) = self
            .folds
            .iter()
            .position(|fold| fold.hidden && fold.lines.as_ref() == Some(lines))
        else {
            return;
        };
        let old = self.folds.remove(at);
        buffer.remove_view_position(old.range);
        self.add_fold(rest, true, buffer);
        self.after_fold_change(top, buffer);
    }

    /// Fold the lines an extension named, `start` through `last` inclusive,
    /// hidden or collapsed; see [`Self::fold`] and [`Self::fold_hidden`].
    pub fn fold_through(
        &mut self,
        start: u64,
        last: u64,
        hidden: bool,
        buffer: &mut BufferModel,
    ) -> bool {
        let lines = usize::try_from(start).ok().zip(usize::try_from(last).ok());
        lines
            .and_then(|(start, last)| Some(start..last.checked_add(1)?))
            .is_some_and(|lines| {
                if hidden {
                    self.fold_hidden(lines, buffer)
                } else {
                    self.fold(lines, buffer)
                }
            })
    }

    /// Expand the fold over the lines `start` through `last` inclusive, if
    /// there is one.
    pub fn unfold_through(&mut self, start: u64, last: u64, buffer: &mut BufferModel) {
        let lines = usize::try_from(start).ok().zip(usize::try_from(last).ok());
        if let Some(lines) = lines.and_then(|(start, last)| Some(start..last.checked_add(1)?)) {
            self.unfold(&lines, buffer);
        }
    }

    /// Add a fold over `lines`, hidden or collapsed, without hiding anything
    /// yet.
    fn add_fold(&mut self, lines: Range<usize>, hidden: bool, buffer: &mut BufferModel) {
        let start = to_flat_byte(buffer, lines.start, 0);
        let last = lines.end - 1;
        let end = to_flat_byte(buffer, last, line_end(buffer, last));
        self.folds.push(Fold {
            range: buffer.add_view_position(start..end),
            lines: Some(lines),
            hidden,
        });
    }

    /// Fold every range of `all` that is a valid, unfolded range, hidden or
    /// collapsed, and hide their lines once.
    fn fold_all_of(&mut self, all: &[Range<usize>], hidden: bool, buffer: &mut BufferModel) {
        let model = &*buffer;
        let top = self.top_offset(model);
        let existing = self.folds();
        let shortest = if hidden { 1 } else { 2 };
        let new: Vec<Range<usize>> = all
            .iter()
            .filter(|lines| {
                lines.len() >= shortest
                    && lines.end <= model.line_count()
                    && !existing.contains(lines)
            })
            .cloned()
            .collect();
        if new.is_empty() {
            return;
        }
        for lines in new {
            self.add_fold(lines, hidden, buffer);
        }
        self.after_fold_change(top, buffer);
        // The caret and selection leave the lines the folds hide.
        let model = &*buffer;
        if self.wrap.is_hidden(self.cursor_line) || self.wrap.is_hidden(self.anchor_line) {
            let line =
                self.wrap
                    .hidden_range(self.cursor_line)
                    .map_or(self.cursor_line, |hidden| {
                        match hidden.start.checked_sub(1) {
                            Some(line) => line,
                            None => hidden.end.min(model.line_count() - 1),
                        }
                    });
            self.cursor_line = line;
            self.cursor_col = self.cursor_col.min(line_end(model, line));
            self.has_selection = false;
            self.preferred_column = None;
            self.finish_position_change(buffer);
        }
    }

    /// The regions the language's `folds` query or, without one, the text's
    /// indentation offers, as line ranges ordered by first line.
    pub(crate) fn fold_regions(&self, buffer: &BufferModel) -> Arc<[Range<usize>]> {
        buffer.fold_regions()
    }

    /// The uncollapsed region the Fold command collapses: the innermost one
    /// that starts on the caret's line or encloses it.
    pub(crate) fn fold_at_caret(&mut self, buffer: &mut BufferModel) {
        let line = self.cursor_line;
        let collapsed = self.folds();
        let region = self
            .fold_regions(buffer)
            .iter()
            .filter(|lines| lines.start <= line && line < lines.end && !collapsed.contains(lines))
            .max_by_key(|lines| (lines.start, std::cmp::Reverse(lines.end)))
            .cloned();
        if let Some(region) = region {
            self.fold_all_of(&[region], false, buffer);
        }
    }

    /// Expand the outermost fold collapsed on the caret's line.
    pub(crate) fn unfold_at_caret(&mut self, buffer: &mut BufferModel) -> bool {
        let line = self.cursor_line;
        let Some(lines) = self.folds().into_iter().find(|lines| lines.start == line) else {
            return false;
        };
        self.unfold(&lines, buffer);
        true
    }

    /// Toggle the fold that starts on `line`: expand the outermost collapsed
    /// one, else collapse the region starting there. `recursive` also
    /// expands or collapses every fold or region nested inside.
    pub fn toggle_fold_at_line(&mut self, line: usize, recursive: bool, buffer: &mut BufferModel) {
        if let Some(lines) = self.folds().into_iter().find(|lines| lines.start == line) {
            if recursive {
                self.unfold_where(buffer, |fold, _| {
                    lines.start <= fold.start && fold.end <= lines.end
                });
            } else {
                self.unfold(&lines, buffer);
            }
            return;
        }
        let regions = self.fold_regions(buffer);
        let Some(region) = regions.iter().find(|lines| lines.start == line) else {
            return;
        };
        if recursive {
            let nested: Vec<_> = regions
                .iter()
                .filter(|lines| region.start <= lines.start && lines.end <= region.end)
                .cloned()
                .collect();
            self.fold_all_of(&nested, false, buffer);
        } else {
            self.fold_all_of(std::slice::from_ref(region), false, buffer);
        }
    }

    /// The foldable lines among `lines` that are not hidden: each with whether
    /// it starts a collapsed fold, in line order.
    pub fn fold_marks(&self, lines: Range<usize>, buffer: &BufferModel) -> Vec<(usize, bool)> {
        let mut marks: Vec<(usize, bool)> = buffer
            .fold_starts(lines.clone())
            .into_iter()
            .map(|start| (start, self.is_fold_start(start)))
            .collect();
        // Manual folds have no region behind them.
        for fold in self.folds() {
            if lines.contains(&fold.start) && !marks.iter().any(|(line, _)| *line == fold.start) {
                marks.push((fold.start, true));
            }
        }
        marks.sort_by_key(|(line, _)| *line);
        marks.dedup_by_key(|(line, _)| *line);
        marks.retain(|(line, _)| !self.wrap.is_hidden(*line));
        marks
    }

    /// Collapse every region of the text.
    pub(crate) fn fold_all_regions(&mut self, buffer: &mut BufferModel) {
        let regions = self.fold_regions(buffer);
        self.fold_all_of(&regions, false, buffer);
    }

    /// Expand every fold.
    pub(crate) fn unfold_all_folds(&mut self, buffer: &mut BufferModel) {
        self.unfold_where(buffer, |_, _| true);
    }

    /// Expand the collapsed fold over exactly `lines`, if there is one.
    pub fn unfold(&mut self, lines: &Range<usize>, buffer: &mut BufferModel) {
        self.unfold_where(buffer, |fold, _| fold == lines);
    }

    /// Expand the folds hiding the caret's line, so the caret shows.
    pub(crate) fn reveal_caret_folds(&mut self, buffer: &mut BufferModel) {
        let line = self.cursor_line;
        if self.wrap.is_hidden(line) {
            self.unfold_where(buffer, |fold, hidden| {
                fold.start <= line && line < fold.end && (hidden || fold.start < line)
            });
        }
    }

    /// Remove the folds `remove` selects from their lines and whether they
    /// are hidden, and any whose text is gone.
    fn unfold_where(
        &mut self,
        buffer: &mut BufferModel,
        remove: impl Fn(&Range<usize>, bool) -> bool,
    ) {
        let top = self.top_offset(&*buffer);
        let (gone, kept): (Vec<Fold>, Vec<Fold>) = std::mem::take(&mut self.folds)
            .into_iter()
            .partition(|fold| {
                fold.lines
                    .as_ref()
                    .is_none_or(|lines| remove(lines, fold.hidden))
            });
        self.folds = kept;
        if gone.is_empty() {
            return;
        }
        for fold in gone {
            buffer.remove_view_position(fold.range);
        }
        self.after_fold_change(top, buffer);
    }

    /// Rehide the lines after the folds changed, keeping the text that was at
    /// the top of the viewport (`top`, a byte offset) there.
    fn after_fold_change(&mut self, top: usize, buffer: &mut BufferModel) {
        let model = &*buffer;
        if self.folds.is_empty() {
            self.wrap.set_hidden(Vec::new());
        } else {
            self.sync_folds(model);
        }
        let (line, col) = flat_byte_to_position(model, top);
        self.scroll_top = self.wrap.row_of(line, col) as f32;
        self.clamp_scroll();
    }

    /// Release the anchors of every fold.
    pub(crate) fn release_folds(&mut self, buffer: &mut BufferModel) {
        let folds = std::mem::take(&mut self.folds);
        for fold in folds {
            buffer.remove_view_position(fold.range);
        }
    }

    /// `position` moved off the lines a fold hides: to the start of the line
    /// after them when moving `forward`, or the end of the fold's first line;
    /// the end of the fold's first line also when the text ends inside them.
    pub(crate) fn out_of_folds(
        &self,
        model: &BufferModel,
        position: (usize, usize),
        forward: bool,
    ) -> (usize, usize) {
        let Some(hidden) = self.wrap.hidden_range(position.0) else {
            return position;
        };
        let after = hidden.end < model.line_count();
        match hidden.start.checked_sub(1) {
            Some(first) if !(forward && after) => (first, line_end(model, first)),
            _ if after => (hidden.end, 0),
            _ => position,
        }
    }

    /// The buffer line a vertical move by lines from `line` reaches in the
    /// direction, stepping over the lines a fold hides; `line` itself when
    /// the move would end inside them.
    pub(crate) fn step_visible_line(&self, line: usize, target: usize, forward: bool) -> usize {
        match self.wrap.hidden_range(target) {
            Some(hidden) if forward => {
                if hidden.end < self.line_count {
                    hidden.end
                } else {
                    line
                }
            }
            Some(hidden) => match hidden.start.checked_sub(1) {
                Some(first) => first,
                None if hidden.end < self.line_count => hidden.end,
                None => line,
            },
            None => target,
        }
    }
}
