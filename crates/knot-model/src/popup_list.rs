//! The state of an anchored popup that lists the entries of a directory, the
//! symbols of a document, or a dropdown's choices: its rows, selection, and
//! type-to-filter query. The application paints it and feeds it listings.

use std::ops::Range;

use crate::{
    files::ListedEntry,
    filesystem::ResourceKind,
    matching::{MatchStyle, Matcher, Query},
    resource::ResourceUri,
    syntax::symbols::DocumentSymbol,
};

/// One row of a list: a directory's entry, a symbol with its children, or a
/// dropdown's choice.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PopupEntry {
    Resource(ListedEntry),
    Symbol(DocumentSymbol),
    Choice(Choice),
}

/// One choice of a dropdown.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Choice {
    /// What the dropdown reports when the choice is made.
    pub id: String,
    pub label: String,
    /// Muted text beside the label.
    pub description: Option<String>,
    /// A muted second line.
    pub detail: Option<String>,
    /// The list opens with this choice selected.
    pub selected: bool,
}

impl PopupEntry {
    pub fn name(&self) -> &str {
        match self {
            Self::Resource(listed) => &listed.entry.name,
            Self::Symbol(symbol) => &symbol.name,
            Self::Choice(choice) => &choice.label,
        }
    }

    /// Whether the row opens a nested list: a directory, or a symbol with
    /// children.
    pub fn nests(&self) -> bool {
        match self {
            Self::Resource(listed) => listed.entry.kind == ResourceKind::Directory,
            Self::Symbol(symbol) => !symbol.children.is_empty(),
            Self::Choice(_) => false,
        }
    }
}

/// What the popup has of its directory.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Listing {
    Loading,
    Failed(String),
    Ready(Vec<PopupEntry>),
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
    /// The innermost of several lists closed.
    ClosedLevel,
    /// The only list is done: the whole popup should close.
    Close,
}

