//! One picker's interaction: the query, the lists a row opens, row actions,
//! toggles, and what Enter does while rows are awaited.
//!
//! The session holds the query; the application's field mirrors it. Edits of
//! the field reach the session through [`PickerSession::edit_query`], and an
//! effect replaces the field's text when the session changes the query.
//! Methods return the effects to apply in order, or `None` when they do not
//! apply and nothing changed.

use super::{PickerEntry, PickerList, PickerSection, PickerTab};
use crate::{keys::Keystroke, matching::MatchStyle};

const PAGE_ROWS: isize = 10;

/// What a picker reports to its owner.
#[derive(Clone, Debug, PartialEq)]
pub enum PickerEvent {
    /// The highlighted entry changed; `None` when nothing matches.
    Highlighted(Option<usize>),
    Confirmed(usize),
    /// The alternate accept key on the entry.
    Alternate(usize),
    /// The alternate accept key on a picker that accepts its query: what
    /// the field asks, and the highlighted entry when the rows answer it.
    QueryAccepted(PickerAsk, Option<usize>),
    /// The action with the second ID was chosen on the entry with the first.
    /// The row, the action, and the query the rows were filtered by.
    Action(String, String, String),
    /// Enter before supplied rows answer the query: the picker confirms once
    /// [`PickerSession::supply`] brings some or
    /// [`PickerSession::end_answers`] ends them.
    Pending,
    Dismissed,
    /// A picker whose rows are supplied: the query, the active tab, or a
    /// toggle changed and the owner should answer with
    /// [`PickerSession::supply`].
    Queried(PickerAsk),
    /// The row with the last ID of the path was accepted and opens a list:
    /// the owner should answer with [`PickerSession::answer_open`].
    Open(PickerOpen),
    /// ← or Esc at the top of a picker shown for a row of the picker below
    /// it: that picker should show again.
    Back,
}

/// What the view of a picker does after a transition.
#[derive(Clone, Debug, PartialEq)]
pub enum PickerEffect {
    /// Replace the field's text with the session's query.
    SetText(String),
    SetPlaceholder(String),
    ScrollToTop,
    ScrollToSelected,
    Emit(PickerEvent),
}

/// What the owner of a picker is asked to answer.
#[derive(Clone, Debug, PartialEq)]
pub enum PickerRequest {
    /// The rows for a query, tab, and toggles of the list at `path`.
    Rows { ask: PickerAsk, path: Vec<String> },
    /// The list a row opens.
    Open(PickerOpen),
}

/// One accepting of a row that opens a list.
#[derive(Clone, Debug, PartialEq)]
pub struct PickerOpen {
    /// Tells apart the times the same row was accepted.
    id: u64,
    /// The path that ends with the row's ID.
    pub path: Vec<String>,
    /// The command the row runs, whose picker stands in for its list.
    pub command: Option<String>,
}

/// The highlighted row's ID, `None` when nothing matches, and the path of
/// the list it is in.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PickerHighlight {
    pub id: Option<String>,
    pub path: Vec<String>,
}

/// A list a row opens: its rows, or none when the owner supplies them per
/// query, and what the list declares.
pub struct PickerLevel {
    pub title: String,
    pub entries: Option<Vec<PickerEntry>>,
    pub tabs: Vec<PickerTab>,
    pub initial_tab: usize,
    pub sections: Vec<PickerSection>,
    pub actions: Vec<PickerAction>,
}

impl From<knot_protocol::PickerLevel> for PickerLevel {
    fn from(level: knot_protocol::PickerLevel) -> Self {
        let initial_tab = level
            .initial_tab
            .and_then(|id| level.tabs.iter().position(|tab| tab.id == id))
            .unwrap_or(0);
        Self {
            title: level.title,
            entries: (!level.queried).then(|| level.items.into_iter().map(Into::into).collect()),
            tabs: level
                .tabs
                .into_iter()
                .map(|tab| PickerTab {
                    id: tab.id,
                    label: tab.label,
                    placeholder: tab.placeholder,
                })
                .collect(),
            initial_tab,
            sections: level
                .sections
                .into_iter()
                .map(|section| PickerSection {
                    id: section.id,
                    label: section.label,
                })
                .collect(),
            actions: level
                .actions
                .into_iter()
                .map(|action| PickerAction {
                    id: action.id,
                    label: action.label,
                    icon: action.icon,
                })
                .collect(),
        }
    }
}

