//! Window title prefixes that extensions set and the title a window composes
//! from one and its active tab.
//!
//! A lifecycle sets at most one prefix per window. When several lifecycles
//! set one for the same window, the latest set wins, and removing it reveals
//! the previous.

use knot_protocol::{ExtensionId, ExtensionLifecycleId};

/// The title of a window with neither a prefix nor an active tab.
pub const DEFAULT_TITLE: &str = "Knot";

const SEPARATOR: &str = " — ";

struct Prefix {
    extension: ExtensionId,
    lifecycle: ExtensionLifecycleId,
    window: String,
    text: String,
}

#[derive(Default)]
pub struct WindowTitles {
    prefixes: Vec<Prefix>,
}

impl WindowTitles {
    /// Set the prefix `lifecycle` shows in `window`, or clear it with `None`.
    /// Returns whether the window's prefix changed.
    pub fn set(
        &mut self,
        extension: ExtensionId,
        lifecycle: ExtensionLifecycleId,
        window: &str,
        text: Option<String>,
    ) -> bool {
        let before = self.prefix(window).map(str::to_owned);
        self.prefixes.retain(|prefix| {
            !(prefix.extension == extension
                && prefix.lifecycle == lifecycle
                && prefix.window == window)
        });
        if let Some(text) = text.filter(|text| !text.is_empty()) {
            self.prefixes.push(Prefix {
                extension,
                lifecycle,
                window: window.to_owned(),
                text,
            });
        }
        before.as_deref() != self.prefix(window)
    }

    /// Drop every prefix `lifecycle` set.
    pub fn remove_lifecycle(&mut self, extension: ExtensionId, lifecycle: ExtensionLifecycleId) {
        self.prefixes
            .retain(|prefix| !(prefix.extension == extension && prefix.lifecycle == lifecycle));
    }

    pub fn prefix(&self, window: &str) -> Option<&str> {
        self.prefixes
            .iter()
            .rev()
            .find(|prefix| prefix.window == window)
            .map(|prefix| prefix.text.as_str())
    }

    /// The title of `window` whose active tab is titled `tab`.
    pub fn title(&self, window: &str, tab: Option<&str>) -> String {
        compose(self.prefix(window), tab)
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

    fn ids(lifecycle: u64) -> (ExtensionId, ExtensionLifecycleId) {
        (ExtensionId::new(1), ExtensionLifecycleId::new(lifecycle))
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
        let (extension, first) = ids(1);
        let (_, second) = ids(2);
        assert!(titles.set(extension, first, "w", Some("one".into())));
        assert!(titles.set(extension, second, "w", Some("two".into())));
        assert_eq!(titles.prefix("w"), Some("two"));
        titles.remove_lifecycle(extension, second);
        assert_eq!(titles.prefix("w"), Some("one"));
        assert_eq!(titles.title("other", Some("tab")), "tab");
    }

    #[test]
    fn setting_an_equal_prefix_or_clearing_none_changes_nothing() {
        let mut titles = WindowTitles::default();
        let (extension, lifecycle) = ids(1);
        assert!(titles.set(extension, lifecycle, "w", Some("one".into())));
        assert!(!titles.set(extension, lifecycle, "w", Some("one".into())));
        assert!(titles.set(extension, lifecycle, "w", None));
        assert!(!titles.set(extension, lifecycle, "w", None));
        assert_eq!(titles.prefix("w"), None);
    }
}
