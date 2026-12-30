//! The state of a picker. [`PickerSession`] owns the query, nested lists, row
//! actions, and what keys decide; each list it shows is a [`PickerList`]: the
//! rows with matching, section and tab scoping, the lines shown, and the
//! selection. The application paints them and owns the query field.
//!
//! Rows are matched with the shared [`crate::matching`] matcher in tiers:
//! label matches rank above description matches, which rank above matches in
//! a row's hidden match text. Within a tier the matcher's order applies, and
//! ties keep the caller's order, as does an empty query.
//!
//! A list may have scope tabs. A row tagged with tab ids shows only in those
//! tabs, and an untagged row shows in all of them.
//!
//! A list may group its rows into sections. Rows group by section in the
//! declared order (a row naming none belongs to the first section), matching
//! and ranking happen inside each section, and a section with a label shows a
//! header line the selection skips. Supplied rows keep their order and get a
//! header wherever the section changes.

use std::{cmp::Reverse, ops::Range};

use crate::matching::{MatchStyle, Matcher, Query};

mod session;
pub use session::{
    PickerAction, PickerAsk, PickerEffect, PickerEvent, PickerHighlight, PickerLevel, PickerOpen,
    PickerRequest, PickerSession, PickerToggle, SuppliedRows,
};

/// One row offered to a picker.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PickerEntry {
    pub label: String,
    /// Muted text beside the label.
    pub description: Option<String>,
    /// A muted second line.
    pub detail: Option<String>,
    /// Right-aligned text, such as a keybinding.
    pub hint: Option<String>,
    /// Painted before the label.
    pub icon: Option<knot_protocol::IconRef>,
    /// Matched after the label and description but never displayed.
    pub match_text: Option<String>,
    /// Names the row to an owner that supplies the rows.
    pub id: Option<String>,
    /// The picker opens with this row highlighted.
    pub selected: bool,
    /// The tabs the row belongs to; it shows in every tab when empty.
    pub tabs: Vec<String>,
    /// The ID of the section the row belongs to; the first when absent.
    pub section: Option<String>,
    /// Painted in place of the icon.
    pub badge: Option<knot_protocol::PickerBadge>,
    /// Struck through and dimmed; accepting the row does nothing.
    pub disabled: bool,
    /// The IDs of the picker's actions the row offers, in order.
    pub actions: Vec<String>,
    /// Accepting the row opens a nested list of its own.
    pub opens: bool,
    /// The command that opens the list in place of the picker's owner.
    pub command: Option<String>,
    /// Byte ranges of the label and description a supplied row highlights.
    pub label_matches: Vec<Range<usize>>,
    pub description_matches: Vec<Range<usize>>,
}

impl From<knot_protocol::PickerItem> for PickerEntry {
    fn from(item: knot_protocol::PickerItem) -> Self {
        Self {
            id: Some(item.id),
            description: item.description,
            detail: item.detail,
            hint: item.hint,
            icon: item.icon,
            selected: item.selected,
            tabs: item.tabs,
            section: item.section,
            badge: item.badge,
            disabled: item.disabled,
            actions: item.actions,
            opens: item.opens || item.command.is_some(),
            command: item.command,
            ..Self::new(item.label)
        }
    }
}

impl PickerEntry {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            ..Self::default()
        }
    }
}

/// One scope tab of a picker.
#[derive(Clone, Debug, PartialEq)]
pub struct PickerTab {
    pub id: String,
    pub label: String,
    /// Replaces the picker title in the empty query field while active.
    pub placeholder: Option<String>,
}

/// One section of a picker.
#[derive(Clone, Debug, PartialEq)]
pub struct PickerSection {
    pub id: String,
    pub label: Option<String>,
}

/// One line of the list: a section header or the match at that index.
#[derive(Clone, Debug, PartialEq)]
pub enum ListLine {
    Header(String),
    Match(usize),
}

/// One visible row: the entry index and its highlighted byte ranges.
#[derive(Clone, Debug, PartialEq)]
pub struct PickerMatch {
    pub entry: usize,
    pub label: Vec<Range<usize>>,
    pub description: Vec<Range<usize>>,
}

