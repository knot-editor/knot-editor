//! Layout steps that tests take on a workbench.

use super::*;

impl Workbench {
    /// Split the focused pane and show its active document in a fresh tab.
    pub fn split_focused(
        &mut self,
        direction: SplitDirection,
        placement: SplitPlacement,
    ) -> Option<PaneId> {
        let focused_id = self.focused_pane?;
        self.split_pane(focused_id, direction, placement)
    }
}
