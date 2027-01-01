//! What tests observe of an anchored range store.

use super::*;

impl AnchoredRangeStore {
    /// Number of anchored ranges currently held.
    pub fn len(&self) -> usize {
        self.anchored_ranges.len()
    }

    pub fn is_empty(&self) -> bool {
        self.anchored_ranges.is_empty()
    }

    /// Iterate over all live anchored ranges.
    pub fn iter_live(&self) -> impl Iterator<Item = (&AnchoredRangeId, &AnchoredRange)> {
        self.anchored_ranges.iter()
    }
}
