//! Controls through which tests drive and observe tool windows.

use super::*;

impl KnotWindow {
    /// The layout view the empty center shows, when a package registered one.
    pub(crate) fn empty_center_layout(
        &self,
    ) -> Option<&Entity<crate::app::layout_view::LayoutView>> {
        self.empty_center.as_ref().map(|(_, view)| view.layout())
    }
}
