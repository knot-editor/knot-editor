//! The state of an anchored popup that lists the entries of a directory: its
//! rows, selection, and type-to-filter query. The application paints it and
//! feeds it listings.

use std::ops::Range;

use crate::{
    files::ListedEntry,
    filesystem::ResourceKind,
    matching::{MatchStyle, Matcher, Query},
    resource::ResourceUri,
};

/// What the popup has of its directory.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Listing {
    Loading,
    Failed(String),
    Ready(Vec<ListedEntry>),
}

/// A row that passes the query.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VisibleRow {
    /// The index of the entry in the listing.
    pub entry: usize,
    /// The matched byte ranges of its name.
    pub ranges: Vec<Range<usize>>,
}

/// What Escape did.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EscapeOutcome {
    ClearedQuery,
    Close,
}

/// One list of a directory's entries.
#[derive(Debug)]
pub struct ListPopup {
    directory: ResourceUri,
    /// The entry the list opens on, when it lists the folder of a file.
    current: Option<ResourceUri>,
    generation: u64,
    styles: Vec<MatchStyle>,
    listing: Listing,
    query: String,
    visible: Vec<VisibleRow>,
    selected: usize,
}

impl ListPopup {
    /// A list of `directory` waiting for the listing `generation` names.
    /// Its selection starts on `current` once the listing arrives.
    pub fn new(
        directory: ResourceUri,
        current: Option<ResourceUri>,
        generation: u64,
        styles: Vec<MatchStyle>,
    ) -> Self {
        Self {
            directory,
            current,
            generation,
            styles,
            listing: Listing::Loading,
            query: String::new(),
            visible: Vec::new(),
            selected: 0,
        }
    }