/// One list of a picker. It shows no rows until [`Self::filter`] or
/// [`Self::supply`].
#[derive(Debug, Default)]
pub struct PickerList {
    entries: Vec<PickerEntry>,
    matches: Vec<PickerMatch>,
    sections: Vec<PickerSection>,
    lines: Vec<ListLine>,
    tabs: Vec<PickerTab>,
    active_tab: usize,
    selected: usize,
}

impl PickerList {
    pub fn new(entries: Vec<PickerEntry>) -> Self {
        Self {
            entries,
            ..Self::default()
        }
    }

    pub fn entries(&self) -> &[PickerEntry] {
        &self.entries
    }

    pub fn entry(&self, index: usize) -> &PickerEntry {
        &self.entries[index]
    }

    /// The rows that pass the query, in display order.
    pub fn matches(&self) -> &[PickerMatch] {
        &self.matches
    }

    /// The list as shown: the matches with headers between sections.
    pub fn lines(&self) -> &[ListLine] {
        &self.lines
    }

    pub fn sectioned(&self) -> bool {
        !self.sections.is_empty()
    }

    pub fn tabs(&self) -> &[PickerTab] {
        &self.tabs
    }

    pub fn active_tab_index(&self) -> usize {
        self.active_tab
    }

    pub fn active_tab(&self) -> Option<&PickerTab> {
        self.tabs.get(self.active_tab)
    }

    pub fn tab_index(&self, id: &str) -> Option<usize> {
        self.tabs.iter().position(|tab| tab.id == id)
    }

    /// The tab `delta` places from the active one, wrapping; `None` when
    /// there are fewer than two tabs.
    pub fn tab_after(&self, delta: isize) -> Option<usize> {
        let count = self.tabs.len() as isize;
        (count > 1).then(|| (self.active_tab as isize + delta).rem_euclid(count) as usize)
    }

    /// The index in [`Self::matches`] of the selected row.
    pub fn selected(&self) -> usize {
        self.selected
    }

    /// The entry index of the selected row.
    pub fn selected_entry(&self) -> Option<usize> {
        self.matches.get(self.selected).map(|found| found.entry)
    }

    /// The index in [`Self::lines`] of the selected row.
    pub fn selected_line(&self) -> usize {
        self.lines
            .iter()
            .position(|line| *line == ListLine::Match(self.selected))
            .unwrap_or(self.selected)
    }

    /// Show scope tabs with the one at `initial` active (the first when out
    /// of range). They take effect at the next [`Self::filter`].
    pub fn set_tabs(&mut self, tabs: Vec<PickerTab>, initial: usize) {
        self.active_tab = if initial < tabs.len() { initial } else { 0 };
        self.tabs = tabs;
    }

    /// Group the rows into `sections`, in order, from the next
    /// [`Self::filter`] or [`Self::supply`].
    pub fn set_sections(&mut self, sections: Vec<PickerSection>) {
        self.sections = sections;
    }

    /// False when `tab` is already active or out of range.
    pub fn activate_tab(&mut self, tab: usize) -> bool {
        if tab >= self.tabs.len() || tab == self.active_tab {
            return false;
        }
        self.active_tab = tab;
        true
    }

    /// Show the rows of the active tab that match `query` in `styles`, and
    /// select the first.
    pub fn filter(&mut self, query: &str, styles: &[MatchStyle]) {
        self.selected = 0;
        self.matches = self.ranked(query, styles);
        if self.sections.len() > 1 {
            // A stable sort keeps each section's own order.
            let mut matches = std::mem::take(&mut self.matches);
            matches.sort_by_cached_key(|found| self.section_of(&self.entries[found.entry]));
            self.matches = matches;
        }
        self.rebuild_lines();
    }

    /// Replace the rows with `entries`, shown as given, and the sections when
    /// given. With `keep_selected` the selection follows the selected row's
    /// ID; returns whether it did, and otherwise selects the first row.
    pub fn supply(
        &mut self,
        entries: Vec<PickerEntry>,
        sections: Option<Vec<PickerSection>>,
        keep_selected: bool,
    ) -> bool {
        let kept = self
            .selected_entry()
            .filter(|_| keep_selected)
            .and_then(|entry| self.entries[entry].id.as_ref())
            .and_then(|id| {
                entries
                    .iter()
                    .position(|entry| entry.id.as_ref() == Some(id))
            });
        self.matches = entries
            .iter()
            .enumerate()
            .map(|(entry, item)| PickerMatch {
                entry,
                label: item.label_matches.clone(),
                description: item.description_matches.clone(),
            })
            .collect();
        self.entries = entries;
        if let Some(sections) = sections {
            self.sections = sections;
        }
        self.selected = kept.unwrap_or(0);
        self.rebuild_lines();
        kept.is_some()
    }

