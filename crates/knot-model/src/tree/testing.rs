//! What tests observe of a tree.

use super::*;

impl TreeState {
    /// The generation of the latest request for the children of `parent_id`.
    pub fn generation(&self, parent_id: Option<&str>) -> u64 {
        self.children[&parent_id.map(str::to_owned)].generation
    }

    pub fn is_loading(&self) -> bool {
        self.children.values().any(|state| state.loading)
    }

    /// How many parents were asked for children, and how many of them failed
    /// to load.
    pub fn parent_counts(&self) -> (usize, usize) {
        let failed = self
            .children
            .values()
            .filter(|state| state.error.is_some())
            .count();
        (self.children.len(), failed)
    }
}
