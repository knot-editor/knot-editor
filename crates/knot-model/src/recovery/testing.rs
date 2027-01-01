//! A recovery store for tests.

use super::*;

impl RecoveryStore {
    /// A store that lives only as long as this value, for tests that need
    /// no file.
    pub fn in_memory() -> Self {
        Self::open(crate::state_database::IN_MEMORY.into())
    }
}
