//! What tests observe of a text buffer.

use super::*;

impl TextBuffer {
    pub fn retained_edits(&self) -> usize {
        self.edits.len()
    }
}