    pub fn directory(&self) -> &ResourceUri {
        &self.directory
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn listing(&self) -> &Listing {
        &self.listing
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    /// The rows that pass the query, in display order.
    pub fn visible(&self) -> &[VisibleRow] {
        &self.visible
    }

    /// The index in [`Self::visible`] of the selected row.
    pub fn selected(&self) -> Option<usize> {
        (self.selected < self.visible.len()).then_some(self.selected)
    }

    /// The entry of the visible row `index`.
    pub fn entry(&self, index: usize) -> Option<&ListedEntry> {
        let Listing::Ready(entries) = &self.listing else {
            return None;
        };
        entries.get(self.visible.get(index)?.entry)
    }

    pub fn selected_entry(&self) -> Option<&ListedEntry> {
        self.entry(self.selected()?)
    }

    /// Show the result of the listing `generation`. A result of any other
    /// generation, or one that follows an applied result, changes nothing.
    pub fn apply_listing(
        &mut self,
        generation: u64,
        result: Result<Vec<ListedEntry>, String>,
    ) -> bool {
        if generation != self.generation || self.listing != Listing::Loading {
            return false;
        }
        self.listing = match result {
            Ok(mut entries) => {
                // Folders first, then by name.
                entries.sort_by_cached_key(|listed| {
                    (
                        listed.entry.kind != ResourceKind::Directory,
                        listed.entry.name.to_lowercase(),
                    )
                });
                Listing::Ready(entries)
            }
            Err(message) => Listing::Failed(message),
        };
        self.refilter();
        if let Listing::Ready(entries) = &self.listing
            && let Some(current) = &self.current
        {
            self.selected = self
                .visible
                .iter()
                .position(|row| &entries[row.entry].entry.uri == current)
                .unwrap_or(0);
        }
        true
    }

    /// Add `text` to the query.
    pub fn type_text(&mut self, text: &str) {
        self.query.push_str(text);
        self.refilter();
    }

    /// Remove the last character of the query.
    pub fn backspace(&mut self) {
        if self.query.pop().is_some() {
            self.refilter();
        }
    }

    /// Clear the query, or when it is empty say the list should close.
    pub fn escape(&mut self) -> EscapeOutcome {
        if self.query.is_empty() {
            EscapeOutcome::Close
        } else {
            self.query.clear();
            self.refilter();
            EscapeOutcome::ClearedQuery
        }
    }

    /// Move the selection by `delta` rows, stopping at the ends.
    pub fn move_selection(&mut self, delta: isize) {
        if self.visible.is_empty() {
            return;
        }
        self.selected = self
            .selected
            .saturating_add_signed(delta)
            .min(self.visible.len() - 1);
    }

    /// Select the visible row `index`.
    pub fn select(&mut self, index: usize) {
        if index < self.visible.len() {
            self.selected = index;
        }
    }

    fn refilter(&mut self) {
        let Listing::Ready(entries) = &self.listing else {
            return;
        };
        let query = Query::new(&self.query, &self.styles);
        self.visible = if query.is_empty() {
            (0..entries.len())
                .map(|entry| VisibleRow {
                    entry,
                    ranges: Vec::new(),
                })
                .collect()
        } else {
            let names: Vec<&str> = entries.iter().map(|e| e.entry.name.as_str()).collect();
            Matcher::new()
                .rank(&query, &names)
                .into_iter()
                .map(|(entry, found)| VisibleRow {
                    entry,
                    ranges: found.ranges,
                })
                .collect()
        };
        self.selected = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::filesystem::ResourceEntry;

    fn uri(path: &str) -> ResourceUri {
        ResourceUri::parse(&format!("mem://w/{path}")).unwrap()
    }

    fn listed(name: &str, kind: ResourceKind, ignored: bool) -> ListedEntry {
        ListedEntry {
            entry: ResourceEntry {
                uri: uri(&format!("d/{name}")),
                name: name.to_owned(),
                kind,
                symlink: false,
            },
            ignored,
        }
    }

    fn entries() -> Vec<ListedEntry> {
        vec![
            listed("zeta.rs", ResourceKind::File, false),
            listed("Alpha.rs", ResourceKind::File, false),
            listed("src", ResourceKind::Directory, false),
            listed("beta.rs", ResourceKind::File, true),
            listed("Docs", ResourceKind::Directory, false),
        ]
    }

    fn popup(current: Option<&str>) -> ListPopup {
        let mut popup = ListPopup::new(
            uri("d"),
            current.map(|name| uri(&format!("d/{name}"))),
            7,
            crate::matching::DEFAULT_STYLES.to_vec(),
        );
        assert!(popup.apply_listing(7, Ok(entries())));
        popup
    }

    fn names(popup: &ListPopup) -> Vec<&str> {
        (0..popup.visible().len())
            .map(|index| popup.entry(index).unwrap().entry.name.as_str())
            .collect()
    }

    #[test]
    fn folders_come_first_then_files_each_sorted_by_name() {
        let popup = popup(None);
        assert_eq!(
            names(&popup),
            ["Docs", "src", "Alpha.rs", "beta.rs", "zeta.rs"]
        );
        assert_eq!(popup.selected(), Some(0));
    }

    #[test]
    fn the_current_entry_starts_selected() {
        let found = popup(Some("beta.rs"));
        assert_eq!(found.selected_entry().unwrap().entry.name, "beta.rs");
        assert!(found.selected_entry().unwrap().ignored);
        let missing = popup(Some("gone.rs"));
        assert_eq!(missing.selected(), Some(0));
    }

    #[test]
    fn typing_narrows_rows_and_backspace_widens_them() {
        let mut popup = popup(None);
        popup.type_text("be");
        assert_eq!(names(&popup), ["beta.rs"]);
        assert_eq!(popup.visible()[0].ranges.len(), 1);
        assert_eq!(popup.visible()[0].ranges[0], 0..2);
        assert_eq!(popup.selected(), Some(0));
        popup.type_text("q");
        assert!(popup.visible().is_empty());
        assert_eq!(popup.selected(), None);
        assert!(popup.selected_entry().is_none());
        for _ in 0..3 {
            popup.backspace();
        }
        assert_eq!(popup.query(), "");
        assert_eq!(popup.visible().len(), 5);
    }

    #[test]
    fn escape_clears_the_query_and_then_closes() {
        let mut popup = popup(None);
        popup.type_text("zeta");
        assert_eq!(popup.escape(), EscapeOutcome::ClearedQuery);
        assert_eq!(popup.visible().len(), 5);
        assert_eq!(popup.escape(), EscapeOutcome::Close);
    }

    #[test]
    fn selection_moves_within_the_visible_rows() {
        let mut popup = popup(None);
        popup.move_selection(-1);
        assert_eq!(popup.selected(), Some(0));
        popup.move_selection(2);
        assert_eq!(popup.selected(), Some(2));
        popup.move_selection(100);
        assert_eq!(popup.selected(), Some(4));
        popup.select(1);
        assert_eq!(popup.selected_entry().unwrap().entry.name, "src");
        popup.select(9);
        assert_eq!(popup.selected(), Some(1));
    }

    #[test]
    fn only_the_awaited_listing_applies() {
        let mut popup = ListPopup::new(uri("d"), None, 3, Vec::new());
        assert_eq!(popup.listing(), &Listing::Loading);
        assert!(!popup.apply_listing(2, Ok(entries())));
        assert_eq!(popup.listing(), &Listing::Loading);
        assert!(popup.apply_listing(3, Err("no access".into())));
        assert_eq!(popup.listing(), &Listing::Failed("no access".into()));
        // A second result does not replace the first.
        assert!(!popup.apply_listing(3, Ok(entries())));
        assert!(popup.visible().is_empty());
        popup.type_text("x");
        assert!(popup.visible().is_empty());
    }
}
