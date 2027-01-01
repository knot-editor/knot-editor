//! Controls through which tests drive and observe key holds.

use super::*;

impl KnotWindow {
    pub(crate) fn holds_keys(&self) -> bool {
        self.key_hold.is_some()
    }
}
