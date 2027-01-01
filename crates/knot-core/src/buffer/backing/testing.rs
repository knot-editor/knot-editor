//! Invariant checks of the backing texts.

use super::*;

impl Backings {
    /// Assert every line index equals a rescan of its text.
    pub fn validate(&self) {
        let mut texts = vec![&*self.original];
        texts.extend(self.sealed.iter().map(|chunk| &**chunk));
        texts.push(&self.tail);
        assert_eq!(texts.len(), self.lines.len());
        for (text, index) in texts.into_iter().zip(&self.lines) {
            let mut rebuilt = Vec::new();
            scan_line_starts(text, LineStart { byte: 0, utf16: 0 }, &mut rebuilt);
            assert_eq!(*index, rebuilt);
        }
        assert_eq!(self.tail_utf16, utf16_len(&self.tail));
    }
}
