//! Per-window values that extensions set, a title prefix and an accent color
//! key, and the title a window composes from the prefix and its active tab.
//!
//! A lifecycle sets at most one value of each kind per window. When several lifecycles
//! set one for the same window, the latest set wins, and removing it reveals
//! the previous.

use knot_protocol::ExtensionKey;

use crate::folder_config::WindowView;

/// The title of a window with neither a prefix nor an active tab.
pub const DEFAULT_TITLE: &str = "Knot";

const SEPARATOR: &str = " — ";

struct Prefix {
    owner: ExtensionKey,
    window: String,
    text: String,
}

#[derive(Default)]
pub struct WindowTitles {
    prefixes: Vec<Prefix>,
    accents: Vec<Prefix>,
}

impl WindowTitles {
    /// Set the prefix `lifecycle` shows in `window`, or clear it with `None`.
    /// Returns whether the window's prefix changed.
    pub fn set(&mut self, owner: ExtensionKey, window: &str, text: Option<String>) -> bool {
        let before = self.prefix(window).map(str::to_owned);
        self.prefixes
            .retain(|prefix| !(prefix.owner == owner && prefix.window == window));
        if let Some(text) = text.filter(|text| !text.is_empty()) {
            self.prefixes.push(Prefix {
                owner,
                window: window.to_owned(),
                text,
            });
        }
        before.as_deref() != self.prefix(window)
    }

    /// Set the accent color key `lifecycle` gives `window`, or clear it with
    /// `None`. Returns whether the window's accent changed.
    pub fn set_accent(&mut self, owner: ExtensionKey, window: &str, key: Option<String>) -> bool {
        let before = self.accent(window).map(str::to_owned);
        self.accents
            .retain(|entry| !(entry.owner == owner && entry.window == window));
        if let Some(text) = key.filter(|key| !key.is_empty()) {
            self.accents.push(Prefix {
                owner,
                window: window.to_owned(),
                text,
            });
        }
        before.as_deref() != self.accent(window)
    }

    /// The theme color key that tints the toolbar of `view`'s window, from the
    /// latest lifecycle that shows in it.
    pub fn accent_in(&self, view: &WindowView) -> Option<&str> {
        Self::latest(&self.accents, view)
    }

    /// The prefix of `view`'s window, from the latest lifecycle that shows in it.
    pub fn prefix_in(&self, view: &WindowView) -> Option<&str> {
        Self::latest(&self.prefixes, view)
    }

    fn latest<'a>(entries: &'a [Prefix], view: &WindowView) -> Option<&'a str> {
        entries
            .iter()
            .rev()
            .filter(|entry| entry.window == view.window)
            .find(|entry| view.shows(entry.owner))
            .map(|entry| entry.text.as_str())
    }

    /// The theme color key that tints `window`'s toolbar.
    pub fn accent(&self, window: &str) -> Option<&str> {
        self.accents
            .iter()
            .rev()
            .find(|entry| entry.window == window)
            .map(|entry| entry.text.as_str())
    }

    /// Drop everything `lifecycle` set.
    pub fn remove_lifecycle(&mut self, owner: ExtensionKey) {
        let owned = |entry: &Prefix| entry.owner == owner;
        self.prefixes.retain(|entry| !owned(entry));
        self.accents.retain(|entry| !owned(entry));
    }

    pub fn prefix(&self, window: &str) -> Option<&str> {
        self.prefixes
            .iter()
            .rev()
            .find(|prefix| prefix.window == window)
            .map(|prefix| prefix.text.as_str())
    }

    /// The title of `view`'s window whose active tab is titled `tab`.
    pub fn title(&self, view: &WindowView, tab: Option<&str>) -> String {
        compose(self.prefix_in(view), tab)
    }
}

/// The prefix and the tab title joined, leaving out whichever is missing.
pub fn compose(prefix: Option<&str>, tab: Option<&str>) -> String {
    let tab = tab.filter(|tab| !tab.is_empty());
    match (prefix, tab) {
        (Some(prefix), Some(tab)) => format!("{prefix}{SEPARATOR}{tab}"),
        (Some(text), None) | (None, Some(text)) => text.to_owned(),
        (None, None) => DEFAULT_TITLE.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use knot_protocol::{ExtensionId, ExtensionLifecycleId};

    fn owner(lifecycle: u64) -> ExtensionKey {
        ExtensionKey::new(ExtensionId::new(1), ExtensionLifecycleId::new(lifecycle))
    }

    #[test]
    fn the_title_joins_the_prefix_and_the_tab() {
        assert_eq!(compose(Some("app"), Some("main.rs")), "app — main.rs");
        assert_eq!(compose(Some("app"), None), "app");
        assert_eq!(compose(None, Some("main.rs")), "main.rs");
        assert_eq!(compose(None, None), "Knot");
        assert_eq!(compose(Some("app"), Some("")), "app");
    }

    #[test]
    fn the_latest_prefix_wins_and_removing_it_reveals_the_previous() {
        let mut titles = WindowTitles::default();
        let first = owner(1);
        let second = owner(2);
        assert!(titles.set(first, "w", Some("one".into())));
        assert!(titles.set(second, "w", Some("two".into())));
        assert_eq!(titles.prefix("w"), Some("two"));
        titles.remove_lifecycle(second);
        assert_eq!(titles.prefix("w"), Some("one"));
        let owners = crate::folder_config::OwnerScope::default();
        let view = WindowView {
            window: "other",
            roots: &[],
            owners: &owners,
        };
        assert_eq!(titles.title(&view, Some("tab")), "tab");
    }

    #[test]
    fn accents_follow_the_latest_set_and_lifecycle_teardown() {
        let mut titles = WindowTitles::default();
        let owner = owner(1);
        assert!(titles.set_accent(owner, "w", Some("project.color2".into())));
        assert!(!titles.set_accent(owner, "w", Some("project.color2".into())));
        assert_eq!(titles.accent("w"), Some("project.color2"));
        assert_eq!(titles.accent("other"), None);
        titles.remove_lifecycle(owner);
        assert_eq!(titles.accent("w"), None);
    }

    #[test]
    fn setting_an_equal_prefix_or_clearing_none_changes_nothing() {
        let mut titles = WindowTitles::default();
        let owner = owner(1);
        assert!(titles.set(owner, "w", Some("one".into())));
        assert!(!titles.set(owner, "w", Some("one".into())));
        assert!(titles.set(owner, "w", None));
        assert!(!titles.set(owner, "w", None));
        assert_eq!(titles.prefix("w"), None);
    }
}