/// One action a picker offers on its rows.
#[derive(Clone, Debug, PartialEq)]
pub struct PickerAction {
    pub id: String,
    pub label: String,
    pub icon: Option<knot_protocol::IconRef>,
}

/// What supplied rows answer: the query, the active tab's ID, and the IDs of
/// the toggles that are on, in their order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PickerAsk {
    pub query: String,
    pub tab: Option<String>,
    pub toggled: Vec<String>,
}

/// One answer to what a picker with supplied rows asked.
#[derive(Default)]
pub struct SuppliedRows {
    pub entries: Vec<PickerEntry>,
    /// Replace the list's sections when given.
    pub sections: Option<Vec<PickerSection>>,
    pub footer: Option<String>,
    /// Whether later answers to the same ask may replace this one, until
    /// [`PickerSession::end_answers`].
    pub more: bool,
}

impl From<Vec<PickerEntry>> for SuppliedRows {
    fn from(entries: Vec<PickerEntry>) -> Self {
        Self {
            entries,
            ..Self::default()
        }
    }
}

/// An option shown beside the field, on or off; the owner reads it with
/// each query.
#[derive(Clone, Debug, PartialEq)]
pub struct PickerToggle {
    pub id: String,
    pub icon: knot_protocol::IconRef,
    pub tooltip: Option<String>,
    pub on: bool,
}

/// The rows a picker shows, and what they declare and answer.
#[derive(Default)]
struct Rows {
    title: Option<String>,
    list: PickerList,
    /// The actions rows may offer.
    actions: Vec<PickerAction>,
    /// Whether the owner supplies the rows for each query, shown as given,
    /// instead of the list matching its entries.
    supplied: bool,
    /// What the supplied rows answer; `None` before the first answer.
    answered: Option<PickerAsk>,
    /// Whether later answers to `answered` may replace the rows.
    more: bool,
    /// Muted text under the rows, given with the supplied rows.
    footer: Option<String>,
}

impl Rows {
    fn hint_actions(&mut self) {
        if !self.actions.is_empty() {
            self.list.hint_actions();
        }
    }
}

/// Rows set aside while others show in their place: one row's actions, or
/// the list that row opened.
struct SavedRows {
    /// The ID of the row the other list belongs to.
    item: String,
    query: String,
    rows: Rows,
}

/// The state of one picker.
pub struct PickerSession {
    query: String,
    shown: Rows,
    /// The rows set aside while one row's actions show.
    in_actions: Option<SavedRows>,
    /// The lists above the one shown, outermost first; each set aside while
    /// the row it opened is shown.
    levels: Vec<SavedRows>,
    /// The accepted row whose list the owner has not answered yet. The field
    /// is frozen meanwhile.
    opening: Option<PickerOpen>,
    /// How many times a row was accepted to open a list.
    opens: u64,
    /// The titles leading to the row of the picker below that this one was
    /// shown for, outermost first; empty for a picker of its own.
    under: Vec<String>,
    /// The highlighted entry last reported.
    highlighted: Option<usize>,
    /// The options beside the field, shared by every list.
    toggles: Vec<PickerToggle>,
    /// Whether the alternate accept key settles with the query even when no
    /// row can be accepted.
    accepts_query: bool,
    /// Enter was pressed before rows answered the field. The field is frozen
    /// and the highlighted row is confirmed once they do.
    confirm_pending: bool,
}

impl PickerSession {
    /// A picker over `entries`, or with no rows until its owner answers the
    /// query when there are none.
    pub fn new(title: Option<String>, entries: Option<Vec<PickerEntry>>) -> Self {
        let mut session = Self {
            query: String::new(),
            shown: Rows {
                title,
                supplied: entries.is_none(),
                list: PickerList::new(entries.unwrap_or_default()),
                ..Rows::default()
            },
            in_actions: None,
            levels: Vec::new(),
            opening: None,
            opens: 0,
            under: Vec::new(),
            highlighted: None,
            toggles: Vec::new(),
            accepts_query: false,
            confirm_pending: false,
        };
        session.show_all();
        session.shown.list.select_marked();
        session.highlighted = session.selected_entry();
        session
    }