    /// Give the rows that offer actions a "→" hint unless they have their own.
    pub fn hint_actions(&mut self) {
        for entry in &mut self.entries {
            if !entry.actions.is_empty() && entry.hint.is_none() {
                entry.hint = Some("→".to_owned());
            }
        }
    }

    pub fn select_first(&mut self) {
        self.selected = 0;
    }

    /// Select the row marked as selected; false when none is shown.
    pub fn select_marked(&mut self) -> bool {
        self.select_where(|entry| entry.selected)
    }

    /// Select the row with `id`, if it is shown.
    pub fn select_id(&mut self, id: &str) {
        self.select_where(|entry| entry.id.as_deref() == Some(id));
    }

    /// Move the selection by `delta` rows. Single steps wrap around; page
    /// jumps stop at the ends.
    pub fn move_selection(&mut self, delta: isize) {
        let count = self.matches.len();
        self.selected = if count == 0 {
            0
        } else if delta.abs() == 1 {
            (self.selected as isize + delta).rem_euclid(count as isize) as usize
        } else {
            self.selected.saturating_add_signed(delta).min(count - 1)
        };
    }

    fn select_where(&mut self, wanted: impl Fn(&PickerEntry) -> bool) -> bool {
        let row = self
            .matches
            .iter()
            .position(|found| wanted(&self.entries[found.entry]));
        if let Some(row) = row {
            self.selected = row;
        }
        row.is_some()
    }

    /// Match the entries in the active tab against `query`, best first.
    fn ranked(&self, query: &str, styles: &[MatchStyle]) -> Vec<PickerMatch> {
        let tab = self.active_tab().map(|tab| &tab.id);
        let in_tab = self.entries.iter().enumerate().filter(|(_, item)| {
            item.tabs.is_empty() || tab.is_none_or(|tab| item.tabs.contains(tab))
        });
        let unmatched = |entry| PickerMatch {
            entry,
            label: Vec::new(),
            description: Vec::new(),
        };
        if query.trim().is_empty() {
            return in_tab.map(|(entry, _)| unmatched(entry)).collect();
        }
        let query = Query::new(query, styles);
        let mut matcher = Matcher::new();
        let mut scored = Vec::new();
        for (entry, item) in in_tab {
            let fields = [
                Some(item.label.as_str()),
                item.description.as_deref(),
                item.match_text.as_deref(),
            ];
            let found = fields
                .iter()
                .enumerate()
                .find_map(|(tier, text)| Some((tier, matcher.find(&query, (*text)?)?)));
            if let Some((tier, found)) = found {
                let mut row = unmatched(entry);
                match tier {
                    0 => row.label = found.ranges,
                    1 => row.description = found.ranges,
                    _ => {}
                }
                scored.push((tier, found.style, Reverse(found.score), row));
            }
        }
        // A stable sort keeps the caller's order among equal scores.
        scored.sort_by_key(|(tier, style, score, _)| (*tier, *style, *score));
        scored.into_iter().map(|(.., row)| row).collect()
    }

    /// The index of the section an entry belongs to.
    fn section_of(&self, entry: &PickerEntry) -> usize {
        entry
            .section
            .as_ref()
            .and_then(|id| self.sections.iter().position(|section| &section.id == id))
            .unwrap_or(0)
    }

