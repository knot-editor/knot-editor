//! Controls through which tests drive and observe a floating window.

use super::*;

impl FloatingWindow {
    /// The layout the window shows.
    pub(crate) fn view(&self) -> &Entity<LayoutView> {
        &self.view
    }
}
