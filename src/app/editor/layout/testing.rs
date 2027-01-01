//! Controls through which tests observe an editor view's layout.

use super::*;

impl EditorView {
    pub(crate) fn metrics(&self) -> EditorMetrics {
        self.metrics
    }

    /// Text runs for `line`, whose content is `text`.
    pub(in crate::app::editor) fn line_runs(
        &self,
        editor: &Editor,
        line: usize,
        text: &str,
        cx: &App,
    ) -> Vec<TextRun> {
        self.row_runs(editor, line, 0..text.len(), text, cx)
    }

    /// Shape `line`, whose content is `text`, with its highlight runs.
    pub(in crate::app::editor) fn shape_line(
        &self,
        line: usize,
        text: &str,
        window: &Window,
        cx: &App,
    ) -> ShapedLine {
        let editor = self.editor.read(cx);
        let runs = self.line_runs(editor, line, text, cx);
        shape_editor_line(
            window,
            text.to_owned().into(),
            px(self.metrics.font_size),
            &runs,
            editor.tab_size(self.model.read(cx), cx),
        )
    }
}
