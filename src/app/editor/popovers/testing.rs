//! Controls through which tests drive and observe popovers.

use super::*;

impl PopoverContent {
    /// The tooltips of the toolbar's buttons.
    pub(crate) fn toolbar_labels(&self) -> Vec<String> {
        self.toolbar
            .iter()
            .map(|button| button.label.clone())
            .collect()
    }

    /// The index of the toolbar button whose command is still running, if any.
    pub(crate) fn toolbar_running(&self) -> Option<usize> {
        self.running
    }
}

impl Editor {
    /// The content of the open popovers, bottom to top.
    pub(crate) fn popover_contents(&self) -> Vec<Entity<PopoverContent>> {
        self.popover_views
            .iter()
            .map(|popover| popover.content.clone())
            .collect()
    }
}

#[cfg(test)]
impl PopoverContent {
    /// Treat the `index`th view as the one with focus, as its gaining focus
    /// does.
    pub(crate) fn focus_leaf(&mut self, index: usize, cx: &mut Context<Self>) {
        self.layout.as_ref().unwrap().set_focused_leaf(index);
        self.inside = true;
        crate::app::extensions::host::application_changed(cx);
    }

    /// Treat no view as having focus, as losing focus does.
    pub(crate) fn unfocus(&mut self, cx: &mut Context<Self>) {
        self.inside = false;
        crate::app::extensions::host::application_changed(cx);
    }
}
