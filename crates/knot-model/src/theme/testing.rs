//! Naming highlights in tests.

use super::*;

impl Highlight {
    /// The capture name `name`, which must exist exactly.
    pub fn named(name: &str) -> Self {
        CAPTURE_NAMES
            .iter()
            .position(|known| *known == name)
            .map(|index| Self(index as u16))
            .unwrap_or_else(|| panic!("{name} is not a highlight name"))
    }

    pub fn name(self) -> &'static str {
        CAPTURE_NAMES[self.0 as usize]
    }
}
