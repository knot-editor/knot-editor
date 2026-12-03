//! Windowed syntax: a large buffer parses only the text its editors show.

use std::ops::Range;

use super::BufferModel;
use crate::syntax::WindowSpan;

/// Text longer than this many bytes parses only around what editors show,
/// so its tree stays a few megabytes instead of tens per source megabyte.
pub const WINDOWED_SYNTAX_LEN: usize = 1 << 20;

/// How much text a window parses on each side of what an editor shows.
const WINDOW_MARGIN: usize = 64 << 10;

impl BufferModel {
    /// Record that editor `view` shows the bytes `range`, as it lays out.
    /// Returns whether the syntax window moved, so the owner notifies and
    /// the parse it needs can run.
    pub fn set_visible_range(&mut self, view: u64, range: Range<usize>) -> bool {
        match self.visible_ranges.iter_mut().find(|(id, _)| *id == view) {
            Some((_, visible)) if *visible == range => return false,
            Some((_, visible)) => *visible = range,
            None => self.visible_ranges.push((view, range)),
        }
        self.rewindow_and_parse()
    }

    /// Forget editor `view`'s visible range, as the editor goes away, so the
    /// window no longer parses around it. Returns whether the window moved.
    pub fn remove_visible_range(&mut self, view: u64) -> bool {
        let before = self.visible_ranges.len();
        self.visible_ranges.retain(|(id, _)| *id != view);
        before != self.visible_ranges.len() && self.rewindow_and_parse()
    }

    fn rewindow_and_parse(&mut self) -> bool {
        if !self.update_syntax_window() {
            return false;
        }
        let snapshot = self.buffer.snapshot();
        if let Some(syntax) = self.syntax.as_mut().filter(|syntax| syntax.needs_parse()) {
            syntax.parse_in_foreground(&snapshot, self.syntax_budget);
        }
        true
    }

    /// Point the syntax state at the text the editors show, plus a margin,
    /// when the text is large and some editor shows text outside the inner
    /// part of the current window, or a span of it serves no editor; before
    /// any editor lays out, at the top. Returns whether the window changed.
    pub(super) fn update_syntax_window(&mut self) -> bool {
        let len = self.buffer.len();
        let Some(syntax) = &self.syntax else {
            return false;
        };
        if len <= WINDOWED_SYNTAX_LEN {
            let windowed = syntax.is_windowed();
            if windowed && let Some(syntax) = &mut self.syntax {
                syntax.set_window(None);
            }
            return windowed;
        }
        let visible: Vec<Range<usize>> = if self.visible_ranges.is_empty() {
            std::iter::once(0..0).collect()
        } else {
            self.visible_ranges
                .iter()
                .map(|(_, range)| range.start.min(len)..range.end.min(len))
                .collect()
        };
        let covered = |window: &[Range<usize>]| {
            visible.iter().all(|range| {
                let start = range.start.saturating_sub(WINDOW_MARGIN / 2);
                let end = (range.end + WINDOW_MARGIN / 2).min(len);
                window
                    .iter()
                    .any(|span| span.start <= start && end <= span.end)
            }) && window.iter().all(|span| {
                visible
                    .iter()
                    .any(|range| span.start <= range.end && range.start <= span.end)
            })
        };
        if syntax.window().is_some_and(|window| covered(&window)) {
            return false;
        }
        let mut spans: Vec<Range<usize>> = visible
            .iter()
            .map(|range| {
                self.window_start(range.start.saturating_sub(WINDOW_MARGIN))
                    ..self.window_end((range.end + WINDOW_MARGIN).min(len))
            })
            .collect();
        spans.sort_by_key(|span| span.start);
        let mut merged: Vec<Range<usize>> = Vec::with_capacity(spans.len());
        for span in spans {
            match merged.last_mut() {
                Some(last) if span.start <= last.end => last.end = last.end.max(span.end),
                _ => merged.push(span),
            }
        }
        let point = |offset| self.buffer.point_of_offset(offset);
        let window = merged
            .into_iter()
            .map(|span| WindowSpan {
                start: (span.start, point(span.start)),
                end: (span.end < len).then(|| (span.end, point(span.end))),
            })
            .collect();
        if let Some(syntax) = &mut self.syntax {
            syntax.set_window(Some(window));
        }
        true
    }

    /// Where a window reaching back to `offset` starts: the nearest line at
    /// or before it that starts with content at column 0, so the parse
    /// rarely starts inside a construct, looking back at most another margin;
    /// else the start of `offset`'s line. Inside a line that starts more than
    /// a margin before `offset`, the window starts after the last `;` or `}`
    /// before it, where code minified onto one line usually starts a
    /// statement, or at `offset` when there is none.
    fn window_start(&self, offset: usize) -> usize {
        let snapshot = self.buffer.snapshot();
        let first = self.buffer.line_of_offset(offset);
        let limit = offset.saturating_sub(WINDOW_MARGIN);
        if self.buffer.line_start(first) < limit {
            let offset = self.char_floor(offset);
            let before = self.read(self.char_floor(limit)..offset);
            return before
                .rfind([';', '}'])
                .map_or(offset, |at| offset - before.len() + at + 1);
        }
        let mut line = first;
        loop {
            let start = self.buffer.line_start(line);
            let content = snapshot
                .chunk_at(start)
                .chars()
                .next()
                .is_some_and(|first| !first.is_whitespace());
            if content || line == 0 {
                return start;
            }
            if start <= limit {
                return self.buffer.line_start(first);
            }
            line -= 1;
        }
    }

    /// Where a window reaching forward to `offset` ends: the start of the
    /// next line, or the end of the text, unless that is more than a margin
    /// past `offset`, then `offset` itself.
    fn window_end(&self, offset: usize) -> usize {
        let line = self.buffer.line_of_offset(offset);
        let end = if line + 1 < self.buffer.line_count() {
            self.buffer.line_start(line + 1)
        } else {
            self.buffer.len()
        };
        if end - offset > WINDOW_MARGIN {
            self.char_floor(offset)
        } else {
            end
        }
    }

    /// The character boundary at or before `offset`.
    fn char_floor(&self, mut offset: usize) -> usize {
        while !self.buffer.is_char_boundary(offset) {
            offset -= 1;
        }
        offset
    }
}

#[cfg(test)]
mod tests;
