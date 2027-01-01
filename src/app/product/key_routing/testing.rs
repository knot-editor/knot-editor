//! Controls through which tests drive and observe key routing.

use super::*;

impl KnotWindow {
    pub(in crate::app::product) fn waiting_web_keys(&self) -> usize {
        self.keys.web_keys.len()
    }

    pub(in crate::app::product) fn has_pending_keys(&self) -> bool {
        self.keys.router.is_pending()
    }
}