/// One list of a directory's entries.
#[derive(Debug)]
pub struct ListPopup {
    /// The listed directory; `None` for a list of symbols.
    directory: Option<ResourceUri>,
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
            directory: Some(directory),
            current,
            generation,
            styles,
            listing: Listing::Loading,
            query: String::new(),
            visible: Vec::new(),
            selected: 0,
        }
    }

    /// A list of `symbols`, ready at once, selecting the one at `current`.
    pub fn symbols(
        symbols: &[DocumentSymbol],
        current: Option<usize>,
        styles: Vec<MatchStyle>,
    ) -> Self {
        let mut popup = Self {
            directory: None,
            current: None,
            generation: 0,
            styles,
            listing: Listing::Ready(symbols.iter().cloned().map(PopupEntry::Symbol).collect()),
            query: String::new(),
            visible: Vec::new(),
            selected: 0,
        };
        popup.refilter();
        popup.select(current.unwrap_or(0));
        popup
    }

    /// A list of a dropdown's `choices`, ready at once, selecting the one
    /// marked selected.
    pub fn choices(choices: Vec<Choice>, styles: Vec<MatchStyle>) -> Self {
        let current = choices.iter().position(|choice| choice.selected);
        let mut popup = Self {
            directory: None,
            current: None,
            generation: 0,
            styles,
            listing: Listing::Ready(choices.into_iter().map(PopupEntry::Choice).collect()),
            query: String::new(),
            visible: Vec::new(),
            selected: 0,
        };
        popup.refilter();
        popup.select(current.unwrap_or(0));
        popup
    }

    pub fn directory(&self) -> Option<&ResourceUri> {
        self.directory.as_ref()
    }

    /// The nested list of the visible row `index`, if it nests. A directory's
    /// awaits the listing `generation`.
    fn child(&self, index: usize, generation: u64) -> Option<Self> {
        let entry = self.entry(index)?;
        if !entry.nests() {
            return None;
        }
        Some(match entry {
            PopupEntry::Resource(listed) => Self::new(
                listed.entry.uri.clone(),
                None,
                generation,
                self.styles.clone(),
            ),
            PopupEntry::Symbol(symbol) => {
                Self::symbols(&symbol.children, None, self.styles.clone())
            }
            PopupEntry::Choice(_) => return None,
        })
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
    pub fn entry(&self, index: usize) -> Option<&PopupEntry> {
        let Listing::Ready(entries) = &self.listing else {
            return None;
        };
        entries.get(self.visible.get(index)?.entry)
    }

    pub fn selected_entry(&self) -> Option<&PopupEntry> {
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
                Listing::Ready(entries.into_iter().map(PopupEntry::Resource).collect())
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
                .position(|row| {
                    matches!(&entries[row.entry], PopupEntry::Resource(listed)
                        if &listed.entry.uri == current)
                })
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

    /// Clear the query. Returns whether there was one.
    fn clear_query(&mut self) -> bool {
        if self.query.is_empty() {
            return false;
        }
        self.query.clear();
        self.refilter();
        true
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
            let names: Vec<&str> = entries.iter().map(|e| e.name()).collect();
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

/// The lists of a popup, outermost first. Each folder opened from a list adds
/// a list after it; keys and the query act on the innermost.
#[derive(Debug)]
pub struct PopupStack {
    levels: Vec<ListPopup>,
}

impl PopupStack {
    pub fn new(root: ListPopup) -> Self {
        Self { levels: vec![root] }
    }

    pub fn levels(&self) -> &[ListPopup] {
        &self.levels
    }

    pub fn innermost(&self) -> &ListPopup {
        self.levels.last().expect("a stack has a level")
    }

    pub fn innermost_mut(&mut self) -> &mut ListPopup {
        self.levels.last_mut().expect("a stack has a level")
    }

    /// Open the folder of the visible row `row` of list `level` as a list
    /// awaiting the listing `generation`, closing the lists beyond `level`.
    /// The row becomes selected. Returns false for a row that does not nest.
    pub fn open_folder(&mut self, level: usize, row: usize, generation: u64) -> bool {
        if level >= self.levels.len() {
            return false;
        }
        self.levels.truncate(level + 1);
        let parent = &mut self.levels[level];
        parent.select(row);
        let Some(child) = parent
            .selected()
            .and_then(|row| parent.child(row, generation))
        else {
            return false;
        };
        self.levels.push(child);
        true
    }

    /// Close the innermost list unless it is the only one.
    pub fn close_innermost(&mut self) -> bool {
        let nested = self.levels.len() > 1;
        if nested {
            self.levels.pop();
        }
        nested
    }

    /// Clear the innermost query, else close the innermost list.
    pub fn escape(&mut self) -> EscapeOutcome {
        if self.innermost_mut().clear_query() {
            EscapeOutcome::ClearedQuery
        } else if self.close_innermost() {
            EscapeOutcome::ClosedLevel
        } else {
            EscapeOutcome::Close
        }
    }

    /// Show a finished listing in the list awaiting its generation. A list
    /// that has since closed ignores it.
    pub fn apply_listing(
        &mut self,
        generation: u64,
        result: Result<Vec<ListedEntry>, String>,
    ) -> bool {
        self.levels
            .iter_mut()
            .find(|level| level.generation == generation)
            .is_some_and(|level| level.apply_listing(generation, result))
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
            .map(|index| popup.entry(index).unwrap().name())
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
        assert_eq!(found.selected_entry().unwrap().name(), "beta.rs");
        assert!(
            matches!(found.selected_entry(), Some(PopupEntry::Resource(listed)) if listed.ignored)
        );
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
        let mut stack = PopupStack::new(popup(None));
        stack.innermost_mut().type_text("zeta");
        assert_eq!(stack.escape(), EscapeOutcome::ClearedQuery);
        assert_eq!(stack.innermost().visible().len(), 5);
        assert_eq!(stack.escape(), EscapeOutcome::Close);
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
        assert_eq!(popup.selected_entry().unwrap().name(), "src");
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

    fn nested() -> PopupStack {
        let mut stack = PopupStack::new(popup(None));
        assert!(stack.open_folder(0, 1, 8));
        stack
    }

    #[test]
    fn a_folder_row_opens_a_level_and_a_file_row_does_not() {
        let mut stack = PopupStack::new(popup(None));
        assert!(!stack.open_folder(0, 2, 8));
        assert_eq!(stack.levels().len(), 1);
        assert_eq!(stack.levels()[0].selected(), Some(2));
        assert!(!stack.open_folder(5, 0, 8));

        assert!(stack.open_folder(0, 1, 8));
        assert_eq!(stack.levels().len(), 2);
        assert_eq!(stack.innermost().directory(), Some(&uri("d/src")));
        assert_eq!(stack.innermost().listing(), &Listing::Loading);
        assert_eq!(stack.levels()[0].selected(), Some(1));
    }

    #[test]
    fn opening_from_an_outer_level_closes_the_levels_after_it() {
        let mut stack = nested();
        assert!(stack.apply_listing(8, Ok(entries())));
        assert!(stack.open_folder(1, 0, 9));
        assert_eq!(stack.levels().len(), 3);
        assert!(stack.open_folder(0, 0, 10));
        assert_eq!(stack.levels().len(), 2);
        assert_eq!(stack.innermost().directory(), Some(&uri("d/Docs")));
    }

    #[test]
    fn the_query_belongs_to_the_innermost_level() {
        let mut stack = nested();
        assert!(stack.apply_listing(8, Ok(entries())));
        stack.innermost_mut().type_text("zeta");
        assert_eq!(stack.innermost().visible().len(), 1);
        assert_eq!(stack.levels()[0].query(), "");
        assert_eq!(stack.levels()[0].visible().len(), 5);
        // Escape clears it, then closes the level, then the popup.
        assert_eq!(stack.escape(), EscapeOutcome::ClearedQuery);
        assert_eq!(stack.escape(), EscapeOutcome::ClosedLevel);
        assert_eq!(stack.levels().len(), 1);
        assert_eq!(stack.escape(), EscapeOutcome::Close);
    }

    #[test]
    fn close_innermost_keeps_the_outermost_level() {
        let mut stack = nested();
        assert!(stack.close_innermost());
        assert!(!stack.close_innermost());
        assert_eq!(stack.levels().len(), 1);
    }

    #[test]
    fn a_listing_reaches_only_its_own_level() {
        let mut stack = nested();
        assert!(!stack.apply_listing(7, Ok(Vec::new())));
        assert_eq!(stack.levels()[0].visible().len(), 5);
        assert_eq!(stack.innermost().listing(), &Listing::Loading);
        assert!(stack.apply_listing(8, Err("no access".into())));
        assert_eq!(
            stack.innermost().listing(),
            &Listing::Failed("no access".into())
        );

        // A listing for a closed level changes nothing.
        let mut stack = nested();
        stack.close_innermost();
        assert!(!stack.apply_listing(8, Ok(entries())));
    }

    fn symbol(name: &str, children: Vec<DocumentSymbol>) -> DocumentSymbol {
        DocumentSymbol {
            name: name.to_owned(),
            kind: crate::syntax::symbols::SymbolKind::Function,
            range: 0..1,
            name_range: 0..1,
            children,
        }
    }

    #[test]
    fn a_symbol_list_keeps_document_order_and_selects_the_current_symbol() {
        let symbols = [symbol("zeta", vec![]), symbol("alpha", vec![])];
        let popup = ListPopup::symbols(&symbols, Some(1), crate::matching::DEFAULT_STYLES.to_vec());
        assert_eq!(names(&popup), ["zeta", "alpha"]);
        assert_eq!(popup.selected(), Some(1));
        assert!(popup.directory().is_none());
    }

    #[test]
    fn a_symbol_with_children_opens_them_as_a_nested_list() {
        let symbols = [
            symbol("outer", vec![symbol("inner", vec![])]),
            symbol("leaf", vec![]),
        ];
        let mut stack = PopupStack::new(ListPopup::symbols(&symbols, None, Vec::new()));
        assert!(!stack.open_folder(0, 1, 5));
        assert!(stack.open_folder(0, 0, 5));
        assert_eq!(names(stack.innermost()), ["inner"]);
        assert!(matches!(stack.innermost().listing(), Listing::Ready(_)));
    }

    fn choice(id: &str, selected: bool) -> Choice {
        Choice {
            id: id.to_owned(),
            label: id.to_owned(),
            selected,
            ..Choice::default()
        }
    }

    #[test]
    fn a_choice_list_keeps_its_order_selects_the_selected_choice_and_filters() {
        let choices = vec![
            choice("knot", false),
            choice("vendor", true),
            choice("docs", false),
        ];
        let mut stack = PopupStack::new(ListPopup::choices(
            choices,
            crate::matching::DEFAULT_STYLES.to_vec(),
        ));
        let list = stack.innermost_mut();
        assert_eq!(names(list), ["knot", "vendor", "docs"]);
        assert_eq!(list.selected(), Some(1));
        list.type_text("doc");
        assert_eq!(names(list), ["docs"]);
        assert!(!stack.open_folder(0, 0, 1));
    }
}
