//! Controls through which tests drive and observe an editor.

use super::*;

impl Editor {
    /// Replace the state with a fresh one over the same buffer, as a new
    /// editor would start: no selection, scroll, folds, completion, bars,
    /// or decorations survive. Lifecycle key contexts and caret shapes are
    /// kept, so extension presentation stays with the extension state until
    /// the extension resets it. For reusing an editor in tests.
    pub(crate) fn reset_state(&mut self, cx: &mut Context<Self>) {
        let model = self.model.clone();
        model.update(cx, |buffer, _| {
            self.state.release(buffer);
        });
        let kind: Arc<str> = Arc::from(self.state.view_kind());
        let settings = editor_settings(&kind, model.read(cx), cx);
        let mut state = model.update(cx, |buffer, _| EditorState::new(kind, settings, buffer));
        state.keep_presentation_from(&mut self.state);
        self.state = state;
        self.completion_tasks.clear();
        self.bar_inputs.clear();
        self.popover_views.clear();
        self.zone_views.clear();
        self.content_focus = None;
        cx.notify();
    }

    /// Move the selection to byte offsets on character boundaries within the
    /// text. Like other caret moves, this ends the current typing undo group.
    pub(crate) fn set_selection(
        &mut self,
        anchor: usize,
        caret: usize,
        reveal: Reveal,
        cx: &mut Context<Self>,
    ) {
        self.update_caret(cx, |editor, buffer| {
            editor.set_selection(anchor, caret, reveal, buffer)
        });
    }

    /// Collapse the lines `lines`; see [`EditorState::fold`].
    pub(crate) fn fold(&mut self, lines: Range<usize>, cx: &mut Context<Self>) -> bool {
        self.update_state(cx, |editor, buffer| editor.fold(lines, buffer))
    }

    /// Lay out as a view `rows` rows tall and `columns` cells wide would,
    /// wrapping when `editor.softWrap` is on, for a test without a window.
    pub(crate) fn lay_out_for_test(&mut self, rows: f32, columns: usize, cx: &App) {
        let settings = editor_settings(self.settings_kind(), self.model.read(cx), cx);
        self.state.set_settings(settings);
        self.state
            .lay_out_for_test(rows, columns, self.model.read(cx));
    }

    /// The brackets highlighted at the caret.
    pub(crate) fn matched_brackets_for_test(&self, cx: &App) -> Option<[Range<usize>; 2]> {
        self.state.matched_brackets(self.model.read(cx))
    }
}

#[cfg(test)]
impl Editor {
    /// Select from `anchor` to `caret` directly, for a test; see
    /// [`EditorState::place_for_test`].
    pub(super) fn place_for_test(
        &mut self,
        anchor: (usize, usize),
        caret: (usize, usize),
        cx: &mut Context<Self>,
    ) {
        self.update_state(cx, |editor, buffer| {
            editor.place_for_test(anchor, caret, buffer)
        });
    }

    pub(crate) fn selected_byte_range(&self, cx: &App) -> Option<Range<usize>> {
        self.state.selected_byte_range(self.model.read(cx))
    }
}
