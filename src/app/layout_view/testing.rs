//! Controls through which tests drive and observe a layout view.

use super::*;

impl LayoutView {
    pub(crate) fn toolbar(&self) -> &[ToolbarButton] {
        &self.toolbar
    }

    /// The text of every label of the controls, in layout order.
    pub(crate) fn control_labels(&self, cx: &App) -> Vec<String> {
        self.layout
            .as_ref()
            .map(|layout| layout.control_labels(cx))
            .unwrap_or_default()
    }

    /// The titles of the layout's first tabs and the index of the one shown.
    pub(crate) fn tabs(&self, cx: &App) -> Option<(Vec<String>, usize)> {
        self.layout.as_ref()?.tabs(cx)
    }

    /// Every button's label and whether it is disabled, in layout order.
    pub(crate) fn control_buttons(&self, cx: &App) -> Vec<(String, bool)> {
        self.layout
            .as_ref()
            .map(|layout| layout.control_buttons(cx))
            .unwrap_or_default()
    }

    /// The views of the layout in layout order.
    pub(crate) fn leaves(&self) -> Vec<crate::app::view_layout::Leaf> {
        self.layout
            .as_ref()
            .map(|layout| layout.leaves().to_vec())
            .unwrap_or_default()
    }

    /// Treat the view with the focus handle `focus` as the layout's focused
    /// one, as it gaining focus in a rendered window does.
    pub(crate) fn set_focused_leaf_holding(&self, focus: &FocusHandle, cx: &App) {
        let Some(layout) = &self.layout else {
            return;
        };
        let leaves = layout.leaves();
        if let Some(index) = leaves
            .iter()
            .position(|leaf| leaf.focus_handle(cx) == *focus)
        {
            layout.set_focused_leaf(index);
        }
    }

    /// The contributed views the layout holds.
    pub(crate) fn hosted_views(&self) -> Vec<crate::app::workbench::ExtensionView> {
        self.layout
            .as_ref()
            .map(Layout::hosted_views)
            .unwrap_or_default()
    }
}

#[cfg(test)]
impl LayoutView {
    /// The running toolbar button and the running control of each controls
    /// member.
    pub(crate) fn running_for_test(&self, cx: &App) -> (Option<usize>, Vec<Option<usize>>) {
        let controls = self
            .layout
            .as_ref()
            .map_or_else(Vec::new, |layout| layout.controls_running(cx));
        (self.running, controls)
    }
}