    pub fn list(&self) -> &PickerList {
        &self.shown.list
    }

    /// The entry index of the selected row.
    pub fn selected_entry(&self) -> Option<usize> {
        self.shown.list.selected_entry()
    }

    /// The title, which names the kind of picker.
    pub fn title(&self) -> Option<&str> {
        self.shown.title.as_deref()
    }

    pub fn footer(&self) -> Option<&str> {
        self.shown.footer.as_deref()
    }

    pub fn toggles(&self) -> &[PickerToggle] {
        &self.toggles
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    /// The query of the top-level list: the one set aside while the picker
    /// shows a row's actions or a nested list.
    pub fn rows_query(&self) -> &str {
        self.levels
            .first()
            .or(self.in_actions.as_ref())
            .map_or(&self.query, |saved| &saved.query)
    }

    /// What the empty field of a list shows: the active tab's placeholder, or
    /// the title.
    pub fn placeholder(&self) -> String {
        self.shown
            .list
            .active_tab()
            .and_then(|tab| tab.placeholder.clone())
            .or_else(|| self.shown.title.clone())
            .unwrap_or_default()
    }

    /// What supplied rows must answer now.
    pub fn ask(&self) -> PickerAsk {
        PickerAsk {
            query: self.query.clone(),
            tab: self.shown.list.active_tab().map(|tab| tab.id.clone()),
            toggled: self
                .toggles
                .iter()
                .filter(|toggle| toggle.on)
                .map(|toggle| toggle.id.clone())
                .collect(),
        }
    }

    /// Whether the owner supplies the rows shown.
    pub fn is_supplied(&self) -> bool {
        self.shown.supplied
    }

    /// Whether the rows shown were supplied for what the field asks now.
    pub fn is_answered(&self) -> bool {
        self.shown.answered.as_ref() == Some(&self.ask())
    }

    /// Whether a row was accepted to open a list not answered yet.
    pub fn is_opening(&self) -> bool {
        self.opening.is_some()
    }

    /// Whether the field is frozen until the owner answers.
    pub fn frozen(&self) -> bool {
        self.confirm_pending || self.is_opening()
    }

    /// The IDs of the rows opened to reach the list shown.
    pub fn path(&self) -> Vec<String> {
        self.levels.iter().map(|level| level.item.clone()).collect()
    }

    /// The titles of the lists from the top down to the one shown; empty at
    /// the top. The action list shows under the title of the list it belongs
    /// to.
    pub fn trail(&self) -> Vec<String> {
        let mut trail = self.under.clone();
        trail.extend(
            self.levels
                .iter()
                .chain(&self.in_actions)
                .map(|saved| saved.rows.title.clone().unwrap_or_default()),
        );
        if self.in_actions.is_none() && !trail.is_empty() {
            trail.push(self.shown.title.clone().unwrap_or_default());
        }
        trail
    }

    /// The titles from the top down to the list shown.
    pub fn titles(&self) -> Vec<String> {
        let trail = self.trail();
        if trail.is_empty() {
            vec![self.shown.title.clone().unwrap_or_default()]
        } else {
            trail
        }
    }

    /// Show this picker for a row of the picker below, whose list has
    /// `titles`: it shows them in its trail, and stepping back from its top
    /// returns there.
    pub fn set_under(&mut self, titles: Vec<String>) {
        self.under = titles;
    }

    /// Settle with the query when the alternate accept key does, even with
    /// no row to accept.
    pub fn set_accepts_query(&mut self, accepts: bool) {
        self.accepts_query = accepts;
    }

    /// Show `toggles` beside the field.
    pub fn set_toggles(&mut self, toggles: Vec<PickerToggle>) {
        self.toggles = toggles;
    }

    /// Offer `actions` on the rows that list them. Such rows show a "→" hint
    /// unless they have their own.
    pub fn set_actions(&mut self, actions: Vec<PickerAction>) {
        self.shown.actions = actions;
        self.shown.hint_actions();
    }

    /// Show scope tabs with the one at `initial` active (the first when out
    /// of range). Rows are filtered by the active tab from here on.
    pub fn set_tabs(
        &mut self,
        tabs: Vec<PickerTab>,
        initial: usize,
        styles: &[MatchStyle],
    ) -> Vec<PickerEffect> {
        self.shown.list.set_tabs(tabs, initial);
        self.refilter(styles);
        self.highlighted = self.selected_entry();
        vec![
            PickerEffect::SetPlaceholder(self.placeholder()),
            PickerEffect::ScrollToTop,
        ]
    }

    /// Group the rows into `sections`, in order.
    pub fn set_sections(
        &mut self,
        sections: Vec<PickerSection>,
        styles: &[MatchStyle],
    ) -> Vec<PickerEffect> {
        self.shown.list.set_sections(sections);
        self.refilter(styles);
        self.highlighted = self.selected_entry();
        vec![PickerEffect::ScrollToTop]
    }

    /// The field now holds `query`: filter the rows by it, or ask for the
    /// rows that answer it.
    pub fn edit_query(&mut self, query: &str, styles: &[MatchStyle]) -> Option<Vec<PickerEffect>> {
        if self.query == query {
            return None;
        }
        self.query = query.to_owned();
        if self.shown.supplied {
            return Some(vec![self.queried()]);
        }
        self.refilter(styles);
        let mut effects = vec![PickerEffect::ScrollToTop];
        effects.extend(self.report_highlight());
        Some(effects)
    }

    /// Make the tab `delta` places from the active one active, wrapping.
    /// `None` when the picker has fewer than two tabs.
    pub fn cycle_tab(&mut self, delta: isize, styles: &[MatchStyle]) -> Option<Vec<PickerEffect>> {
        let next = self.shown.list.tab_after(delta)?;
        Some(self.select_tab(next, styles))
    }

    /// Make the tab at `tab` active, unless the field is frozen.
    pub fn select_tab(&mut self, tab: usize, styles: &[MatchStyle]) -> Vec<PickerEffect> {
        if self.frozen() || !self.shown.list.activate_tab(tab) {
            return Vec::new();
        }
        self.refilter(styles);
        let mut effects = vec![
            PickerEffect::SetPlaceholder(self.placeholder()),
            PickerEffect::ScrollToTop,
        ];
        if self.shown.supplied {
            effects.push(self.queried());
        } else {
            effects.extend(self.report_highlight());
        }
        effects
    }

    /// Make the tab with ID `id` active for the rows just supplied, which
    /// already answer it, so nothing is asked again. Nothing changes for an
    /// ID that names no tab.
    pub fn show_tab(&mut self, id: &str) -> Option<Vec<PickerEffect>> {
        let tab = self.shown.list.tab_index(id)?;
        if !self.shown.list.activate_tab(tab) {
            return None;
        }
        self.shown.answered = Some(self.ask());
        Some(vec![PickerEffect::SetPlaceholder(self.placeholder())])
    }

    /// Turn the toggle with ID `id` on or off and ask for the rows again;
    /// `None` when there is no such toggle or the field is frozen.
    pub fn flip_toggle(&mut self, id: &str) -> Option<Vec<PickerEffect>> {
        if self.frozen() || self.in_actions.is_some() {
            return None;
        }
        let toggle = self.toggles.iter_mut().find(|toggle| toggle.id == id)?;
        toggle.on = !toggle.on;
        if !self.shown.supplied {
            return Some(Vec::new());
        }
        self.shown.list.select_first();
        Some(vec![PickerEffect::ScrollToTop, self.queried()])
    }

    /// Whether [`Self::step_right`] applies.
    pub fn can_step_right(&self, caret_at_end: bool) -> bool {
        self.in_actions.is_none()
            && !self.frozen()
            && caret_at_end
            && self.selected_entry().is_some_and(|entry| {
                let entry = self.shown.list.entry(entry);
                !entry.actions.is_empty() || entry.opens
            })
    }

    /// Open the highlighted row's list, or show its actions, when the caret
    /// is at the end of the query.
    pub fn step_right(&mut self, caret_at_end: bool) -> Option<Vec<PickerEffect>> {
        if !self.can_step_right(caret_at_end) {
            return None;
        }
        let entry = self.selected_entry()?;
        if self.shown.list.entry(entry).opens {
            return Some(self.confirm_entry(entry));
        }
        self.show_actions()
    }

    /// Replace the rows with the highlighted row's actions. `None` when the
    /// row offers none, or the list already shows actions.
    pub fn show_actions(&mut self) -> Option<Vec<PickerEffect>> {
        if self.in_actions.is_some() || self.frozen() {
            return None;
        }
        let row = self.shown.list.entry(self.selected_entry()?);
        let offered: Vec<PickerEntry> = row
            .actions
            .iter()
            .filter_map(|id| self.shown.actions.iter().find(|action| &action.id == id))
            .map(|action| PickerEntry {
                id: Some(action.id.clone()),
                icon: action.icon.clone(),
                ..PickerEntry::new(action.label.clone())
            })
            .collect();
        let id = row.id.clone().filter(|_| !offered.is_empty())?;
        let placeholder = row.label.clone();
        let actions = Rows {
            title: self.shown.title.clone(),
            list: PickerList::new(offered),
            ..Rows::default()
        };
        self.in_actions = Some(self.set_aside(id, actions));
        self.show_all();
        Some(vec![
            PickerEffect::SetText(String::new()),
            PickerEffect::SetPlaceholder(placeholder),
            PickerEffect::ScrollToTop,
        ])
    }

    /// Choose `action` on the highlighted row; `None` when it does not offer
    /// it.
    pub fn run_action(&self, action: &str) -> Option<Vec<PickerEffect>> {
        if self.in_actions.is_some() || self.frozen() {
            return None;
        }
        let row = self.shown.list.entry(self.selected_entry()?);
        let id = row
            .id
            .clone()
            .filter(|_| row.actions.iter().any(|offered| offered == action))?;
        Some(vec![PickerEffect::Emit(PickerEvent::Action(
            id,
            action.to_owned(),
            self.query.clone(),
        ))])
    }

    /// Step back out of the action list or the level shown, as ← and Esc do,
    /// or at the top, to the picker below. `None` when there is nowhere to
    /// go back to.
    pub fn go_back(&mut self) -> Option<Vec<PickerEffect>> {
        if let Some(saved) = self.in_actions.take() {
            return Some(self.restore(saved));
        }
        if let Some(saved) = self.levels.pop() {
            let mut effects = self.restore(saved);
            effects.push(self.highlight());
            return Some(effects);
        }
        (!self.under.is_empty()).then(|| vec![PickerEffect::Emit(PickerEvent::Back)])
    }

    /// Answer `open`: show `level` in place of the list, under the accepted
    /// row, or stop waiting when there is none. Ignored unless `open` is the
    /// one awaited.
    pub fn answer_open(
        &mut self,
        open: &PickerOpen,
        level: Option<PickerLevel>,
    ) -> Option<Vec<PickerEffect>> {
        if self.opening.as_ref() != Some(open) {
            return None;
        }
        let Some(level) = level else {
            return self.cancel_open();
        };
        self.opening = None;
        Some(self.open_level(open.path.last().cloned().unwrap_or_default(), level))
    }

    /// Show `level` for the row `item` of the list shown.
    pub fn open_level(&mut self, item: String, level: PickerLevel) -> Vec<PickerEffect> {
        self.shown.list.select_id(&item);
        let mut rows = Rows {
            title: Some(level.title),
            supplied: level.entries.is_none(),
            list: PickerList::new(level.entries.unwrap_or_default()),
            actions: level.actions,
            ..Rows::default()
        };
        rows.list.set_sections(level.sections);
        rows.list.set_tabs(level.tabs, level.initial_tab);
        rows.hint_actions();
        let saved = self.set_aside(item, rows);
        self.levels.push(saved);
        self.show_all();
        let mut effects = vec![
            PickerEffect::SetText(String::new()),
            PickerEffect::SetPlaceholder(self.placeholder()),
            PickerEffect::ScrollToTop,
        ];
        if self.shown.list.select_marked() {
            effects.push(PickerEffect::ScrollToSelected);
        }
        if self.shown.supplied {
            effects.push(self.queried());
        }
        effects.push(self.highlight());
        effects
    }

    /// Stop waiting for the list a row was to open.
    pub fn cancel_open(&mut self) -> Option<Vec<PickerEffect>> {
        self.opening.take()?;
        Some(self.ask_unfinished().into_iter().collect())
    }

    /// Show `rows` in the given order as the answer to `ask`, unless the
    /// field, the active tab, or a toggle has changed since. A later answer to
    /// the same ask keeps the highlighted row, found by its ID, and the scroll
    /// position. Otherwise the first row is highlighted, and reported even
    /// when the index stays, because it may now name another row. `None` when
    /// the rows no longer answer.
    pub fn supply(
        &mut self,
        path: &[String],
        ask: &PickerAsk,
        rows: SuppliedRows,
    ) -> Option<Vec<PickerEffect>> {
        if !self.asks(path, ask) {
            return None;
        }
        let keep = self.shown.answered.as_ref() == Some(ask);
        let kept = self.shown.list.supply(rows.entries, rows.sections, keep);
        self.shown.footer = rows.footer;
        self.shown.hint_actions();
        self.shown.answered = Some(ask.clone());
        self.shown.more = rows.more;
        let mut effects = Vec::new();
        if kept {
            self.highlighted = self.selected_entry();
        } else {
            effects.push(PickerEffect::ScrollToTop);
            effects.push(self.highlight());
        }
        effects.extend(self.confirm_answered());
        Some(effects)
    }

    /// No later answer to `ask` follows for the list at `path`: the rows shown
    /// are its last.
    pub fn end_answers(&mut self, path: &[String], ask: &PickerAsk) -> Option<Vec<PickerEffect>> {
        if !self.asks(path, ask) || self.shown.answered.as_ref() != Some(ask) {
            return None;
        }
        self.shown.more = false;
        Some(self.confirm_answered())
    }

    pub fn move_selection(&mut self, delta: isize) -> Vec<PickerEffect> {
        self.shown.list.move_selection(delta);
        let mut effects = vec![PickerEffect::ScrollToSelected];
        effects.extend(self.report_highlight());
        effects
    }

    /// Accept the highlighted row, once the rows answer the field.
    pub fn confirm(&mut self) -> Vec<PickerEffect> {
        if self.is_opening() {
            return Vec::new();
        }
        if self.awaits_rows() {
            return if std::mem::replace(&mut self.confirm_pending, true) {
                Vec::new()
            } else {
                vec![PickerEffect::Emit(PickerEvent::Pending)]
            };
        }
        if let Some(entry) = self.selected_entry() {
            self.confirm_entry(entry)
        } else if self.accepts_query && self.in_actions.is_none() && !self.query.is_empty() {
            vec![PickerEffect::Emit(PickerEvent::QueryAccepted(
                self.ask(),
                None,
            ))]
        } else {
            Vec::new()
        }
    }

    /// Accept the highlighted row with the alternate accept key; like Enter
    /// while the list shows actions. A picker that accepts its query settles
    /// with it instead, naming the highlighted row when the rows answer the
    /// field.
    pub fn confirm_alternate(&mut self) -> Vec<PickerEffect> {
        if self.in_actions.is_some() {
            return self.confirm();
        }
        if self.frozen() {
            return Vec::new();
        }
        let entry = self
            .selected_entry()
            .filter(|&entry| !self.shown.list.entry(entry).disabled)
            .filter(|_| !self.shown.supplied || self.is_answered());
        let event = if self.accepts_query {
            Some(PickerEvent::QueryAccepted(self.ask(), entry))
        } else {
            entry.map(PickerEvent::Alternate)
        };
        event.map(PickerEffect::Emit).into_iter().collect()
    }

    /// Settle on `entry`: accept the row, or choose the action.
    pub fn confirm_entry(&mut self, entry: usize) -> Vec<PickerEffect> {
        let row = self.shown.list.entry(entry);
        let event = if let Some(saved) = &self.in_actions {
            PickerEvent::Action(
                saved.item.clone(),
                row.id.clone().unwrap_or_default(),
                saved.query.clone(),
            )
        } else if row.disabled {
            return Vec::new();
        } else if row.opens {
            let mut path = self.path();
            path.extend(row.id.clone());
            self.opens += 1;
            let open = PickerOpen {
                id: self.opens,
                path,
                command: row.command.clone(),
            };
            self.opening = Some(open.clone());
            PickerEvent::Open(open)
        } else {
            PickerEvent::Confirmed(entry)
        };
        vec![PickerEffect::Emit(event)]
    }

    /// Handle a key before the field sees it: a frozen picker takes every
    /// key, and Esc, or ← in an empty field, goes back.
    pub fn key_before_field(&mut self, keystroke: &Keystroke) -> Option<Vec<PickerEffect>> {
        let key = keystroke.key.to_lowercase();
        if self.frozen() {
            return Some(if key == "escape" {
                vec![PickerEffect::Emit(PickerEvent::Dismissed)]
            } else {
                Vec::new()
            });
        }
        if key == "escape" || (key == "left" && self.query.is_empty()) {
            return self.go_back();
        }
        None
    }

    /// Handle a key the field left; `None` when the picker ignores it.
    pub fn key_after_field(&mut self, keystroke: &Keystroke) -> Option<Vec<PickerEffect>> {
        Some(match keystroke.key.to_lowercase().as_str() {
            "escape" => vec![PickerEffect::Emit(PickerEvent::Dismissed)],
            "enter" => self.confirm(),
            "up" => self.move_selection(-1),
            "down" => self.move_selection(1),
            "pageup" => self.move_selection(-PAGE_ROWS),
            "pagedown" => self.move_selection(PAGE_ROWS),
            _ => return None,
        })
    }

    /// Show `rows` under an empty query, returning what they replace.
    fn set_aside(&mut self, item: String, rows: Rows) -> SavedRows {
        SavedRows {
            item,
            query: std::mem::take(&mut self.query),
            rows: std::mem::replace(&mut self.shown, rows),
        }
    }

    /// Put set-aside rows, query, and highlight back.
    fn restore(&mut self, saved: SavedRows) -> Vec<PickerEffect> {
        self.shown = saved.rows;
        self.query = saved.query;
        let mut effects = vec![
            PickerEffect::SetText(self.query.clone()),
            PickerEffect::SetPlaceholder(self.placeholder()),
            PickerEffect::ScrollToSelected,
        ];
        effects.extend(self.ask_unfinished());
        effects
    }

    /// Ask again for supplied rows that do not answer the field in full:
    /// answers are dropped while the list is set aside or opens a row, and a
    /// toggle may have changed meanwhile.
    fn ask_unfinished(&self) -> Option<PickerEffect> {
        (self.shown.supplied && (self.shown.more || !self.is_answered())).then(|| self.queried())
    }

    fn queried(&self) -> PickerEffect {
        PickerEffect::Emit(PickerEvent::Queried(self.ask()))
    }

    /// Report the highlighted entry, whether or not it changed.
    fn highlight(&mut self) -> PickerEffect {
        self.highlighted = self.selected_entry();
        PickerEffect::Emit(PickerEvent::Highlighted(self.highlighted))
    }

    /// Report the highlighted entry if it changed. Actions are not reported.
    fn report_highlight(&mut self) -> Option<PickerEffect> {
        (self.in_actions.is_none() && self.selected_entry() != self.highlighted)
            .then(|| self.highlight())
    }

    /// Show the rows that pass the query, highlighting the first. Supplied
    /// rows show as given.
    fn refilter(&mut self, styles: &[MatchStyle]) {
        if self.shown.supplied {
            self.shown.list.select_first();
        } else {
            self.shown.list.filter(&self.query, styles);
        }
    }

    /// Show every row of a list just installed under an empty query, which
    /// matches in no particular style.
    fn show_all(&mut self) {
        self.refilter(&[]);
    }

    /// Whether the list shown is the one at `path` and still asks `ask`.
    fn asks(&self, path: &[String], ask: &PickerAsk) -> bool {
        self.shown.supplied && self.ask() == *ask && self.path() == path
    }

    /// Whether Enter must wait: the rows do not answer the field yet, or none
    /// came so far and more may.
    fn awaits_rows(&self) -> bool {
        self.shown.supplied
            && (!self.is_answered() || (self.shown.more && self.shown.list.matches().is_empty()))
    }

    /// Confirm for an Enter that waited, once it need not wait any longer.
    fn confirm_answered(&mut self) -> Vec<PickerEffect> {
        if !self.confirm_pending || self.awaits_rows() {
            return Vec::new();
        }
        self.confirm_pending = false;
        self.confirm()
    }
}

#[cfg(test)]
mod tests;
