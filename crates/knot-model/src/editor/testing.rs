//! Controls through which tests place, lay out, and observe an editor without
//! a view.

use super::*;

impl EditorState {
    /// Select from `anchor` to `caret` without what a selection command also
    /// does, such as revealing the caret, for a test.
    pub fn place_for_test(
        &mut self,
        anchor: (usize, usize),
        caret: (usize, usize),
        buffer: &mut BufferModel,
    ) {
        (self.anchor_line, self.anchor_col) = anchor;
        (self.cursor_line, self.cursor_col) = caret;
        self.has_selection = anchor != caret;
        self.preferred_column = None;
        self.sync_view_position(buffer);
    }

    /// Scroll to `rows` within the text, for a test.
    pub fn scroll_to_for_test(&mut self, rows: f32) {
        self.scroll_top = rows;
        self.clamp_scroll();
    }

    /// Lay out a viewport `rows` rows tall without a view, for a test.
    pub fn set_viewport_rows_for_test(&mut self, rows: f32) {
        self.viewport_rows = rows;
    }

    /// The open completion's item, pending, and failure counts and its
    /// generation.
    pub fn completion_state(&self) -> Option<(usize, usize, usize, u64)> {
        let controller = self.completion.as_ref()?;
        let snapshot = controller.snapshot();
        Some((
            snapshot.items.len(),
            snapshot.pending_provider_count,
            snapshot.failures.len(),
            controller.generation(),
        ))
    }

    /// Take the key contexts and caret shapes lifecycles set on `previous`,
    /// which hold no buffer positions, for a state that replaces it over the
    /// same buffer.
    pub fn keep_presentation_from(&mut self, previous: &mut EditorState) {
        self.key_contexts = std::mem::take(&mut previous.key_contexts);
        self.caret_shapes = std::mem::take(&mut previous.caret_shapes);
    }

    /// Lay out as a view `rows` rows tall and `columns` cells wide would,
    /// wrapping when `editor.softWrap` is on, for a test without a window.
    pub fn lay_out_for_test(&mut self, rows: f32, columns: usize, buffer: &BufferModel) {
        let wrap = self.settings.soft_wrap.then_some(WrapWidth {
            columns,
            tab_size: self.settings.tab_size,
        });
        self.set_wrap(wrap, buffer);
        self.lay_out(rows, true);
    }
}