    /// Rebuild the shown lines from the matches, with a header wherever a
    /// labeled section starts.
    fn rebuild_lines(&mut self) {
        let mut lines = Vec::new();
        let mut current = None;
        for (index, found) in self.matches.iter().enumerate() {
            let section = self.section_of(&self.entries[found.entry]);
            if !self.sections.is_empty() && current != Some(section) {
                current = Some(section);
                if let Some(label) = &self.sections[section].label {
                    lines.push(ListLine::Header(label.clone()));
                }
            }
            lines.push(ListLine::Match(index));
        }
        self.lines = lines;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::matching::DEFAULT_STYLES;

    fn entry(label: &str, description: Option<&str>) -> PickerEntry {
        PickerEntry {
            description: description.map(str::to_owned),
            ..PickerEntry::new(label)
        }
    }

    fn list(entries: Vec<PickerEntry>) -> PickerList {
        let mut list = PickerList::new(entries);
        list.filter("", &DEFAULT_STYLES);
        list
    }

    fn shown_entries(list: &PickerList) -> Vec<usize> {
        list.matches().iter().map(|found| found.entry).collect()
    }

    fn labels(list: &PickerList) -> Vec<&str> {
        list.matches()
            .iter()
            .map(|found| list.entry(found.entry).label.as_str())
            .collect()
    }

    fn highlights(list: &PickerList, entry: usize) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
        list.matches()
            .iter()
            .find(|found| found.entry == entry)
            .map(|found| (found.label.clone(), found.description.clone()))
            .unwrap_or_default()
    }

    /// The shown lines, headers as `# label`.
    fn shown(list: &PickerList) -> Vec<String> {
        list.lines()
            .iter()
            .map(|line| match line {
                ListLine::Header(label) => format!("# {label}"),
                ListLine::Match(index) => list.entry(list.matches()[*index].entry).label.clone(),
            })
            .collect()
    }

    const COMMANDS: &[&str] = &[
        "Close Tab",
        "Close Window",
        "Copy",
        "Cut",
        "New Document",
        "New Terminal",
        "New Window",
        "Open…",
        "Paste",
        "Recover Unsaved Documents…",
        "Restart Extension…",
        "Save",
        "Save As…",
        "Set Language Mode…",
        "Show Command Palette",
        "Split Down",
        "Split Right",
        "Toggle Terminal Mouse Reporting",
    ];

    #[test]
    fn ranks_the_expected_command_first() {
        let mut list = list(COMMANDS.iter().map(|label| entry(label, None)).collect());
        for (query, expected) in [
            ("save", "Save"),
            ("saveas", "Save As…"),
            ("sa a", "Save As…"),
            ("nt", "New Terminal"),
            ("new term", "New Terminal"),
            ("nw", "New Window"),
            ("copy", "Copy"),
            ("spr", "Split Right"),
            ("sd", "Split Down"),
            ("lang", "Set Language Mode…"),
            ("palette", "Show Command Palette"),
            ("rest", "Restart Extension…"),
            ("tmr", "Toggle Terminal Mouse Reporting"),
        ] {
            list.filter(query, &DEFAULT_STYLES);
            assert_eq!(labels(&list).first(), Some(&expected), "query {query:?}");
        }
    }

    #[test]
    fn ranks_paths_by_their_file_name() {
        let paths = [
            "src/app/product/commands.rs",
            "src/app/commands/catalog.rs",
            "src/app/command_palette.rs",
            "docs/architecture/commands.md",
        ];
        let mut list = list(paths.iter().map(|path| entry(path, None)).collect());
        list.filter("catalog", &DEFAULT_STYLES);
        assert_eq!(labels(&list), ["src/app/commands/catalog.rs"]);
        list.filter("cmdpal", &DEFAULT_STYLES);
        assert_eq!(labels(&list).first(), Some(&"src/app/command_palette.rs"));
    }

    #[test]
    fn empty_query_and_ties_keep_the_callers_order() {
        let mut list = list(vec![
            entry("beta", None),
            entry("alpha", None),
            entry("alpha", None),
        ]);
        assert_eq!(shown_entries(&list), [0, 1, 2]);
        list.filter("alpha", &DEFAULT_STYLES);
        assert_eq!(shown_entries(&list), [1, 2]);
        list.filter("   ", &DEFAULT_STYLES);
        assert_eq!(shown_entries(&list), [0, 1, 2]);
    }

    #[test]
    fn label_matches_rank_above_description_and_hidden_text() {
        let hidden = PickerEntry {
            match_text: Some("files.recent".into()),
            ..PickerEntry::new("Open Recent")
        };
        let mut list = list(vec![
            hidden,
            entry("Projects", Some("recent folders")),
            entry("Recent Files", None),
        ]);
        list.filter("recent", &DEFAULT_STYLES);
        // Label matches rank above the description match, and the prefix
        // match leads the other label match.
        assert_eq!(labels(&list), ["Recent Files", "Open Recent", "Projects"]);
        list.filter("files.rec", &DEFAULT_STYLES);
        assert_eq!(labels(&list), ["Open Recent"]);
        assert_eq!(highlights(&list, 0), (Vec::new(), Vec::new()));
    }

