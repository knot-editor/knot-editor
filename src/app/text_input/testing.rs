//! Controls through which tests drive and observe the text input.

use super::*;

impl TextInput {
    /// The text's bounds as last painted.
    pub(crate) fn painted_bounds(&self) -> Option<Bounds<Pixels>> {
        self.bounds
    }

    pub(crate) fn placeholder(&self) -> &str {
        &self.placeholder
    }
}
