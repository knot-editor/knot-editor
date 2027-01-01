//! Controls through which tests drive and observe a composite view.

use super::*;

impl CompositeView {
    /// The links of every connector, in layout order, as the lines of each
    /// side and the color key.
    pub(crate) fn connector_links(&self, cx: &App) -> Vec<(Range<u32>, Range<u32>, String)> {
        self.layout.connector_links(cx)
    }

    /// The text of every label of the layout's controls, in layout order.
    pub(crate) fn control_labels(&self, cx: &App) -> Vec<String> {
        self.layout.control_labels(cx)
    }
}

#[cfg(test)]
impl CompositeView {
    pub(crate) fn unavailable_for_test(&self) -> &BTreeSet<String> {
        &self.unavailable
    }

    /// The editors each connector joins, in layout order.
    pub(crate) fn connected_editors(&self, cx: &App) -> Vec<Option<[EntityId; 2]>> {
        self.layout.connected_editors(cx)
    }

    /// The links of the first connector as it last laid them out.
    pub(crate) fn connector_shapes(&self, cx: &App) -> Vec<crate::app::view_layout::LinkShape> {
        self.layout.connector_shapes(cx)
    }

    /// Show the `index`th tab of the tabs group `group` and return the handle
    /// of the view to give focus.
    pub(crate) fn select_tab(
        &self,
        group: usize,
        index: usize,
        cx: &mut Context<Self>,
    ) -> Option<FocusHandle> {
        self.layout.select_tab(group, index, cx)
    }
}