    #[test]
    #[allow(clippy::single_range_in_vec_init)]
    fn highlights_cover_matched_bytes_in_multibyte_text() {
        let mut list = list(vec![entry("Café crème", Some("naïve 日本語"))]);
        list.filter("cafe", &DEFAULT_STYLES);
        assert_eq!(highlights(&list, 0).0, [0..5]);
        list.filter("cre", &DEFAULT_STYLES);
        assert_eq!(highlights(&list, 0).0, [6..10]);
        list.filter("日本", &DEFAULT_STYLES);
        let (label, description) = highlights(&list, 0);
        assert!(label.is_empty());
        assert_eq!(description, [7..13]);
    }

    #[test]
    fn the_marked_row_can_be_selected() {
        let marked = PickerEntry {
            selected: true,
            ..entry("Beta", None)
        };
        let mut list = list(vec![entry("Alpha", None), marked, entry("Gamma", None)]);
        assert!(list.select_marked());
        assert_eq!(list.selected_entry(), Some(1));
    }

    #[test]
    fn single_steps_wrap_while_page_jumps_stop_at_the_ends() {
        let mut list = list(vec![
            entry("Alpha", None),
            entry("Beta", None),
            entry("Gamma", None),
        ]);
        list.move_selection(-1);
        assert_eq!(list.selected(), 2);
        list.move_selection(1);
        assert_eq!(list.selected(), 0);
        list.move_selection(10);
        assert_eq!(list.selected(), 2);
        list.move_selection(-10);
        assert_eq!(list.selected(), 0);
        list.filter("zzz", &DEFAULT_STYLES);
        list.move_selection(1);
        assert_eq!(list.selected_entry(), None);
    }

    fn tabs() -> Vec<PickerTab> {
        ["all", "files", "actions"]
            .map(|id| PickerTab {
                id: id.into(),
                label: id.to_uppercase(),
                placeholder: None,
            })
            .into()
    }

    fn tagged(label: &str, tabs: &[&str]) -> PickerEntry {
        PickerEntry {
            tabs: tabs.iter().map(|tab| (*tab).to_owned()).collect(),
            ..PickerEntry::new(label)
        }
    }

    fn section(id: &str, label: Option<&str>) -> PickerSection {
        PickerSection {
            id: id.into(),
            label: label.map(str::to_owned),
        }
    }

    fn in_section(label: &str, section: Option<&str>) -> PickerEntry {
        PickerEntry {
            section: section.map(str::to_owned),
            ..PickerEntry::new(label)
        }
    }

    fn cycle(list: &mut PickerList, delta: isize, query: &str) {
        let tab = list.tab_after(delta).expect("tabs to cycle");
        assert!(list.activate_tab(tab));
        list.filter(query, &DEFAULT_STYLES);
    }

    #[test]
    fn the_active_tab_filters_rows_before_matching_and_cycling_wraps() {
        let mut list = list(vec![
            tagged("main.rs", &["all", "files"]),
            tagged("Save", &["all", "actions"]),
            tagged("Save File", &["actions"]),
            entry("Everywhere", None),
        ]);
        // A list without tabs shows every row.
        assert_eq!(list.tab_after(1), None);
        assert_eq!(shown_entries(&list), [0, 1, 2, 3]);
        list.set_tabs(tabs(), 0);
        list.filter("", &DEFAULT_STYLES);
        // Untagged rows show in every tab.
        assert_eq!(shown_entries(&list), [0, 1, 3]);
        cycle(&mut list, 1, "");
        assert_eq!(shown_entries(&list), [0, 3]);
        cycle(&mut list, 1, "");
        assert_eq!(shown_entries(&list), [1, 2, 3]);
        list.filter("save", &DEFAULT_STYLES);
        assert_eq!(shown_entries(&list), [1, 2]);
        cycle(&mut list, 1, "save");
        assert_eq!(list.active_tab_index(), 0);
        assert_eq!(shown_entries(&list), [1]);
        cycle(&mut list, -1, "save");
        assert_eq!(list.active_tab_index(), 2);
        assert_eq!(shown_entries(&list), [1, 2]);
        // The initial tab starts active; one out of range falls back to the first.
        list.set_tabs(tabs(), 1);
        assert_eq!(list.active_tab_index(), 1);
        list.set_tabs(tabs(), 9);
        assert_eq!(list.active_tab_index(), 0);
    }

