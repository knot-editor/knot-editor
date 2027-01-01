//! Controls through which tests drive and observe tab dragging.

use super::*;

impl TabDragState {
    pub(in crate::app::product) fn painted_panes(&self) -> Vec<PaneId> {
        self.panes.iter().map(|pane| pane.pane).collect()
    }
}
