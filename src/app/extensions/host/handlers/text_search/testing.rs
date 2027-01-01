//! Controls through which tests drive and observe the text search.

use super::*;

impl TextSearches {
    pub(crate) fn len(&self) -> usize {
        self.live.len()
    }
}
