//! Controls through which tests observe a tree's inline edit.

use super::*;

impl TreeView {
    pub(crate) fn is_editing(&self) -> bool {
        self.edit.is_some()
    }

    pub(crate) fn edit_text_for_test(&self, cx: &App) -> Option<String> {
        self.edit_text(cx)
    }

    pub(crate) fn edit_message_for_test(&self) -> Option<String> {
        self.state.edit_message().map(str::to_owned)
    }
}
