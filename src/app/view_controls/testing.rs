//! Controls through which tests drive and observe the view controls.

use super::*;

impl ControlsView {
    pub(crate) fn labels(&self) -> Vec<String> {
        self.items
            .iter()
            .filter_map(|item| match item {
                ControlItem::Label { text, .. } => Some(text.joined()),
                _ => None,
            })
            .collect()
    }

    /// Each button's label and whether it is disabled.
    pub(crate) fn buttons(&self) -> Vec<(String, bool)> {
        self.items
            .iter()
            .filter_map(|item| match item {
                ControlItem::Button {
                    label, disabled, ..
                } => Some((label.clone(), *disabled)),
                _ => None,
            })
            .collect()
    }
}

#[cfg(test)]
impl ControlsView {
    pub(crate) fn running(&self) -> Option<usize> {
        self.running
    }
}