    #[test]
    fn sections_group_rows_match_within_each_and_hide_when_empty() {
        let mut list = list(vec![
            in_section("Recent one", Some("recent")),
            in_section("Open one", Some("open")),
            in_section("Folder", Some("tail")),
            in_section("Open two", None),
            in_section("Recent two", Some("recent")),
        ]);
        list.set_sections(vec![
            section("open", Some("Open")),
            section("recent", Some("Recent")),
            section("tail", None),
        ]);
        list.filter("", &DEFAULT_STYLES);
        // A row with no section is in the first one; a section without a
        // label has no header.
        assert_eq!(
            shown(&list),
            [
                "# Open",
                "Open one",
                "Open two",
                "# Recent",
                "Recent one",
                "Recent two",
                "Folder"
            ]
        );
        // The selection never lands on a header.
        assert_eq!(list.selected_entry(), Some(1));
        assert_eq!(list.selected_line(), 1);
        list.move_selection(1);
        list.move_selection(1);
        assert_eq!(list.selected_entry(), Some(0));
        assert_eq!(list.selected_line(), 4);
        list.move_selection(-1);
        assert_eq!(list.selected_entry(), Some(3));
        // Sections without a match disappear.
        list.filter("two", &DEFAULT_STYLES);
        assert_eq!(
            shown(&list),
            ["# Open", "Open two", "# Recent", "Recent two"]
        );
        list.filter("folder", &DEFAULT_STYLES);
        assert_eq!(shown(&list), ["Folder"]);
        list.filter("zzz", &DEFAULT_STYLES);
        assert!(shown(&list).is_empty());
    }

    #[test]
    fn sections_combine_with_tabs() {
        let mut list = list(vec![
            PickerEntry {
                section: Some("b".into()),
                ..tagged("Save", &["all", "actions"])
            },
            PickerEntry {
                section: Some("a".into()),
                ..tagged("main.rs", &["all", "files"])
            },
            PickerEntry {
                section: Some("a".into()),
                ..tagged("Save As", &["actions"])
            },
        ]);
        list.set_tabs(tabs(), 0);
        list.set_sections(vec![section("a", Some("A")), section("b", Some("B"))]);
        list.filter("", &DEFAULT_STYLES);
        assert_eq!(shown(&list), ["# A", "main.rs", "# B", "Save"]);
        cycle(&mut list, 2, "");
        assert_eq!(shown(&list), ["# A", "Save As", "# B", "Save"]);
    }

    #[test]
    fn supplied_rows_keep_their_order_with_a_header_where_the_section_changes() {
        let mut list = PickerList::default();
        list.set_sections(vec![section("a", Some("A")), section("b", Some("B"))]);
        let rows = vec![
            in_section("one", Some("b")),
            in_section("two", Some("b")),
            in_section("three", Some("a")),
        ];
        list.supply(rows, None, false);
        assert_eq!(shown(&list), ["# B", "one", "two", "# A", "three"]);
        assert_eq!(list.selected_entry(), Some(0));
    }

    #[test]
    fn supplied_rows_keep_the_selected_id_only_when_asked() {
        let rows = |ids: &[&str]| {
            ids.iter()
                .map(|id| PickerEntry {
                    id: Some((*id).to_owned()),
                    ..PickerEntry::new(*id)
                })
                .collect::<Vec<_>>()
        };
        let mut list = PickerList::default();
        list.supply(rows(&["a", "b"]), None, true);
        list.move_selection(1);
        assert!(list.supply(rows(&["z", "a", "b"]), None, true));
        assert_eq!(list.selected_entry(), Some(2));
        assert!(!list.supply(rows(&["z", "a"]), None, true));
        assert_eq!(list.selected_entry(), Some(0));
        list.move_selection(1);
        assert!(!list.supply(rows(&["z", "a"]), None, false));
        assert_eq!(list.selected_entry(), Some(0));
    }
}
