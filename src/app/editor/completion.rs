//! Where one view places its completion list.

use super::*;

impl EditorView {
    pub(super) fn completion_anchor(
        &self,
        editor: &Editor,
        window: &mut Window,
        cx: &App,
    ) -> Point<Pixels> {
        let row = editor.shown_row(self.model.read(cx), editor.caret_row());
        let x = self.text_bounds().origin.x - self.bounds.origin.x
            + self.x_in_row(editor, &row, editor.caret().1, window, cx);
        let y = px((row.index as f32 + 1. - editor.scroll_top()) * self.metrics.line_height);
        // Keep the popup, with a margin, inside the view.
        let popup = |pixels| crate::app::zoom::scaled(pixels, cx);
        let size = crate::app::design_system::popup::COMPLETION_WIDTH
            + crate::app::design_system::popup::COMPLETION_MARGIN;
        point(
            x.min((self.bounds.size.width - popup(size)).max(px(0.))),
            y.min(
                (self.bounds.size.height
                    - popup(crate::app::design_system::popup::COMPLETION_ROOM_HEIGHT))
                .max(px(0.)),
            ),
        )
    }
}
