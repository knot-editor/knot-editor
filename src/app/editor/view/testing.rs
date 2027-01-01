//! Controls through which tests observe an editor view.

use super::*;

impl EditorView {
    pub(crate) fn placeholder(&self) -> Option<&str> {
        self.placeholder.as_deref()
    }

    pub(crate) fn interaction_bounds(&self) -> Bounds<Pixels> {
        self.bounds
    }

    /// Where a click lands on `line` in the marker lane, the bar lane, or the
    /// start of the text.
    pub(crate) fn click_point_for_test(&self, lane: Option<bool>, line: usize) -> Point<Pixels> {
        let x = match lane {
            Some(false) => 4.,
            Some(true) => self.gutter.bars_start + 2.,
            None => self.gutter.width + 2.,
        };
        point(
            self.bounds.origin.x + px(x),
            self.bounds.origin.y + px(line as f32 * self.metrics.line_height + 5.),
        )
    }
}

#[cfg(test)]
impl EditorView {
    /// The caret's x position with the caret moved to `col` on the first line.
    pub(crate) fn caret_x_at(&mut self, col: usize, window: &Window, cx: &mut App) -> Pixels {
        self.editor.update(cx, |editor, cx| {
            editor.place_for_test((0, col), (0, col), cx)
        });
        self.caret_x(self.editor.read(cx), window, cx)
    }

    /// Each text run on `line` as its length and underline color, as the
    /// view paints them.
    pub(crate) fn underline_colors_for_test(
        &self,
        line: usize,
        cx: &App,
    ) -> Vec<(usize, Option<Hsla>)> {
        let editor = self.editor.read(cx);
        let text = line_text(self.model.read(cx), line);
        self.line_runs(editor, line, &text, cx)
            .into_iter()
            .map(|run| (run.len, run.underline.and_then(|underline| underline.color)))
            .collect()
    }

    /// Each gutter marker's line and color, as the view paints them.
    pub(crate) fn gutter_colors_for_test(&self, cx: &App) -> Vec<(usize, Hsla)> {
        use crate::app::convert::ThemePaint as _;
        self.editor
            .read(cx)
            .gutter_markers()
            .iter()
            .map(|marker| (marker.line, theme(cx).paint_color(&marker.key)))
            .collect()
    }
}
