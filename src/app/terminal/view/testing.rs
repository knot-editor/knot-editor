//! Controls through which tests drive and observe the view.

use super::*;

impl TerminalView {
    pub(crate) fn session(&self) -> &Entity<TerminalSession> {
        &self.session
    }

    pub(crate) fn interaction_bounds(&self) -> Bounds<Pixels> {
        self.interaction_bounds
    }
}
