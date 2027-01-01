//! Controls through which tests observe an editor's zones.

use super::*;

impl Editor {
    /// The content of the open zones, in the state's order.
    pub(crate) fn zone_contents(&self) -> Vec<Entity<PopoverContent>> {
        self.zone_views
            .iter()
            .map(|zone| zone.content.clone())
            .collect()
    }
}
