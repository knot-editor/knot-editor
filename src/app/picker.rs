//! The native picker shared by the command palette, native pickers, and
//! extension pickers.
//!
//! A picker owns its query field, matching, highlighting, selection, and
//! rows. Items are matched with the shared [`knot_model::matching`] matcher
//! in the styles of the `completion.styles` setting, in tiers: label matches
//! rank above description matches, which rank above matches in an item's
//! hidden match text. Within a tier the matcher's order applies, and ties keep
//! the caller's order, as does an empty query. Events name items by their index in
//! the list the picker was created with. The picker reports the highlighted
//! item whenever it changes, so a consumer can preview it.
//!
//! A picker may show scope tabs under its field. The first tab is active
//! initially, and cycling wraps. A local row tagged with tab ids shows only
//! in those tabs, and an untagged row shows in all of them. A picker whose
//! rows are supplied reports the active tab with each query and a tab change
//! asks for new rows like a query change.
//!
//! A picker may group its rows into sections. Rows group by section in the
//! declared order (a row naming none belongs to the first section), matching
//! and ranking happen inside each section, and a section with a label shows a
//! header row the highlight skips. Supplied rows keep their order and get a
//! header wherever the section changes.

use crate::app::convert::ThemePaint as _;
use std::{cell::Cell, ops::Range, rc::Rc};

use gpui::{prelude::*, *};

use super::icons::{AppIcon, ref_definition};
use super::keys::Keystroke;
use super::{design_system, scrollbar, zoom};
use knot_model::icons::IconDefinition;
use knot_model::matching::{Matcher, Query, styles_from_names};

use super::{
    text_input::{TextInput, TextInputEvent},
    theme::{color, theme},
};

use super::design_system::list::PANEL_WIDTH;
const PANEL_MAX_HEIGHT: f32 = 420.;
const LINE_HEIGHT: f32 = 24.;
const ROW_PADDING: f32 = 4.;
/// The text size of a compact row's detail line, at 100% zoom.
const COMPACT_DETAIL_SIZE: f32 = 11.;
const PAGE_ROWS: isize = 10;

/// One row offered to a picker.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct PickerEntry {
    pub(crate) label: String,
    /// Muted text beside the label.
    pub(crate) description: Option<String>,
    /// A muted second line.
    pub(crate) detail: Option<String>,
    /// Right-aligned text, such as a keybinding.
    pub(crate) hint: Option<String>,
    /// Painted before the label.
    pub(crate) icon: Option<knot_protocol::IconRef>,
    /// Matched after the label and description but never displayed.
    pub(crate) match_text: Option<String>,
    /// Names the row to an owner that supplies the rows.
    pub(crate) id: Option<String>,
    /// The picker opens with this row highlighted.
    pub(crate) selected: bool,
    /// The tabs the row belongs to; it shows in every tab when empty.
    pub(crate) tabs: Vec<String>,
    /// The ID of the section the row belongs to; the first when absent.
    pub(crate) section: Option<String>,
    /// Painted in place of the icon.
    pub(crate) badge: Option<knot_protocol::PickerBadge>,
    /// Struck through and dimmed; accepting the row does nothing.
    pub(crate) disabled: bool,
    /// The IDs of the picker's actions the row offers, in order.
    pub(crate) actions: Vec<String>,
    /// Accepting the row opens a nested list of its own.
    pub(crate) opens: bool,
    /// Byte ranges of the label and description a supplied row highlights.
    pub(crate) label_matches: Vec<Range<usize>>,
    pub(crate) description_matches: Vec<Range<usize>>,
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
            opens: item.opens,
            ..Self::new(item.label)
        }
    }
}

impl PickerEntry {
    pub(crate) fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            ..Self::default()
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum PickerEvent {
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
    /// [`Picker::supply`] brings some or [`Picker::end_answers`] ends them.
    Pending,
    Dismissed,
    /// A picker whose rows are supplied: the query, the active tab, or a
    /// toggle changed and the owner should answer with [`Picker::supply`].
    Queried(PickerAsk),
    /// The row with the last ID of the path was accepted and opens a list:
    /// the owner should answer with [`Picker::answer_open`].
    Open(PickerOpen),
    /// ← or Esc at the top of a picker shown for a row of the picker below
    /// it: that picker should show again.
    Back,
}

/// What the owner of a picker is asked to answer.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum PickerRequest {
    /// The rows for a query, tab, and toggles of the list at `path`.
    Rows { ask: PickerAsk, path: Vec<String> },
    /// The list a row opens.
    Open(PickerOpen),
}

/// One accepting of a row that opens a list.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PickerOpen {
    /// Tells apart the times the same row was accepted.
    id: u64,
    /// The path that ends with the row's ID.
    pub(crate) path: Vec<String>,
}

/// The highlighted row's ID, `None` when nothing matches, and the path of
/// the list it is in.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct PickerHighlight {
    pub(crate) id: Option<String>,
    pub(crate) path: Vec<String>,
}

/// A list a row opens: its rows, or none when the owner supplies them per
/// query, and what the list declares.
pub(crate) struct PickerLevel {
    pub(crate) title: String,
    pub(crate) entries: Option<Vec<PickerEntry>>,
    pub(crate) tabs: Vec<PickerTab>,
    pub(crate) initial_tab: usize,
    pub(crate) sections: Vec<PickerSection>,
    pub(crate) actions: Vec<PickerAction>,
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

/// One scope tab of a picker.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PickerTab {
    pub(crate) id: String,
    pub(crate) label: String,
    /// Replaces the picker title in the empty query field while active.
    pub(crate) placeholder: Option<String>,
}

/// One section of a picker.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PickerSection {
    pub(crate) id: String,
    pub(crate) label: Option<String>,
}

/// One action a picker offers on its rows.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PickerAction {
    pub(crate) id: String,
    pub(crate) label: String,
    pub(crate) icon: Option<knot_protocol::IconRef>,
}

/// The rows of a picker while another list is shown in their place: one
/// row's actions, or the list that row opened.
struct SavedRows {
    /// The ID of the row the other list belongs to.
    item: String,
    title: Option<SharedString>,
    actions: Vec<PickerAction>,
    query: String,
    entries: Vec<PickerEntry>,
    matches: Vec<PickerMatch>,
    lines: Vec<ListLine>,
    sections: Vec<PickerSection>,
    tabs: Vec<PickerTab>,
    active_tab: usize,
    selected: usize,
    supplied: bool,
    answered: Option<PickerAsk>,
    more: bool,
    footer: Option<String>,
}

/// One line of the list: a section header or the match at that index.
#[derive(Clone, Debug, PartialEq)]
enum ListLine {
    Header(String),
    Match(usize),
}

/// What supplied rows answer: the query, the active tab's ID, and the IDs of
/// the toggles that are on, in their order.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct PickerAsk {
    pub(crate) query: String,
    pub(crate) tab: Option<String>,
    pub(crate) toggled: Vec<String>,
}

impl PickerAsk {
    #[cfg(test)]
    pub(crate) fn new(query: &str, tab: Option<&str>) -> Self {
        Self {
            query: query.to_owned(),
            tab: tab.map(str::to_owned),
            toggled: Vec::new(),
        }
    }
}

/// One answer to what a picker with supplied rows asked.
#[derive(Default)]
pub(crate) struct SuppliedRows {
    pub(crate) entries: Vec<PickerEntry>,
    /// Replace the list's sections when given.
    pub(crate) sections: Option<Vec<PickerSection>>,
    pub(crate) footer: Option<String>,
    /// Whether later answers to the same ask may replace this one, until
    /// [`Picker::end_answers`].
    pub(crate) more: bool,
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
pub(crate) struct PickerToggle {
    pub(crate) id: String,
    pub(crate) icon: knot_protocol::IconRef,
    pub(crate) tooltip: Option<String>,
    pub(crate) on: bool,
}

/// One visible row: the entry index and its highlighted byte ranges.
#[derive(Clone, Debug, PartialEq)]
struct PickerMatch {
    entry: usize,
    label: Vec<Range<usize>>,
    description: Vec<Range<usize>>,
}

pub(crate) struct Picker {
    title: Option<SharedString>,
    entries: Vec<PickerEntry>,
    matches: Vec<PickerMatch>,
    sections: Vec<PickerSection>,
    /// The list as shown: the matches with headers between sections.
    lines: Vec<ListLine>,
    tabs: Vec<PickerTab>,
    active_tab: usize,
    selected: usize,
    /// The actions rows may offer.
    actions: Vec<PickerAction>,
    /// The rows set aside while the list shows one row's actions.
    in_actions: Option<Box<SavedRows>>,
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
    under: Vec<SharedString>,
    /// The highlighted entry last reported.
    highlighted: Option<usize>,
    input: Entity<TextInput>,
    scroll: UniformListScrollHandle,
    /// Scrolls the plain column a sectioned picker shows.
    section_scroll: ScrollHandle,
    scrollbar_drag: Rc<Cell<Option<scrollbar::Drag>>>,
    matcher: Matcher,
    key_context: &'static str,
    /// Whether the owner supplies the rows for each query, shown as given,
    /// instead of the picker matching its entries.
    supplied: bool,
    /// The options beside the field, shared by every list.
    toggles: Vec<PickerToggle>,
    /// What the supplied rows answer; `None` before the first answer.
    answered: Option<PickerAsk>,
    /// Whether later answers to `answered` may replace the rows.
    more: bool,
    /// Muted text under the rows, given with the supplied rows.
    footer: Option<String>,
    /// Whether the alternate accept key settles with the query even when no
    /// row can be accepted.
    accepts_query: bool,
    /// Whether row badges end their rows instead of leading them.
    badges_at_end: bool,
    /// Enter was pressed before rows answered the field. The field is frozen
    /// and the highlighted row is confirmed once they do.
    confirm_pending: bool,
    _input_subscription: Subscription,
}

impl Picker {
    pub(crate) fn new(
        title: Option<String>,
        entries: Vec<PickerEntry>,
        key_context: &'static str,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::build(title, entries, key_context, false, cx)
    }

    /// A picker with no rows until its owner answers the query it reports.
    pub(crate) fn supplied(
        title: Option<String>,
        key_context: &'static str,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::build(title, Vec::new(), key_context, true, cx)
    }

    fn build(
        title: Option<String>,
        entries: Vec<PickerEntry>,
        key_context: &'static str,
        supplied: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| {
            TextInput::new("", cx).interface_text(design_system::list::PICKER_INPUT_SIZE)
        });
        let subscription = cx.subscribe(
            &input,
            |this: &mut Self, _input, _event: &TextInputEvent, cx| {
                let query = this.input.read(cx).text().to_string();
                if this.supplied {
                    cx.emit(PickerEvent::Queried(this.ask(cx)));
                    return;
                }
                this.refilter(&query, cx);
                this.report_highlight(cx);
                cx.notify();
            },
        );
        let mut this = Self {
            title: title.map(Into::into),
            entries,
            matches: Vec::new(),
            sections: Vec::new(),
            lines: Vec::new(),
            tabs: Vec::new(),
            active_tab: 0,
            selected: 0,
            actions: Vec::new(),
            in_actions: None,
            levels: Vec::new(),
            opening: None,
            opens: 0,
            under: Vec::new(),
            highlighted: None,
            input,
            scroll: UniformListScrollHandle::new(),
            section_scroll: ScrollHandle::new(),
            scrollbar_drag: Rc::default(),
            matcher: Matcher::new(),
            key_context,
            supplied,
            toggles: Vec::new(),
            answered: None,
            more: false,
            footer: None,
            accepts_query: false,
            badges_at_end: false,
            confirm_pending: false,
            _input_subscription: subscription,
        };
        this.update_placeholder(cx);
        this.refilter("", cx);
        if let Some(row) = this
            .matches
            .iter()
            .position(|found| this.entries[found.entry].selected)
        {
            this.selected = row;
            this.scroll_to_selected(ScrollStrategy::Center);
        }
        this.highlighted = this.selected_entry();
        this
    }

    pub(crate) fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.read(cx).focus_handle()
    }

    /// Show scope tabs with the one at `initial` active (the first when out
    /// of range). Rows are filtered by the active tab from here on.
    pub(crate) fn set_tabs(
        &mut self,
        tabs: Vec<PickerTab>,
        initial: usize,
        cx: &mut Context<Self>,
    ) {
        self.active_tab = if initial < tabs.len() { initial } else { 0 };
        self.tabs = tabs;
        self.update_placeholder(cx);
        let query = self.query(cx);
        self.refilter(&query, cx);
        self.highlighted = self.selected_entry();
        cx.notify();
    }

    /// Group the rows into `sections`, in order.
    pub(crate) fn set_sections(&mut self, sections: Vec<PickerSection>, cx: &mut Context<Self>) {
        self.sections = sections;
        let query = self.query(cx);
        self.refilter(&query, cx);
        self.highlighted = self.selected_entry();
        cx.notify();
    }

    /// Offer `actions` on the rows that list them. Such rows show a "→" hint
    /// unless they have their own.
    pub(crate) fn set_actions(&mut self, actions: Vec<PickerAction>, cx: &mut Context<Self>) {
        self.actions = actions;
        self.mark_actions();
        cx.notify();
    }

    fn mark_actions(&mut self) {
        if self.actions.is_empty() {
            return;
        }
        for entry in &mut self.entries {
            if !entry.actions.is_empty() && entry.hint.is_none() {
                entry.hint = Some("→".to_owned());
            }
        }
    }

    /// Replace the rows with the highlighted row's actions. With
    /// `only_at_end` the caret must be at the end of the query. False when
    /// the row offers none, or the list already shows actions.
    pub(crate) fn show_actions(&mut self, only_at_end: bool, cx: &mut Context<Self>) -> bool {
        if self.in_actions.is_some()
            || self.frozen()
            || (only_at_end && !self.input.read(cx).caret_at_end())
        {
            return false;
        }
        let Some(entry) = self.selected_entry() else {
            return false;
        };
        if only_at_end && self.entries[entry].opens {
            self.confirm_entry(entry, cx);
            return true;
        }
        let item = &self.entries[entry];
        let offered: Vec<PickerEntry> = item
            .actions
            .iter()
            .filter_map(|id| self.actions.iter().find(|action| &action.id == id))
            .map(|action| PickerEntry {
                id: Some(action.id.clone()),
                icon: action.icon.clone(),
                ..PickerEntry::new(action.label.clone())
            })
            .collect();
        let item_label = item.label.clone();
        let Some(id) = item.id.clone().filter(|_| !offered.is_empty()) else {
            return false;
        };
        let saved = self.set_aside(id, offered, cx);
        let placeholder = SharedString::from(item_label);
        self.in_actions = Some(Box::new(saved));
        self.input.update(cx, |input, cx| {
            input.set_text_quietly("", cx);
            input.set_placeholder(placeholder, cx);
        });
        self.refilter("", cx);
        cx.notify();
        true
    }

    /// Set the shown rows aside, leaving `entries` unsectioned and untabbed.
    fn set_aside(&mut self, item: String, entries: Vec<PickerEntry>, cx: &App) -> SavedRows {
        SavedRows {
            item,
            title: self.title.clone(),
            actions: self.actions.clone(),
            query: self.query(cx),
            entries: std::mem::replace(&mut self.entries, entries),
            matches: std::mem::take(&mut self.matches),
            lines: std::mem::take(&mut self.lines),
            sections: std::mem::take(&mut self.sections),
            tabs: std::mem::take(&mut self.tabs),
            active_tab: std::mem::take(&mut self.active_tab),
            selected: self.selected,
            supplied: std::mem::take(&mut self.supplied),
            answered: self.answered.take(),
            more: std::mem::take(&mut self.more),
            footer: self.footer.take(),
        }
    }

    /// Put set-aside rows, query, and highlight back.
    fn restore(&mut self, saved: SavedRows, cx: &mut Context<Self>) {
        self.title = saved.title;
        self.actions = saved.actions;
        self.entries = saved.entries;
        self.matches = saved.matches;
        self.lines = saved.lines;
        self.sections = saved.sections;
        self.tabs = saved.tabs;
        self.active_tab = saved.active_tab;
        self.selected = saved.selected;
        self.supplied = saved.supplied;
        self.answered = saved.answered;
        self.more = saved.more;
        self.footer = saved.footer;
        self.input
            .update(cx, |input, cx| input.set_text_quietly(saved.query, cx));
        self.update_placeholder(cx);
        self.scroll_to_selected(ScrollStrategy::Center);
        cx.notify();
    }

    /// Put the rows, query, and highlight back after the actions. False
    /// when the list does not show actions.
    pub(crate) fn leave_actions(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(saved) = self.in_actions.take() else {
            return false;
        };
        self.restore(*saved, cx);
        self.ask_unfinished(cx);
        true
    }

    /// The IDs of the rows opened to reach the list shown.
    pub(crate) fn path(&self) -> Vec<String> {
        self.levels.iter().map(|level| level.item.clone()).collect()
    }

    /// The titles of the lists from the top down to the one shown; the action
    /// list shows under the title of the list it belongs to.
    pub(crate) fn trail(&self) -> Vec<SharedString> {
        let mut trail: Vec<SharedString> = self.under.clone();
        trail.extend(
            self.levels
                .iter()
                .chain(self.in_actions.as_deref())
                .map(|level| level.title.clone().unwrap_or_default()),
        );
        if self.in_actions.is_none() && !trail.is_empty() {
            trail.push(self.title.clone().unwrap_or_default());
        }
        trail
    }

    /// The titles from the top down to the list shown.
    pub(crate) fn titles(&self) -> Vec<SharedString> {
        let trail = self.trail();
        if trail.is_empty() {
            vec![self.title.clone().unwrap_or_default()]
        } else {
            trail
        }
    }

    /// Show this picker for a row of the picker below, whose list has
    /// `titles`: it shows them in its trail, and stepping back from its top
    /// returns there.
    pub(crate) fn set_under(&mut self, titles: Vec<SharedString>) {
        self.under = titles;
    }

    /// Step back out of the action list or the level shown, as ← and Esc do,
    /// or at the top, to the picker below.
    fn go_back(&mut self, cx: &mut Context<Self>) -> bool {
        if self.leave_actions(cx) || self.pop_level(cx) {
            return true;
        }
        if self.under.is_empty() {
            return false;
        }
        cx.emit(PickerEvent::Back);
        true
    }

    /// Show the list above the current one again, with its query and
    /// highlight. False at the top level.
    pub(crate) fn pop_level(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(saved) = self.levels.pop() else {
            return false;
        };
        self.restore(saved, cx);
        self.ask_unfinished(cx);
        self.highlighted = self.selected_entry();
        cx.emit(PickerEvent::Highlighted(self.highlighted));
        true
    }

    /// Answer `open`: show `level` in place of the list, under the accepted
    /// row, or stop waiting when there is none. Ignored unless `open` is the
    /// one awaited.
    pub(crate) fn answer_open(
        &mut self,
        open: &PickerOpen,
        level: Option<PickerLevel>,
        cx: &mut Context<Self>,
    ) {
        if self.opening.as_ref() != Some(open) {
            return;
        }
        let Some(level) = level else {
            self.cancel_open(cx);
            return;
        };
        self.opening = None;
        self.open_level(open.path.last().cloned().unwrap_or_default(), level, cx);
    }

    /// Show `level` for the row `item` of the list shown.
    pub(crate) fn open_level(&mut self, item: String, level: PickerLevel, cx: &mut Context<Self>) {
        let PickerLevel {
            title,
            entries,
            tabs,
            initial_tab,
            sections,
            actions,
        } = level;
        if let Some(row) = self
            .matches
            .iter()
            .position(|found| self.entries[found.entry].id.as_deref() == Some(item.as_str()))
        {
            self.selected = row;
        }
        let supplied = entries.is_none();
        let saved = self.set_aside(item, entries.unwrap_or_default(), cx);
        self.levels.push(saved);
        self.title = Some(title.into());
        self.supplied = supplied;
        self.actions = actions;
        self.sections = sections;
        self.tabs = tabs;
        self.active_tab = if initial_tab < self.tabs.len() {
            initial_tab
        } else {
            0
        };
        self.input
            .update(cx, |input, cx| input.set_text_quietly("", cx));
        self.update_placeholder(cx);
        self.mark_actions();
        self.refilter("", cx);
        if let Some(row) = self
            .matches
            .iter()
            .position(|found| self.entries[found.entry].selected)
        {
            self.selected = row;
            self.scroll_to_selected(ScrollStrategy::Center);
        }
        if self.supplied {
            cx.emit(PickerEvent::Queried(self.ask(cx)));
        }
        self.highlighted = self.selected_entry();
        cx.emit(PickerEvent::Highlighted(self.highlighted));
        cx.notify();
    }

    /// Stop waiting for the list a row was to open.
    pub(crate) fn cancel_open(&mut self, cx: &mut Context<Self>) {
        if self.opening.take().is_some() {
            self.ask_unfinished(cx);
            cx.notify();
        }
    }

    /// Ask again for supplied rows that do not answer the field in full:
    /// answers are dropped while the list is set aside or opens a row, and a
    /// toggle may have changed meanwhile.
    fn ask_unfinished(&mut self, cx: &mut Context<Self>) {
        if self.supplied && (self.more || self.answered.as_ref() != Some(&self.ask(cx))) {
            cx.emit(PickerEvent::Queried(self.ask(cx)));
        }
    }

    /// Whether the owner supplies the rows shown.
    pub(crate) fn is_supplied(&self) -> bool {
        self.supplied
    }

    /// Whether a row was accepted to open a list not answered yet.
    pub(crate) fn is_opening(&self) -> bool {
        self.opening.is_some()
    }

    /// Whether the field is frozen until the owner answers.
    fn frozen(&self) -> bool {
        self.confirm_pending || self.opening.is_some()
    }

    /// Choose `action` on the highlighted row; false when it does not offer
    /// it.
    pub(crate) fn run_action(&mut self, action: &str, cx: &mut Context<Self>) -> bool {
        if self.in_actions.is_some() || self.frozen() {
            return false;
        }
        let Some(entry) = self.selected_entry().map(|entry| &self.entries[entry]) else {
            return false;
        };
        let Some(id) = entry
            .id
            .clone()
            .filter(|_| entry.actions.iter().any(|offered| offered == action))
        else {
            return false;
        };
        let query = self.query(cx);
        cx.emit(PickerEvent::Action(id, action.to_owned(), query));
        true
    }

    /// Settle with the query when the alternate accept key does, even with
    /// no row to accept.
    pub(crate) fn set_badges_at_end(&mut self, at_end: bool) {
        self.badges_at_end = at_end;
    }

    pub(crate) fn set_accepts_query(&mut self, accepts: bool) {
        self.accepts_query = accepts;
    }

    /// Accept the highlighted row with the alternate accept key; like Enter
    /// while the list shows actions. A picker that accepts its query settles
    /// with it instead, naming the highlighted row when the rows answer the
    /// field.
    pub(crate) fn confirm_alternate(&mut self, cx: &mut Context<Self>) {
        if self.in_actions.is_some() {
            self.confirm(cx);
            return;
        }
        if self.frozen() {
            return;
        }
        let entry = self
            .selected_entry()
            .filter(|&entry| !self.entries[entry].disabled)
            .filter(|_| !self.supplied || self.answered.as_ref() == Some(&self.ask(cx)));
        if self.accepts_query {
            cx.emit(PickerEvent::QueryAccepted(self.ask(cx), entry));
        } else if let Some(entry) = entry {
            cx.emit(PickerEvent::Alternate(entry));
        }
    }

    /// Settle on `entry`: accept the row, or choose the action.
    fn confirm_entry(&mut self, entry: usize, cx: &mut Context<Self>) {
        match &self.in_actions {
            Some(saved) => {
                let action = self.entries[entry].id.clone().unwrap_or_default();
                cx.emit(PickerEvent::Action(
                    saved.item.clone(),
                    action,
                    saved.query.clone(),
                ));
            }
            None if self.entries[entry].disabled => {}
            None if self.entries[entry].opens => {
                let mut path = self.path();
                path.extend(self.entries[entry].id.clone());
                self.opens += 1;
                let open = PickerOpen {
                    id: self.opens,
                    path,
                };
                self.opening = Some(open.clone());
                cx.emit(PickerEvent::Open(open));
            }
            None => cx.emit(PickerEvent::Confirmed(entry)),
        }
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

    /// The scroll position of the list as it is laid out.
    pub(crate) fn scroll_handle(&self) -> ScrollHandle {
        if self.sections.is_empty() {
            self.scroll.0.borrow().base_handle.clone()
        } else {
            self.section_scroll.clone()
        }
    }

    /// Scroll the selected match into view.
    fn scroll_to_selected(&self, strategy: ScrollStrategy) {
        let line = self
            .lines
            .iter()
            .position(|line| *line == ListLine::Match(self.selected))
            .unwrap_or(self.selected);
        self.scroll.scroll_to_item(line, strategy);
        self.section_scroll.scroll_to_item(line);
    }

    /// The shown lines, headers as `# label`.
    #[cfg(test)]
    pub(crate) fn shown_lines(&self) -> Vec<String> {
        self.lines
            .iter()
            .map(|line| match line {
                ListLine::Header(label) => format!("# {label}"),
                ListLine::Match(index) => self.entries[self.matches[*index].entry].label.clone(),
            })
            .collect()
    }

    #[cfg(test)]
    pub(crate) fn footer(&self) -> Option<&str> {
        self.footer.as_deref()
    }

    /// Show the active tab's placeholder in the query field, or the title.
    fn update_placeholder(&mut self, cx: &mut Context<Self>) {
        let placeholder = self
            .tabs
            .get(self.active_tab)
            .and_then(|tab| tab.placeholder.clone().map(SharedString::from))
            .or_else(|| self.title.clone())
            .unwrap_or_default();
        self.input
            .update(cx, |input, cx| input.set_placeholder(placeholder, cx));
    }

    #[cfg(test)]
    pub(crate) fn placeholder(&self, cx: &App) -> String {
        self.input.read(cx).placeholder().to_string()
    }

    /// Whether → at the caret would show the highlighted row's actions.
    pub(crate) fn right_shows_actions(&self, cx: &App) -> bool {
        self.in_actions.is_none()
            && !self.frozen()
            && self.input.read(cx).caret_at_end()
            && self.selected_entry().is_some_and(|entry| {
                !self.entries[entry].actions.is_empty() || self.entries[entry].opens
            })
    }

    /// The active tab's ID, when the picker has tabs.
    pub(crate) fn active_tab_id(&self) -> Option<String> {
        self.tabs.get(self.active_tab).map(|tab| tab.id.clone())
    }

    /// Make the tab `delta` places from the active one active, wrapping.
    /// False when the picker has fewer than two tabs.
    pub(crate) fn cycle_tab(&mut self, delta: isize, cx: &mut Context<Self>) -> bool {
        let count = self.tabs.len();
        if count < 2 {
            return false;
        }
        if !self.frozen() {
            let next = (self.active_tab as isize + delta).rem_euclid(count as isize);
            self.select_tab(next as usize, cx);
        }
        true
    }

    fn select_tab(&mut self, tab: usize, cx: &mut Context<Self>) {
        if tab >= self.tabs.len() || tab == self.active_tab || self.frozen() {
            return;
        }
        self.active_tab = tab;
        self.update_placeholder(cx);
        let query = self.query(cx);
        if self.supplied {
            self.select_first();
            cx.emit(PickerEvent::Queried(self.ask(cx)));
        } else {
            self.refilter(&query, cx);
            self.report_highlight(cx);
        }
        cx.notify();
    }

    /// The entry index of the selected row.
    pub(crate) fn selected_entry(&self) -> Option<usize> {
        self.matches.get(self.selected).map(|found| found.entry)
    }

    /// Entry indices of the visible rows, best first.
    #[cfg(test)]
    pub(crate) fn visible_entries(&self) -> Vec<usize> {
        self.matches.iter().map(|found| found.entry).collect()
    }

    /// Labels of the visible rows, best first.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn visible_labels(&self) -> Vec<String> {
        self.matches
            .iter()
            .map(|found| self.entries[found.entry].label.clone())
            .collect()
    }

    pub(crate) fn entry(&self, index: usize) -> &PickerEntry {
        &self.entries[index]
    }

    /// Replace the field's text and filter the rows by it.
    pub(crate) fn set_query(&mut self, query: &str, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| input.set_text(query, cx));
        self.refilter(query, cx);
        self.report_highlight(cx);
        cx.notify();
    }

    fn report_highlight(&mut self, cx: &mut Context<Self>) {
        if self.in_actions.is_some() {
            return;
        }
        let highlighted = self.selected_entry();
        if highlighted != self.highlighted {
            self.highlighted = highlighted;
            cx.emit(PickerEvent::Highlighted(highlighted));
        }
    }

    /// The title, which names the kind of picker.
    pub(crate) fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    /// Select the whole query, so typing replaces it.
    pub(crate) fn select_query(&mut self, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| {
            input.select_all();
            cx.notify();
        });
    }

    /// The query of the top-level list: the one set aside while the picker
    /// shows a row's actions or a nested list.
    pub(crate) fn rows_query(&self, cx: &App) -> String {
        if let Some(root) = self.levels.first() {
            return root.query.clone();
        }
        match &self.in_actions {
            Some(saved) => saved.query.clone(),
            None => self.query(cx),
        }
    }

    /// The current query.
    pub(crate) fn query(&self, cx: &App) -> String {
        self.input.read(cx).text().to_string()
    }

    /// What supplied rows must answer now.
    pub(crate) fn ask(&self, cx: &App) -> PickerAsk {
        PickerAsk {
            query: self.query(cx),
            tab: self.active_tab_id(),
            toggled: self
                .toggles
                .iter()
                .filter(|toggle| toggle.on)
                .map(|toggle| toggle.id.clone())
                .collect(),
        }
    }

    /// Show `toggles` beside the field.
    pub(crate) fn set_toggles(&mut self, toggles: Vec<PickerToggle>, cx: &mut Context<Self>) {
        self.toggles = toggles;
        cx.notify();
    }

    /// Turn the toggle with ID `id` on or off and ask for the rows again;
    /// false when there is no such toggle or the field is frozen.
    pub(crate) fn flip_toggle(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        if self.frozen() || self.in_actions.is_some() {
            return false;
        }
        let Some(toggle) = self.toggles.iter_mut().find(|toggle| toggle.id == id) else {
            return false;
        };
        toggle.on = !toggle.on;
        if self.supplied {
            self.select_first();
            cx.emit(PickerEvent::Queried(self.ask(cx)));
        }
        cx.notify();
        true
    }

    /// Whether the list shown is the one at `path` and still asks `ask`.
    fn asks(&self, path: &[String], ask: &PickerAsk, cx: &App) -> bool {
        self.supplied
            && self.ask(cx) == *ask
            && self
                .levels
                .iter()
                .map(|level| level.item.as_str())
                .eq(path.iter().map(String::as_str))
    }

    /// Show `rows` in the given order as the answer to `ask`, unless the
    /// field, the active tab, or a toggle has changed since. A later answer to
    /// the same ask keeps the highlighted row, found by its ID, and the scroll
    /// position. Otherwise the first row is highlighted, and reported even
    /// when the index stays, because it may now name another row. False when
    /// the rows no longer answer.
    pub(crate) fn supply(
        &mut self,
        path: &[String],
        ask: &PickerAsk,
        rows: SuppliedRows,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.asks(path, ask, cx) {
            return false;
        }
        let SuppliedRows {
            entries,
            sections,
            footer,
            more,
        } = rows;
        let kept = self
            .selected_entry()
            .filter(|_| self.answered.as_ref() == Some(ask))
            .and_then(|entry| self.entries[entry].id.clone())
            .and_then(|id| {
                entries
                    .iter()
                    .position(|entry| entry.id.as_ref() == Some(&id))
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
        self.footer = footer;
        self.mark_actions();
        self.answered = Some(ask.clone());
        self.more = more;
        self.rebuild_lines();
        match kept {
            Some(row) => self.selected = row,
            None => self.select_first(),
        }
        self.highlighted = self.selected_entry();
        if kept.is_none() {
            cx.emit(PickerEvent::Highlighted(self.highlighted));
        }
        cx.notify();
        self.confirm_answered(cx);
        true
    }

    /// No later answer to `ask` follows for the list at `path`: the rows shown
    /// are its last.
    pub(crate) fn end_answers(&mut self, path: &[String], ask: &PickerAsk, cx: &mut Context<Self>) {
        if self.asks(path, ask, cx) && self.answered.as_ref() == Some(ask) {
            self.more = false;
            self.confirm_answered(cx);
        }
    }

    /// Whether Enter must wait: the rows do not answer the field yet, or none
    /// came so far and more may.
    fn awaits_rows(&self, cx: &App) -> bool {
        self.supplied
            && (self.answered.as_ref() != Some(&self.ask(cx))
                || (self.more && self.matches.is_empty()))
    }

    #[cfg(test)]
    pub(crate) fn awaits_first_answer(&self, cx: &App) -> bool {
        self.answered.as_ref() != Some(&self.ask(cx))
    }

    /// Confirm for an Enter that waited, once it need not wait any longer.
    fn confirm_answered(&mut self, cx: &mut Context<Self>) {
        if self.confirm_pending && !self.awaits_rows(cx) {
            self.confirm_pending = false;
            self.confirm(cx);
        }
    }

    /// Highlight the first row and scroll to it.
    fn select_first(&mut self) {
        self.selected = 0;
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        self.section_scroll.scroll_to_item(0);
    }

    /// Make the tab with ID `id` active for the rows just supplied, which
    /// already answer it, so nothing is asked again. Nothing changes for an
    /// ID that names no tab.
    pub(crate) fn show_tab(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.iter().position(|tab| tab.id == id) else {
            return;
        };
        if tab == self.active_tab {
            return;
        }
        self.active_tab = tab;
        self.update_placeholder(cx);
        self.answered = Some(self.ask(cx));
        cx.notify();
    }

    fn refilter(&mut self, query: &str, cx: &App) {
        self.select_first();
        if self.supplied {
            return;
        }
        self.filter(query, cx);
        if self.sections.len() > 1 {
            // A stable sort keeps each section's own order.
            let order: Vec<usize> = self
                .matches
                .iter()
                .map(|found| self.section_of(&self.entries[found.entry]))
                .collect();
            let mut indexed: Vec<_> = order.into_iter().zip(self.matches.drain(..)).collect();
            indexed.sort_by_key(|(section, _)| *section);
            self.matches = indexed.into_iter().map(|(_, found)| found).collect();
        }
        self.rebuild_lines();
    }

    /// Match the entries in the active tab against `query`.
    fn filter(&mut self, query: &str, cx: &App) {
        let tab = self.active_tab_id();
        let in_tab = |item: &PickerEntry| {
            item.tabs.is_empty() || tab.as_ref().is_none_or(|tab| item.tabs.contains(tab))
        };
        if query.trim().is_empty() {
            self.matches = (0..self.entries.len())
                .filter(|entry| in_tab(&self.entries[*entry]))
                .map(|entry| PickerMatch {
                    entry,
                    label: Vec::new(),
                    description: Vec::new(),
                })
                .collect();
            return;
        }
        let styles = styles_from_names(&crate::app::settings::strings(
            crate::app::settings::COMPLETION_STYLES,
            cx,
        ));
        let query = Query::new(query, &styles);
        let mut scored = Vec::new();
        for (entry, item) in self.entries.iter().enumerate() {
            if !in_tab(item) {
                continue;
            }
            let fields = [
                Some(item.label.as_str()),
                item.description.as_deref(),
                item.match_text.as_deref(),
            ];
            let found = fields
                .iter()
                .enumerate()
                .find_map(|(tier, text)| Some((tier, self.matcher.find(&query, (*text)?)?)));
            if let Some((tier, found)) = found {
                let mut row = PickerMatch {
                    entry,
                    label: Vec::new(),
                    description: Vec::new(),
                };
                match tier {
                    0 => row.label = found.ranges,
                    1 => row.description = found.ranges,
                    _ => {}
                }
                scored.push((tier, found.style, std::cmp::Reverse(found.score), row));
            }
        }
        // A stable sort keeps the caller's order among equal scores.
        scored.sort_by_key(|(tier, style, score, _)| (*tier, *style, *score));
        self.matches = scored.into_iter().map(|(.., row)| row).collect();
    }

    pub(crate) fn move_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        let count = self.matches.len();
        self.selected = if count == 0 {
            0
        } else if delta.abs() == 1 {
            // Single steps wrap around; page jumps stop at the ends.
            (self.selected as isize + delta).rem_euclid(count as isize) as usize
        } else {
            self.selected
                .saturating_add_signed(delta)
                .min(count.saturating_sub(1))
        };
        self.scroll_to_selected(ScrollStrategy::Center);
        self.report_highlight(cx);
        cx.notify();
    }

    pub(crate) fn confirm(&mut self, cx: &mut Context<Self>) {
        if self.opening.is_some() {
            return;
        }
        if self.awaits_rows(cx) {
            if !std::mem::replace(&mut self.confirm_pending, true) {
                cx.emit(PickerEvent::Pending);
            }
            return;
        }
        if let Some(entry) = self.selected_entry() {
            self.confirm_entry(entry, cx);
        } else if self.accepts_query && self.in_actions.is_none() && !self.query(cx).is_empty() {
            cx.emit(PickerEvent::QueryAccepted(self.ask(cx), None));
        }
    }

    /// Handle a key the keymap left unclaimed, the query field first; false
    /// when the picker ignores it.
    pub(crate) fn key_down(&mut self, keystroke: &Keystroke, cx: &mut Context<Self>) -> bool {
        if self.frozen() {
            if keystroke.key.eq_ignore_ascii_case("escape") {
                cx.emit(PickerEvent::Dismissed);
            }
            return true;
        }
        let key = keystroke.key.to_lowercase();
        if (key == "escape" || (key == "left" && self.query(cx).is_empty())) && self.go_back(cx) {
            return true;
        }
        if self
            .input
            .update(cx, |input, cx| input.key_down(keystroke, cx))
        {
            return true;
        }
        match key.as_str() {
            "escape" => cx.emit(PickerEvent::Dismissed),
            "enter" => self.confirm(cx),
            "up" => self.move_selection(-1, cx),
            "down" => self.move_selection(1, cx),
            "pageup" => self.move_selection(-PAGE_ROWS, cx),
            "pagedown" => self.move_selection(PAGE_ROWS, cx),
            _ => return false,
        }
        true
    }

    /// Type `text` into the query.
    pub(crate) fn insert_text(&mut self, text: &str, cx: &mut Context<Self>) {
        if self.frozen() {
            return;
        }
        self.input
            .update(cx, |input, cx| input.insert_text(None, text, cx));
    }

    #[cfg(test)]
    fn highlights(&self, entry: usize) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
        self.matches
            .iter()
            .find(|found| found.entry == entry)
            .map(|found| (found.label.clone(), found.description.clone()))
            .unwrap_or_default()
    }
}

impl EventEmitter<PickerEvent> for Picker {}

impl Focusable for Picker {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.read(cx).focus_handle()
    }
}

pub(crate) fn highlighted(text: String, ranges: &[Range<usize>], color: Hsla) -> StyledText {
    let style = HighlightStyle {
        color: Some(color),
        font_weight: Some(FontWeight::BOLD),
        ..HighlightStyle::default()
    };
    StyledText::new(text).with_highlights(ranges.iter().map(|range| (range.clone(), style)))
}

/// `text` struck through, for a row that cannot be accepted.
fn struck_through(text: String) -> StyledText {
    let length = text.len();
    let style = HighlightStyle {
        strikethrough: Some(gpui::StrikethroughStyle {
            thickness: px(1.),
            color: None,
        }),
        ..HighlightStyle::default()
    };
    StyledText::new(text).with_highlights([(0..length, style)])
}

/// The height of a row, with a second line when `two_lines`.
/// A toggle beside the field: its icon, tinted while on.
fn picker_toggle(toggle: &PickerToggle, entity: &Entity<Picker>, cx: &App) -> AnyElement {
    let theme = theme(cx);
    let selector = format!("picker-toggle-{}", toggle.id);
    let hover = theme.paint_color(color::BUTTON_HOVER_BACKGROUND);
    let id = toggle.id.clone();
    let entity = entity.clone();
    div()
        .id(SharedString::from(selector.clone()))
        .debug_selector(move || selector.clone())
        .flex()
        .items_center()
        .justify_center()
        .p(zoom::rems(design_system::space::XXS))
        .rounded(zoom::rems(design_system::radius::SM))
        .cursor_pointer()
        .when(toggle.on, |element| {
            element.bg(theme.paint_color(color::LIST_SELECTED_BACKGROUND))
        })
        .hover(move |style| style.bg(hover))
        .when_some(toggle.tooltip.clone(), |element, tooltip| {
            let tooltip = SharedString::from(tooltip);
            element.tooltip(crate::app::tooltip::tooltip(tooltip))
        })
        .on_click(move |_, _, cx| {
            entity.update(cx, |picker, cx| {
                picker.flip_toggle(&id, cx);
            });
        })
        .child(AppIcon::new(ref_definition(&toggle.icon, false, cx)))
        .into_any_element()
}

pub(crate) fn row_height(two_lines: bool, zoom: f32) -> f32 {
    (LINE_HEIGHT * if two_lines { 2. } else { 1. } + ROW_PADDING) * zoom
}

/// What one picker row shows, with the byte ranges of its label and
/// description to highlight as matched.
pub(crate) struct PickerRowContent<'a> {
    pub(crate) entry: &'a PickerEntry,
    pub(crate) label_matches: &'a [Range<usize>],
    pub(crate) description_matches: &'a [Range<usize>],
    /// Rows without a badge keep its slot empty, so labels line up.
    pub(crate) badge_slot: bool,
    /// Whether a badge ends the row instead of leading it.
    pub(crate) badge_at_end: bool,
    /// Tighter spacing for a list set in small text; the caller sets the
    /// text size and the row height.
    pub(crate) compact: bool,
}

/// One row of a list of picker rows, painted the same wherever one shows:
/// icon, label, description, right-aligned hint, and a detail line. `index`
/// names the row's element and its test selectors `picker-row-N` and
/// `picker-icon-N`.
pub(crate) fn picker_row(
    content: PickerRowContent<'_>,
    index: usize,
    selected: bool,
    row_height: f32,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Div {
    let PickerRowContent {
        entry,
        label_matches,
        description_matches,
        badge_slot,
        badge_at_end,
        compact,
    } = content;
    let theme = theme(cx);
    let muted = theme.paint_color(color::TEXT_MUTED);
    let matched = theme.paint_color(color::LIST_MATCH_FOREGROUND);
    let mut badge_pill = entry.badge.as_ref().map(|badge| {
        let tint = theme.paint_color(&badge.color);
        div()
            .debug_selector(move || format!("picker-badge-{index}"))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .h(zoom::rems(design_system::pill::HEIGHT))
            .w(zoom::rems(design_system::pill::WIDTH))
            .rounded_full()
            .text_size(zoom::rems(design_system::pill::TEXT_SIZE))
            .font_weight(design_system::pill::WEIGHT)
            .bg(tint.opacity(design_system::opacity::TINT))
            .text_color(tint)
            .child(SharedString::from(badge.text.clone()))
    });
    let line = div()
        .flex()
        .flex_row()
        .items_center()
        .when(compact, |line| {
            line.gap(zoom::rems(design_system::space::MD))
        })
        .when(!compact, |line| {
            line.gap(zoom::rems(design_system::space::XXL))
        })
        .when(!badge_at_end, |line| {
            line.when_some(badge_pill.take(), |line, pill| line.child(pill))
        })
        .when(
            badge_slot && !badge_at_end && entry.badge.is_none() && entry.icon.is_none(),
            |line| {
                line.child(
                    div()
                        .flex_shrink_0()
                        .w(zoom::rems(design_system::pill::WIDTH)),
                )
            },
        )
        .when_some(entry.icon.as_ref(), |line, icon| {
            line.child(
                div()
                    .debug_selector(move || format!("picker-icon-{index}"))
                    .child(AppIcon::new(ref_definition(icon, false, cx))),
            )
        })
        .child(
            div()
                .flex_shrink_0()
                .when(entry.disabled, |label| label.text_color(muted))
                .child(if entry.disabled {
                    struck_through(entry.label.clone())
                } else {
                    highlighted(entry.label.clone(), label_matches, matched)
                }),
        )
        .when_some(entry.description.clone(), |line, description| {
            // A file's folder sits at the row's end so the names line up; a
            // command's description follows its title.
            line.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .when(entry.icon.is_some(), |column| column.justify_end())
                    .child(
                        div()
                            .truncate()
                            .text_size(zoom::rems(design_system::text::SMALL))
                            .text_color(muted)
                            .child(highlighted(description, description_matches, matched)),
                    ),
            )
        })
        .when(entry.description.is_none(), |line| {
            line.child(div().flex_1())
        })
        .when_some(badge_pill.take(), |line, pill| line.child(pill))
        .when_some(entry.hint.clone(), |line, hint| {
            line.child(
                div()
                    .flex_shrink_0()
                    .text_size(zoom::rems(design_system::text::SMALL))
                    .text_color(muted)
                    .child(hint),
            )
        })
        .when(entry.opens, |line| {
            line.child(div().flex_shrink_0().text_color(muted).child("›"))
        });
    div()
        .h(px(row_height))
        .px(zoom::rems(if compact {
            design_system::list::COMPACT_INSET
        } else {
            design_system::list::PICKER_INSET
        }))
        .child(
            div()
                .id(("picker-row", index))
                .debug_selector(move || format!("picker-row-{index}"))
                .size_full()
                .when(compact, |row| row.px(zoom::rems(design_system::space::MD)))
                .when(!compact, |row| row.px(zoom::rems(design_system::space::MD)))
                .rounded(zoom::rems(if compact {
                    design_system::radius::SM
                } else {
                    design_system::radius::MD
                }))
                .flex()
                .flex_col()
                .justify_center()
                .overflow_hidden()
                .when(selected, |row| {
                    row.bg(theme.paint_color(color::LIST_SELECTED_BACKGROUND))
                        .text_color(theme.paint_color(color::LIST_SELECTED_FOREGROUND))
                })
                .when(!selected, |row| {
                    row.hover(|style| style.bg(theme.paint_color(color::LIST_HOVER_BACKGROUND)))
                })
                .child(line)
                .when_some(entry.detail.clone(), |row, detail| {
                    row.child(
                        div()
                            .truncate()
                            .when(compact, |line| {
                                line.text_size(zoom::rems(COMPACT_DETAIL_SIZE))
                            })
                            .when(!compact, |line| {
                                line.text_size(zoom::rems(design_system::text::SMALL))
                            })
                            .text_color(muted)
                            .child(detail),
                    )
                })
                .on_click(on_click),
        )
}

/// A section header: the label in small capitals, under a rule and some air
/// unless it opens the list.
fn picker_header(label: String, line: usize, cx: &App) -> Div {
    let theme = theme(cx);
    let muted = theme.paint_color(color::TEXT_MUTED);
    div()
        .debug_selector(move || format!("picker-header-{line}"))
        .px(zoom::rems(design_system::list::PICKER_INSET))
        .when(line > 0, |header| {
            header.pt(zoom::rems(design_system::list::PICKER_HEADER_SPACE_ABOVE))
        })
        .child(
            div()
                .px(zoom::rems(design_system::space::MD))
                .pt(zoom::rems(if line > 0 {
                    design_system::list::PICKER_HEADER_RULE_SPACE
                } else {
                    design_system::list::PICKER_HEADER_PADDING
                }))
                .pb(zoom::rems(design_system::list::PICKER_HEADER_PADDING))
                .when(line > 0, |header| {
                    header
                        .border_t_1()
                        .border_color(muted.opacity(design_system::opacity::FAINT))
                })
                .text_size(zoom::rems(design_system::list::PICKER_HEADER_SIZE))
                .font_weight(design_system::weight::STRONG)
                .text_color(muted)
                .child(SharedString::from(label.to_uppercase())),
        )
}

impl Picker {
    /// One line of the list: a section header or a row.
    fn line_element(
        &self,
        line: usize,
        row_height: f32,
        badge_slot: bool,
        entity: &Entity<Self>,
        cx: &App,
    ) -> Div {
        let index = match &self.lines[line] {
            ListLine::Header(label) => {
                return picker_header(label.clone(), line, cx);
            }
            ListLine::Match(index) => *index,
        };
        let found = &self.matches[index];
        let confirmed = found.entry;
        let entity = entity.clone();
        picker_row(
            PickerRowContent {
                entry: &self.entries[found.entry],
                label_matches: &found.label,
                description_matches: &found.description,
                badge_slot,
                badge_at_end: self.badges_at_end,
                compact: false,
            },
            index,
            index == self.selected,
            row_height,
            move |_, _, cx| {
                entity.update(cx, |picker, cx| picker.confirm_entry(confirmed, cx));
            },
            cx,
        )
    }

    /// The strip of scope tabs, each clickable.
    fn render_tabs(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx);
        let entity = cx.entity();
        div()
            .px(zoom::rems(design_system::list::PICKER_INSET))
            .py(zoom::rems(design_system::space::XS))
            .flex()
            .flex_row()
            .gap(zoom::rems(design_system::space::XS))
            .border_b_1()
            .border_color(theme.paint_color(color::BORDER))
            .children(self.tabs.iter().enumerate().map(|(index, tab)| {
                let active = index == self.active_tab;
                let entity = entity.clone();
                div()
                    .id(("picker-tab", index))
                    .debug_selector(move || format!("picker-tab-{index}"))
                    .px(zoom::rems(design_system::space::MD))
                    .rounded(zoom::rems(design_system::radius::MD))
                    .text_size(zoom::rems(design_system::text::SMALL))
                    .when(active, |chip| {
                        chip.bg(theme.paint_color(color::LIST_SELECTED_BACKGROUND))
                            .text_color(theme.paint_color(color::LIST_SELECTED_FOREGROUND))
                    })
                    .when(!active, |chip| {
                        chip.text_color(theme.paint_color(color::TEXT_MUTED))
                            .hover(|style| {
                                style.bg(theme.paint_color(color::LIST_HOVER_BACKGROUND))
                            })
                    })
                    .child(tab.label.clone())
                    .on_click(move |_, _, cx| {
                        entity.update(cx, |picker, cx| picker.select_tab(index, cx));
                    })
            }))
    }
}

impl Render for Picker {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let entity = cx.entity();
        let back_entity = entity.clone();
        let toggle_entity = entity.clone();
        let has_detail = self.entries.iter().any(|entry| entry.detail.is_some());
        let zoom = crate::app::zoom::factor(cx);
        let row_height = row_height(has_detail, zoom);
        let rows = self.matches.len();
        let badge_slot = self.entries.iter().any(|entry| entry.badge.is_some());
        let content_height = self.lines.len() as f32 * row_height;
        let max_height = PANEL_MAX_HEIGHT * zoom;
        let list_height = content_height.min(max_height);
        // Section headers are about as tall as rows.
        let scrollbar_padding = zoom::rems(if content_height > max_height {
            scrollbar::LIST_PADDING
        } else {
            0.
        });
        let nested = !self.under.is_empty() || !self.levels.is_empty() || self.in_actions.is_some();
        let trail = self
            .trail()
            .iter()
            .map(|title| title.as_ref())
            .collect::<Vec<_>>()
            .join(" › ");
        let list = if self.sections.is_empty() {
            uniform_list("picker-rows", self.lines.len(), move |range, _, cx| {
                let picker = entity.read(cx);
                range
                    .map(|line| picker.line_element(line, row_height, badge_slot, &entity, cx))
                    .collect()
            })
            .track_scroll(&self.scroll)
            .h(px(list_height))
            .pr(scrollbar_padding)
            .into_any_element()
        } else {
            // Headers differ in height from rows, so a sectioned picker lays
            // its lines out in a plain column; it holds few rows.
            div()
                .id("picker-rows")
                .max_h(px(max_height))
                .pr(scrollbar_padding)
                .overflow_y_scroll()
                .track_scroll(&self.section_scroll)
                .children(
                    (0..self.lines.len())
                        .map(|line| self.line_element(line, row_height, badge_slot, &entity, cx)),
                )
                .into_any_element()
        };
        let list = scrollbar::over_list(list, self.scroll_handle(), self.scrollbar_drag.clone());

        div()
            .id("picker")
            .debug_selector(|| "picker-panel".to_owned())
            .w(px(PANEL_WIDTH * zoom))
            .flex()
            .flex_col()
            .rounded(zoom::rems(design_system::radius::LG))
            .border_1()
            .border_color(theme(cx).paint_color(color::POPOVER_BORDER))
            .bg(theme(cx).paint_color(color::POPOVER_BACKGROUND))
            .text_color(theme(cx).paint_color(color::TEXT))
            .shadow_lg()
            .text_size(zoom::rems(design_system::list::TEXT_SIZE))
            .key_context(self.key_context)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .px(zoom::rems(design_system::space::XXL))
                    .py(zoom::rems(design_system::space::XL))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(zoom::rems(design_system::space::MD))
                    .border_b_1()
                    .border_color(theme(cx).paint_color(color::BORDER))
                    .child(if nested {
                        let entity = back_entity;
                        div()
                            .id("picker-back")
                            .debug_selector(|| "picker-back".to_owned())
                            .cursor_pointer()
                            .rounded(zoom::rems(design_system::radius::MD))
                            .hover(|style| {
                                style.bg(theme(cx).paint_color(color::LIST_HOVER_BACKGROUND))
                            })
                            .child(
                                AppIcon::new(IconDefinition::lucide("chevron-left"))
                                    .tinted(Some(color::TEXT_MUTED.to_owned())),
                            )
                            .on_click(move |_, _, cx| {
                                entity.update(cx, |picker, cx| {
                                    picker.go_back(cx);
                                });
                            })
                            .into_any_element()
                    } else {
                        div()
                            .debug_selector(|| "picker-search-icon".to_owned())
                            .child(
                                AppIcon::new(IconDefinition::lucide("search"))
                                    .tinted(Some(color::TEXT_MUTED.to_owned())),
                            )
                            .into_any_element()
                    })
                    .child(div().flex_1().child(self.input.clone()))
                    .children(
                        self.toggles
                            .iter()
                            .map(|toggle| picker_toggle(toggle, &toggle_entity, cx)),
                    ),
            )
            .when(nested, |panel| {
                panel.child(
                    div()
                        .debug_selector(|| "picker-trail".to_owned())
                        .px(zoom::rems(design_system::space::XXL))
                        .py(zoom::rems(design_system::space::XS))
                        .flex()
                        .flex_row()
                        .justify_between()
                        .text_size(zoom::rems(design_system::text::SMALL))
                        .text_color(theme(cx).paint_color(color::TEXT_MUTED))
                        .border_b_1()
                        .border_color(theme(cx).paint_color(color::BORDER))
                        .child(trail)
                        .child("← back"),
                )
            })
            .when(self.tabs.len() > 1, |panel| {
                panel.child(self.render_tabs(cx))
            })
            .when(rows == 0, |panel| {
                panel.child(
                    div()
                        .px(zoom::rems(design_system::space::XL))
                        .py(zoom::rems(design_system::space::MD))
                        .text_color(theme(cx).paint_color(color::TEXT_MUTED))
                        .child("No matching items"),
                )
            })
            .when(rows > 0, |panel| {
                panel.child(
                    div()
                        .py(zoom::rems(design_system::list::PICKER_INSET))
                        .child(list),
                )
            })
            .when_some(self.footer.clone(), |panel, footer| {
                panel.child(
                    div()
                        .debug_selector(|| "picker-footer".to_owned())
                        .px(zoom::rems(design_system::space::XXL))
                        .py(zoom::rems(design_system::space::XS))
                        .text_size(zoom::rems(design_system::text::SMALL))
                        .text_color(theme(cx).paint_color(color::TEXT_MUTED))
                        .border_t_1()
                        .border_color(theme(cx).paint_color(color::BORDER))
                        .child(footer),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use crate::app::keys::Keystroke;
    use gpui::{AppContext as _, Context, Entity, TestAppContext};

    use super::{
        Picker, PickerAction, PickerAsk, PickerEntry, PickerEvent, PickerLevel, PickerOpen,
        PickerSection, PickerTab, PickerToggle, SuppliedRows,
    };

    fn entry(label: &str, description: Option<&str>) -> PickerEntry {
        PickerEntry {
            description: description.map(str::to_owned),
            ..PickerEntry::new(label)
        }
    }

    fn picker(entries: Vec<PickerEntry>, cx: &mut TestAppContext) -> Entity<Picker> {
        cx.new(|cx| Picker::new(Some("Pick".into()), entries, "picker", cx))
    }

    fn labels(picker: &Picker) -> Vec<&str> {
        picker
            .visible_entries()
            .into_iter()
            .map(|entry| picker.entries[entry].label.as_str())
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

    #[gpui::test]
    fn ranks_the_expected_command_first(cx: &mut TestAppContext) {
        let picker = picker(
            COMMANDS.iter().map(|label| entry(label, None)).collect(),
            cx,
        );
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
            picker.update(cx, |picker, cx| {
                picker.set_query(query, cx);
                assert_eq!(labels(picker).first(), Some(&expected), "query {query:?}");
            });
        }
    }

    #[gpui::test]
    fn the_completion_styles_setting_selects_how_rows_match(cx: &mut TestAppContext) {
        let picker = picker(
            ["set", "xset", "reset", "toggle word"]
                .iter()
                .map(|label| entry(label, None))
                .collect(),
            cx,
        );
        let query = |query: &str, styles: serde_json::Value, cx: &mut TestAppContext| {
            cx.update(|cx| {
                cx.default_global::<crate::app::settings::ApplicationSettings>()
                    .0
                    .set(
                        crate::app::settings::COMPLETION_STYLES,
                        styles,
                        Default::default(),
                    )
                    .unwrap();
            });
            picker.update(cx, |picker, cx| {
                picker.set_query(query, cx);
                labels(picker)
                    .into_iter()
                    .map(str::to_string)
                    .collect::<Vec<_>>()
            })
        };
        assert_eq!(query("set", serde_json::json!(["prefix"]), cx), ["set"]);
        assert_eq!(
            query("set", serde_json::json!(["substring"]), cx),
            ["set", "xset", "reset"]
        );
        assert_eq!(
            query("word tog", serde_json::json!(["orderless"]), cx),
            ["toggle word"]
        );
        assert_eq!(
            query("set", serde_json::json!(["prefix", "substring"]), cx),
            ["set", "xset", "reset"]
        );
    }

    #[gpui::test]
    fn ranks_paths_by_their_file_name(cx: &mut TestAppContext) {
        let paths = [
            "src/app/product/commands.rs",
            "src/app/commands/catalog.rs",
            "src/app/command_palette.rs",
            "docs/architecture/commands.md",
        ];
        let picker = picker(paths.iter().map(|path| entry(path, None)).collect(), cx);
        picker.update(cx, |picker, cx| {
            picker.set_query("catalog", cx);
            assert_eq!(labels(picker), ["src/app/commands/catalog.rs"]);
            picker.set_query("cmdpal", cx);
            assert_eq!(labels(picker).first(), Some(&"src/app/command_palette.rs"));
        });
    }

    #[gpui::test]
    fn empty_query_and_ties_keep_the_callers_order(cx: &mut TestAppContext) {
        let picker = picker(
            vec![
                entry("beta", None),
                entry("alpha", None),
                entry("alpha", None),
            ],
            cx,
        );
        picker.update(cx, |picker, cx| {
            assert_eq!(picker.visible_entries(), [0, 1, 2]);
            picker.set_query("alpha", cx);
            assert_eq!(picker.visible_entries(), [1, 2]);
            picker.set_query("   ", cx);
            assert_eq!(picker.visible_entries(), [0, 1, 2]);
        });
    }

    #[gpui::test]
    fn label_matches_rank_above_description_and_hidden_text(cx: &mut TestAppContext) {
        let hidden = PickerEntry {
            match_text: Some("files.recent".into()),
            ..PickerEntry::new("Open Recent")
        };
        let picker = picker(
            vec![
                hidden,
                entry("Projects", Some("recent folders")),
                entry("Recent Files", None),
            ],
            cx,
        );
        picker.update(cx, |picker, cx| {
            picker.set_query("recent", cx);
            // Label matches rank above the description match, and the prefix
            // match leads the other label match.
            assert_eq!(labels(picker), ["Recent Files", "Open Recent", "Projects"]);
            picker.set_query("files.rec", cx);
            assert_eq!(labels(picker), ["Open Recent"]);
            assert_eq!(picker.highlights(0), (Vec::new(), Vec::new()));
        });
    }

    #[gpui::test]
    #[allow(clippy::single_range_in_vec_init)]
    fn highlights_cover_matched_bytes_in_multibyte_text(cx: &mut TestAppContext) {
        let picker = picker(vec![entry("Café crème", Some("naïve 日本語"))], cx);
        picker.update(cx, |picker, cx| {
            picker.set_query("cafe", cx);
            assert_eq!(picker.highlights(0).0, [0..5]);
            picker.set_query("cre", cx);
            assert_eq!(picker.highlights(0).0, [6..10]);
            picker.set_query("日本", cx);
            let (label, description) = picker.highlights(0);
            assert!(label.is_empty());
            assert_eq!(description, [7..13]);
        });
    }

    #[gpui::test]
    #[allow(clippy::single_range_in_vec_init)]
    fn supplied_rows_keep_their_order_and_ranges_and_stale_answers_drop(cx: &mut TestAppContext) {
        let picker = cx.new(|cx| Picker::supplied(Some("Pick".into()), "picker", cx));
        let events = Rc::new(RefCell::new(Vec::new()));
        let observed = events.clone();
        let _subscription = cx.update(|cx| {
            cx.subscribe(&picker, move |_, event, _| {
                observed.borrow_mut().push(event.clone())
            })
        });
        let row = |label: &str, matches: Vec<std::ops::Range<usize>>| PickerEntry {
            id: Some(label.to_owned()),
            label_matches: matches,
            ..PickerEntry::new(label)
        };
        picker.update(cx, |picker, cx| {
            picker.supply(
                &[],
                &PickerAsk::new("", None),
                vec![row("zed", vec![]), row("alpha", vec![0..2])].into(),
                cx,
            );
            assert_eq!(labels(picker), ["zed", "alpha"]);
            assert_eq!(picker.highlights(1).0, [0..2]);
        });
        // Typing reports the query and keeps the rows until it is answered.
        picker.update(cx, |picker, cx| {
            picker.set_query("a", cx);
            assert_eq!(labels(picker), ["zed", "alpha"]);
        });
        picker.update(cx, |picker, cx| {
            // An answer to an earlier query is dropped.
            picker.supply(
                &[],
                &PickerAsk::new("", None),
                vec![row("stale", vec![])].into(),
                cx,
            );
            assert_eq!(labels(picker), ["zed", "alpha"]);
            // The matcher plays no part: a row the query cannot match shows.
            picker.supply(
                &[],
                &PickerAsk::new("a", None),
                vec![row("beta", vec![]), row("omega", vec![])].into(),
                cx,
            );
            assert_eq!(labels(picker), ["beta", "omega"]);
            picker.move_selection(1, cx);
            picker.confirm(cx);
        });
        assert_eq!(
            *events.borrow(),
            [
                PickerEvent::Highlighted(Some(0)),
                PickerEvent::Queried(PickerAsk::new("a", None)),
                PickerEvent::Highlighted(Some(0)),
                PickerEvent::Highlighted(Some(1)),
                PickerEvent::Confirmed(1),
            ]
        );
        assert_eq!(
            picker.read_with(cx, |picker, _| picker.entry(1).id.clone()),
            Some("omega".into())
        );
    }

    #[gpui::test]
    fn enter_on_rows_for_older_text_waits_for_the_answer(cx: &mut TestAppContext) {
        let picker = cx.new(|cx| Picker::supplied(Some("Pick".into()), "picker", cx));
        let events = Rc::new(RefCell::new(Vec::new()));
        let observed = events.clone();
        let _subscription = cx.update(|cx| {
            cx.subscribe(&picker, move |_, event, _| {
                observed.borrow_mut().push(event.clone())
            })
        });
        let row = |label: &str| PickerEntry {
            id: Some(label.to_owned()),
            ..PickerEntry::new(label)
        };
        picker.update(cx, |picker, cx| {
            picker.supply(&[], &PickerAsk::new("", None), vec![row("old")].into(), cx);
            picker.insert_text("ab", cx);
            picker.confirm(cx);
            // A second Enter while waiting announces nothing new; the
            // window holds the keys typed meanwhile, and the field stays
            // frozen against what slips through.
            picker.confirm(cx);
            picker.insert_text("zz", cx);
            assert_eq!(picker.query(cx), "ab");
        });
        assert_eq!(
            events
                .borrow()
                .iter()
                .filter(|event| **event == PickerEvent::Pending)
                .count(),
            1
        );
        picker.update(cx, |picker, cx| {
            // An answer to an older query does not release it.
            picker.supply(
                &[],
                &PickerAsk::new("", None),
                vec![row("stale")].into(),
                cx,
            );
            picker.supply(
                &[],
                &PickerAsk::new("ab", None),
                vec![row("new")].into(),
                cx,
            );
        });
        assert!(events.borrow().contains(&PickerEvent::Confirmed(0)));
        assert_eq!(labels_of(&picker, cx), ["new"]);
    }

    fn answer(ids: &[&str], more: bool) -> SuppliedRows {
        SuppliedRows {
            entries: ids.iter().map(|id| leaf(id)).collect(),
            more,
            ..SuppliedRows::default()
        }
    }

    #[gpui::test]
    fn a_later_answer_keeps_the_highlighted_row_while_it_is_there(cx: &mut TestAppContext) {
        let picker = cx.new(|cx| Picker::supplied(Some("Pick".into()), "picker", cx));
        let events = recorded(&picker, cx);
        let ask = PickerAsk::new("", None);
        picker.update(cx, |picker, cx| {
            picker.supply(&[], &ask, answer(&["a", "b"], true), cx);
            picker.move_selection(1, cx);
            picker.supply(&[], &ask, answer(&["z", "a", "b"], true), cx);
            assert_eq!(picker.selected_entry(), Some(2));
            picker.supply(&[], &ask, answer(&["z", "a"], false), cx);
            assert_eq!(picker.selected_entry(), Some(0));
        });
        // The kept row is not reported again.
        assert_eq!(
            *events.borrow(),
            [
                PickerEvent::Highlighted(Some(0)),
                PickerEvent::Highlighted(Some(1)),
                PickerEvent::Highlighted(Some(0)),
            ]
        );
    }

    #[gpui::test]
    fn leaving_the_actions_asks_again_only_for_an_unfinished_list(cx: &mut TestAppContext) {
        let picker = cx.new(|cx| Picker::supplied(Some("Pick".into()), "picker", cx));
        let events = recorded(&picker, cx);
        let ask = PickerAsk::new("", None);
        let asked = PickerEvent::Queried(ask.clone());
        let rows = |more| SuppliedRows {
            entries: vec![with_actions("a", &["go"])],
            more,
            ..SuppliedRows::default()
        };
        picker.update(cx, |picker, cx| {
            picker.set_actions(vec![action("go")], cx);
            picker.supply(&[], &ask, rows(false), cx);
            assert!(picker.show_actions(false, cx));
            assert!(picker.leave_actions(cx));
        });
        assert!(!events.borrow().contains(&asked));
        picker.update(cx, |picker, cx| {
            picker.supply(&[], &ask, rows(true), cx);
            assert!(picker.show_actions(false, cx));
            assert!(!picker.supply(&[], &ask, rows(false), cx));
            assert!(picker.leave_actions(cx));
        });
        assert!(events.borrow().contains(&asked));
    }

    fn labels_of(picker: &Entity<Picker>, cx: &mut TestAppContext) -> Vec<String> {
        picker.read_with(cx, |picker, _| picker.visible_labels())
    }

    #[gpui::test]
    fn opens_on_the_entry_marked_selected(cx: &mut TestAppContext) {
        let marked = PickerEntry {
            selected: true,
            ..entry("Beta", None)
        };
        let picker = picker(vec![entry("Alpha", None), marked, entry("Gamma", None)], cx);
        picker.read_with(cx, |picker, _| {
            assert_eq!(picker.selected_entry(), Some(1));
        });
    }

    #[gpui::test]
    fn single_steps_wrap_while_page_jumps_stop_at_the_ends(cx: &mut TestAppContext) {
        let picker = picker(
            vec![
                entry("Alpha", None),
                entry("Beta", None),
                entry("Gamma", None),
            ],
            cx,
        );
        picker.update(cx, |picker, cx| {
            picker.move_selection(-1, cx);
            assert_eq!(picker.selected, 2);
            picker.move_selection(1, cx);
            assert_eq!(picker.selected, 0);
            picker.move_selection(10, cx);
            assert_eq!(picker.selected, 2);
            picker.move_selection(-10, cx);
            assert_eq!(picker.selected, 0);
        });
    }

    #[gpui::test]
    fn confirms_the_selection_and_blocks_without_matches(cx: &mut TestAppContext) {
        let picker = picker(
            vec![entry("Alpha", Some("first")), entry("Beta", Some("second"))],
            cx,
        );
        let events = Rc::new(RefCell::new(Vec::new()));
        let observed = events.clone();
        let _subscription = cx.update(|cx| {
            cx.subscribe(&picker, move |_, event, _| {
                observed.borrow_mut().push(event.clone())
            })
        });
        picker.update(cx, |picker, cx| {
            picker.move_selection(10, cx);
            assert_eq!(picker.selected_entry(), Some(1));
            picker.set_query("second", cx);
            assert_eq!(picker.selected_entry(), Some(1));
            picker.confirm(cx);
            picker.set_query("zzz", cx);
            assert_eq!(picker.selected_entry(), None);
            picker.confirm(cx);
            picker.move_selection(1, cx);
            assert_eq!(picker.selected, 0);
        });
        assert_eq!(
            *events.borrow(),
            [
                PickerEvent::Highlighted(Some(1)),
                PickerEvent::Confirmed(1),
                PickerEvent::Highlighted(None),
            ]
        );
    }

    #[gpui::test]
    fn keys_edit_the_query_and_move_and_confirm_the_selection(cx: &mut TestAppContext) {
        let picker = picker(
            vec![
                entry("Alpha", None),
                entry("Beta", None),
                entry("Gamma", None),
            ],
            cx,
        );
        let events = Rc::new(RefCell::new(Vec::new()));
        let observed = events.clone();
        let _subscription = cx.update(|cx| {
            cx.subscribe(&picker, move |_, event, _| {
                observed.borrow_mut().push(event.clone())
            })
        });
        let press = |key: &str, cx: &mut TestAppContext| {
            let keystroke = Keystroke::parse(key).unwrap();
            picker.update(cx, |picker, cx| picker.key_down(&keystroke, cx))
        };
        assert!(press("down", cx));
        assert!(press("up", cx));
        picker.update(cx, |picker, cx| picker.insert_text("mx", cx));
        assert!(press("backspace", cx));
        cx.read(|cx| assert_eq!(labels(picker.read(cx)), ["Gamma"]));
        assert!(press("enter", cx));
        assert!(!press("a", cx));
        assert!(press("escape", cx));
        assert_eq!(
            *events.borrow(),
            [
                PickerEvent::Highlighted(Some(1)),
                PickerEvent::Highlighted(Some(0)),
                PickerEvent::Highlighted(None),
                PickerEvent::Highlighted(Some(2)),
                PickerEvent::Confirmed(2),
                PickerEvent::Dismissed,
            ]
        );
    }

    fn tabs() -> Vec<PickerTab> {
        ["all", "files", "actions"]
            .map(|id| PickerTab {
                id: id.into(),
                label: id.to_uppercase(),
                placeholder: (id != "actions").then(|| format!("Search {id}")),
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

    fn shown(picker: &Picker) -> Vec<String> {
        picker.shown_lines()
    }

    #[gpui::test]
    fn a_toggle_asks_again_and_drops_rows_for_the_old_toggles(cx: &mut TestAppContext) {
        let picker = cx.new(|cx| Picker::supplied(Some("Pick".into()), "picker", cx));
        let events = Rc::new(RefCell::new(Vec::new()));
        let observed = events.clone();
        let _subscription = cx.update(|cx| {
            cx.subscribe(&picker, move |_, event, _| {
                observed.borrow_mut().push(event.clone())
            })
        });
        let toggle = |id: &str| PickerToggle {
            id: id.to_owned(),
            icon: knot_protocol::IconRef::Name("x".into()),
            tooltip: None,
            on: false,
        };
        let on = PickerAsk {
            toggled: vec!["regex".into()],
            ..PickerAsk::new("", None)
        };
        picker.update(cx, |picker, cx| {
            picker.set_toggles(vec![toggle("case"), toggle("regex")], cx);
            assert!(picker.flip_toggle("regex", cx));
            assert!(!picker.flip_toggle("missing", cx));
            assert_eq!(picker.ask(cx), on);
            // Rows for the toggles as they were are dropped.
            picker.supply(
                &[],
                &PickerAsk::new("", None),
                vec![PickerEntry::new("old")].into(),
                cx,
            );
            assert!(picker.visible_labels().is_empty());
            picker.supply(&[], &on, vec![PickerEntry::new("new")].into(), cx);
            assert_eq!(picker.visible_labels(), ["new"]);
        });
        assert!(events.borrow().contains(&PickerEvent::Queried(on)));
    }

    #[gpui::test]
    fn sections_group_rows_match_within_each_and_hide_when_empty(cx: &mut TestAppContext) {
        let picker = picker(
            vec![
                in_section("Recent one", Some("recent")),
                in_section("Open one", Some("open")),
                in_section("Folder", Some("tail")),
                in_section("Open two", None),
                in_section("Recent two", Some("recent")),
            ],
            cx,
        );
        picker.update(cx, |picker, cx| {
            picker.set_sections(
                vec![
                    section("open", Some("Open")),
                    section("recent", Some("Recent")),
                    section("tail", None),
                ],
                cx,
            );
            // A row with no section is in the first one; a section without a
            // label has no header.
            assert_eq!(
                shown(picker),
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
            // The highlight never lands on a header.
            assert_eq!(picker.selected_entry(), Some(1));
            picker.move_selection(1, cx);
            picker.move_selection(1, cx);
            assert_eq!(picker.selected_entry(), Some(0));
            picker.move_selection(-1, cx);
            assert_eq!(picker.selected_entry(), Some(3));
            // Sections without a match disappear.
            picker.set_query("two", cx);
            assert_eq!(
                shown(picker),
                ["# Open", "Open two", "# Recent", "Recent two"]
            );
            picker.set_query("folder", cx);
            assert_eq!(shown(picker), ["Folder"]);
            picker.set_query("zzz", cx);
            assert!(shown(picker).is_empty());
        });
    }

    #[gpui::test]
    fn supplied_rows_can_switch_the_tab_without_asking_again(cx: &mut TestAppContext) {
        let picker = cx.new(|cx| Picker::supplied(Some("Pick".into()), "picker", cx));
        let events = Rc::new(RefCell::new(Vec::new()));
        let seen = events.clone();
        let _subscription = cx.update(|cx| {
            cx.subscribe(&picker, move |_, event: &PickerEvent, _| {
                seen.borrow_mut().push(event.clone());
            })
        });
        picker.update(cx, |picker, cx| {
            picker.set_tabs(tabs(), 0, cx);
            let ask = PickerAsk::new("", Some("all"));
            assert!(picker.supply(&[], &ask, vec![PickerEntry::new("one")].into(), cx));
            picker.show_tab("nowhere", cx);
            assert_eq!(picker.active_tab_id().as_deref(), Some("all"));
            picker.show_tab("files", cx);
            assert_eq!(picker.active_tab_id().as_deref(), Some("files"));
            // The rows answer the new tab, so a later answer for it applies and
            // one for the old tab does not.
            assert!(picker.supply(
                &[],
                &PickerAsk::new("", Some("files")),
                vec![PickerEntry::new("two")].into(),
                cx
            ));
            assert!(!picker.supply(&[], &ask, vec![].into(), cx));
            assert_eq!(labels(picker), ["two"]);
        });
        assert!(
            !events
                .borrow()
                .iter()
                .any(|event| matches!(event, PickerEvent::Queried(_)))
        );
    }

    #[gpui::test]
    fn sections_combine_with_tabs(cx: &mut TestAppContext) {
        let picker = picker(
            vec![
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
            ],
            cx,
        );
        picker.update(cx, |picker, cx| {
            picker.set_tabs(tabs(), 0, cx);
            picker.set_sections(vec![section("a", Some("A")), section("b", Some("B"))], cx);
            assert_eq!(shown(picker), ["# A", "main.rs", "# B", "Save"]);
            picker.cycle_tab(2, cx);
            assert_eq!(picker.active_tab_id().as_deref(), Some("actions"));
            assert_eq!(shown(picker), ["# A", "Save As", "# B", "Save"]);
        });
    }

    #[gpui::test]
    fn supplied_rows_keep_their_order_with_a_header_where_the_section_changes(
        cx: &mut TestAppContext,
    ) {
        let picker = cx.new(|cx| Picker::supplied(Some("Pick".into()), "picker", cx));
        picker.update(cx, |picker, cx| {
            picker.set_sections(vec![section("a", Some("A")), section("b", Some("B"))], cx);
            picker.supply(
                &[],
                &PickerAsk::new("", None),
                vec![
                    in_section("one", Some("b")),
                    in_section("two", Some("b")),
                    in_section("three", Some("a")),
                ]
                .into(),
                cx,
            );
            assert_eq!(shown(picker), ["# B", "one", "two", "# A", "three"]);
            assert_eq!(picker.selected_entry(), Some(0));
        });
    }

    fn with_actions(label: &str, actions: &[&str]) -> PickerEntry {
        PickerEntry {
            id: Some(label.to_owned()),
            actions: actions.iter().map(|id| (*id).to_owned()).collect(),
            ..PickerEntry::new(label)
        }
    }

    fn action(id: &str) -> PickerAction {
        PickerAction {
            id: id.to_owned(),
            label: id.to_uppercase(),
            icon: None,
        }
    }

    #[gpui::test]
    fn actions_replace_the_rows_and_leaving_restores_the_query_and_highlight(
        cx: &mut TestAppContext,
    ) {
        let picker = picker(
            vec![
                with_actions("one", &["open"]),
                with_actions("two", &["rename", "open"]),
                with_actions("three", &[]),
            ],
            cx,
        );
        picker.update(cx, |picker, cx| {
            picker.set_actions(vec![action("open"), action("rename")], cx);
            // Rows that offer actions show the hint.
            assert_eq!(picker.entry(0).hint.as_deref(), Some("→"));
            assert_eq!(picker.entry(2).hint, None);
            picker.set_query("t", cx);
            assert_eq!(labels(picker), ["two", "three"]);
            assert!(picker.show_actions(false, cx));
            // The row's own actions, in its order, under an empty query.
            assert_eq!(labels(picker), ["RENAME", "OPEN"]);
            assert_eq!(picker.query(cx), "");
            // Showing them again does nothing; a row without actions has none.
            assert!(!picker.show_actions(false, cx));
            assert!(picker.leave_actions(cx));
            assert!(!picker.leave_actions(cx));
            assert_eq!(picker.query(cx), "t");
            assert_eq!(labels(picker), ["two", "three"]);
            picker.move_selection(1, cx);
            assert!(!picker.show_actions(false, cx));
        });
    }

    #[gpui::test]
    fn choosing_an_action_names_the_row_and_the_action(cx: &mut TestAppContext) {
        let picker = picker(vec![with_actions("one", &["open", "rename"])], cx);
        let events = Rc::new(RefCell::new(Vec::new()));
        let seen = events.clone();
        let _subscription = cx.update(|cx| {
            cx.subscribe(&picker, move |_, event: &PickerEvent, _| {
                seen.borrow_mut().push(event.clone());
            })
        });
        picker.update(cx, |picker, cx| {
            picker.set_actions(vec![action("open"), action("rename")], cx);
            assert!(!picker.run_action("delete", cx));
            assert!(picker.run_action("rename", cx));
            assert!(picker.show_actions(false, cx));
            picker.move_selection(1, cx);
            picker.confirm(cx);
        });
        assert_eq!(
            *events.borrow(),
            [
                PickerEvent::Action("one".into(), "rename".into(), String::new()),
                PickerEvent::Action("one".into(), "rename".into(), String::new()),
            ]
        );
    }

    #[gpui::test]
    fn the_active_tab_filters_rows_before_matching_and_cycling_wraps(cx: &mut TestAppContext) {
        let picker = picker(
            vec![
                tagged("main.rs", &["all", "files"]),
                tagged("Save", &["all", "actions"]),
                tagged("Save File", &["actions"]),
                entry("Everywhere", None),
            ],
            cx,
        );
        picker.update(cx, |picker, cx| {
            // A picker without tabs shows every row.
            assert!(!picker.cycle_tab(1, cx));
            assert_eq!(picker.visible_entries(), [0, 1, 2, 3]);
            picker.set_tabs(tabs(), 0, cx);
            assert_eq!(picker.active_tab_id().as_deref(), Some("all"));
            // Untagged rows show in every tab.
            assert_eq!(picker.visible_entries(), [0, 1, 3]);
            assert!(picker.cycle_tab(1, cx));
            assert_eq!(picker.visible_entries(), [0, 3]);
            assert!(picker.cycle_tab(1, cx));
            assert_eq!(picker.visible_entries(), [1, 2, 3]);
            picker.set_query("save", cx);
            assert_eq!(picker.visible_entries(), [1, 2]);
            assert!(picker.cycle_tab(1, cx));
            assert_eq!(picker.active_tab_id().as_deref(), Some("all"));
            assert_eq!(picker.visible_entries(), [1]);
            assert!(picker.cycle_tab(-1, cx));
            assert_eq!(picker.active_tab_id().as_deref(), Some("actions"));
            assert_eq!(picker.visible_entries(), [1, 2]);
            // The initial tab starts active; one out of range falls back to the first.
            picker.set_tabs(tabs(), 1, cx);
            assert_eq!(picker.active_tab_id().as_deref(), Some("files"));
            picker.set_tabs(tabs(), 9, cx);
            assert_eq!(picker.active_tab_id().as_deref(), Some("all"));
        });
    }

    #[gpui::test]
    fn the_active_tab_sets_the_placeholder_and_a_tab_without_one_shows_the_title(
        cx: &mut TestAppContext,
    ) {
        let picker = cx.new(|cx| Picker::new(Some("Pick".into()), Vec::new(), "picker", cx));
        let placeholder = |cx: &mut TestAppContext| cx.read(|cx| picker.read(cx).placeholder(cx));
        assert_eq!(placeholder(cx), "Pick");
        picker.update(cx, |picker, cx| picker.set_tabs(tabs(), 1, cx));
        assert_eq!(placeholder(cx), "Search files");
        picker.update(cx, |picker, cx| picker.cycle_tab(1, cx));
        assert_eq!(placeholder(cx), "Pick");
        picker.update(cx, |picker, cx| picker.cycle_tab(1, cx));
        assert_eq!(placeholder(cx), "Search all");
    }

    #[gpui::test]
    fn a_tab_change_asks_again_and_answers_for_another_tab_drop(cx: &mut TestAppContext) {
        let picker = cx.new(|cx| Picker::supplied(Some("Pick".into()), "picker", cx));
        let events = Rc::new(RefCell::new(Vec::new()));
        let observed = events.clone();
        let _subscription = cx.update(|cx| {
            cx.subscribe(&picker, move |_, event, _| {
                observed.borrow_mut().push(event.clone())
            })
        });
        let row = |label: &str| PickerEntry {
            id: Some(label.to_owned()),
            ..PickerEntry::new(label)
        };
        picker.update(cx, |picker, cx| {
            picker.set_tabs(tabs(), 0, cx);
            picker.supply(
                &[],
                &PickerAsk::new("", Some("all")),
                vec![row("everything")].into(),
                cx,
            );
            assert!(picker.cycle_tab(1, cx));
            // The old rows stay until the new tab is answered.
            assert_eq!(picker.visible_labels(), ["everything"]);
            picker.supply(
                &[],
                &PickerAsk::new("", Some("all")),
                vec![row("stale")].into(),
                cx,
            );
            assert_eq!(picker.visible_labels(), ["everything"]);
            picker.supply(
                &[],
                &PickerAsk::new("", Some("files")),
                vec![row("main.rs")].into(),
                cx,
            );
            assert_eq!(picker.visible_labels(), ["main.rs"]);
            // Enter on rows for another tab waits for the answer.
            assert!(picker.cycle_tab(1, cx));
            picker.confirm(cx);
            assert!(picker.cycle_tab(1, cx));
            assert_eq!(picker.active_tab_id().as_deref(), Some("actions"));
        });
        let events = events.borrow();
        assert!(events.contains(&PickerEvent::Queried(PickerAsk::new("", Some("files")))));
        assert!(events.contains(&PickerEvent::Queried(PickerAsk::new("", Some("actions")))));
        assert!(
            !events
                .iter()
                .any(|event| matches!(event, PickerEvent::Confirmed(_)))
        );
    }
    fn opening(label: &str) -> PickerEntry {
        PickerEntry {
            id: Some(label.to_owned()),
            opens: true,
            ..PickerEntry::new(label)
        }
    }

    /// Answer the row waiting for its list as if it were the one at `path`.
    fn push_level(
        picker: &mut Picker,
        path: &[String],
        level: PickerLevel,
        cx: &mut Context<Picker>,
    ) {
        let open = PickerOpen {
            id: picker.opens,
            path: path.to_vec(),
        };
        picker.answer_open(&open, Some(level), cx);
    }

    fn leaf(label: &str) -> PickerEntry {
        PickerEntry {
            id: Some(label.to_owned()),
            ..PickerEntry::new(label)
        }
    }

    fn level(title: &str, entries: Option<Vec<PickerEntry>>) -> PickerLevel {
        PickerLevel {
            title: title.to_owned(),
            entries,
            tabs: Vec::new(),
            initial_tab: 0,
            sections: Vec::new(),
            actions: Vec::new(),
        }
    }

    fn path(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|id| (*id).to_owned()).collect()
    }

    fn recorded(picker: &Entity<Picker>, cx: &mut TestAppContext) -> Rc<RefCell<Vec<PickerEvent>>> {
        let events = Rc::new(RefCell::new(Vec::new()));
        let seen = events.clone();
        let subscription = cx.update(|cx| {
            cx.subscribe(picker, move |_, event: &PickerEvent, _| {
                seen.borrow_mut().push(event.clone());
            })
        });
        std::mem::forget(subscription);
        events
    }

    #[gpui::test]
    fn an_opening_row_asks_for_its_list_and_freezes_until_it_is_answered(cx: &mut TestAppContext) {
        let picker = picker(vec![leaf("plain"), opening("repo")], cx);
        let events = recorded(&picker, cx);
        picker.update(cx, |picker, cx| {
            picker.move_selection(1, cx);
            picker.confirm(cx);
            // Frozen: typing and a second Enter do nothing.
            picker.insert_text("x", cx);
            assert_eq!(picker.query(cx), "");
            picker.confirm(cx);
            // An answer for another row is ignored.
            push_level(picker, &path(&["other"]), level("Other", Some(vec![])), cx);
            assert_eq!(picker.path(), Vec::<String>::new());
            push_level(
                picker,
                &path(&["repo"]),
                level("Repo", Some(vec![leaf("pull"), opening("stash")])),
                cx,
            );
            assert_eq!(picker.path(), path(&["repo"]));
            assert_eq!(picker.title(), Some("Repo"));
            assert_eq!(labels(picker), ["pull", "stash"]);
        });
        assert_eq!(
            events
                .borrow()
                .iter()
                .filter(|event| matches!(event, PickerEvent::Open(_)))
                .count(),
            1
        );
        assert!(events.borrow().contains(&PickerEvent::Open(PickerOpen {
            id: 1,
            path: path(&["repo"])
        })));
    }

    #[gpui::test]
    fn going_back_restores_each_level_with_its_query_and_highlight(cx: &mut TestAppContext) {
        let picker = picker(vec![leaf("alpha"), opening("beta"), opening("gamma")], cx);
        picker.update(cx, |picker, cx| {
            picker.set_query("a", cx);
            assert_eq!(labels(picker), ["alpha", "beta", "gamma"]);
            picker.move_selection(2, cx);
            assert_eq!(picker.selected_entry(), Some(2));
            picker.confirm(cx);
            push_level(
                picker,
                &path(&["gamma"]),
                level("Gamma", Some(vec![leaf("one"), opening("two")])),
                cx,
            );
            assert_eq!(picker.query(cx), "");
            picker.move_selection(1, cx);
            picker.confirm(cx);
            push_level(
                picker,
                &path(&["gamma", "two"]),
                level("Two", Some(vec![leaf("deep")])),
                cx,
            );
            assert_eq!(picker.path(), path(&["gamma", "two"]));
            // The top level's query is the one remembered.
            assert_eq!(picker.rows_query(cx), "a");
            assert!(picker.pop_level(cx));
            assert_eq!(picker.path(), path(&["gamma"]));
            assert_eq!(labels(picker), ["one", "two"]);
            assert_eq!(picker.selected_entry(), Some(1));
            assert!(picker.pop_level(cx));
            assert_eq!(picker.title(), Some("Pick"));
            assert_eq!(picker.query(cx), "a");
            assert_eq!(picker.selected_entry(), Some(2));
            assert!(!picker.pop_level(cx));
        });
    }

    #[gpui::test]
    fn the_trail_includes_the_list_whose_actions_show(cx: &mut TestAppContext) {
        let picker = picker(vec![opening("fruit")], cx);
        picker.update(cx, |picker, cx| {
            picker.confirm(cx);
            push_level(
                picker,
                &path(&["fruit"]),
                PickerLevel {
                    actions: vec![action("eat")],
                    ..level("Fruit", Some(vec![with_actions("apple", &["eat"])]))
                },
                cx,
            );
            assert!(picker.show_actions(false, cx));
            assert_eq!(picker.trail(), ["Pick", "Fruit"]);
            assert!(picker.go_back(cx));
            assert_eq!(picker.trail(), ["Pick", "Fruit"]);
        });
    }

    #[gpui::test]
    fn the_trail_names_the_lists_down_to_the_one_shown_and_going_back_pops_one(
        cx: &mut TestAppContext,
    ) {
        let picker = picker(vec![opening("fruit")], cx);
        picker.update(cx, |picker, cx| {
            assert!(picker.trail().is_empty());
            picker.confirm(cx);
            push_level(
                picker,
                &path(&["fruit"]),
                level("Fruit", Some(vec![opening("apple")])),
                cx,
            );
            assert_eq!(picker.trail(), ["Pick", "Fruit"]);
            picker.confirm(cx);
            push_level(
                picker,
                &path(&["fruit", "apple"]),
                level("Apple", Some(vec![leaf("gala")])),
                cx,
            );
            assert_eq!(picker.trail(), ["Pick", "Fruit", "Apple"]);
            assert!(picker.go_back(cx));
            assert_eq!(picker.trail(), ["Pick", "Fruit"]);
            assert!(picker.go_back(cx));
            assert!(picker.trail().is_empty());
            assert!(!picker.go_back(cx));
        });
    }

    #[gpui::test]
    fn left_and_escape_pop_a_level_and_escape_at_the_top_dismisses(cx: &mut TestAppContext) {
        let picker = picker(vec![opening("repo")], cx);
        let events = recorded(&picker, cx);
        let key = |name: &str| Keystroke::parse(name).unwrap();
        picker.update(cx, |picker, cx| {
            picker.confirm(cx);
            push_level(
                picker,
                &path(&["repo"]),
                level("Repo", Some(vec![leaf("pull")])),
                cx,
            );
            // ← with text in the field moves the caret instead.
            picker.insert_text("p", cx);
            picker.key_down(&key("left"), cx);
            assert_eq!(picker.path(), path(&["repo"]));
            picker.set_query("", cx);
            picker.key_down(&key("left"), cx);
            assert_eq!(picker.path(), Vec::<String>::new());
            picker.confirm(cx);
            push_level(
                picker,
                &path(&["repo"]),
                level("Repo", Some(vec![leaf("pull")])),
                cx,
            );
            picker.key_down(&key("escape"), cx);
            assert_eq!(picker.path(), Vec::<String>::new());
            picker.key_down(&key("escape"), cx);
        });
        assert!(events.borrow().contains(&PickerEvent::Dismissed));
    }

    #[gpui::test]
    fn a_picker_shown_for_a_row_below_trails_its_titles_and_steps_back_to_it(
        cx: &mut TestAppContext,
    ) {
        let picker = picker(vec![opening("repo")], cx);
        let events = recorded(&picker, cx);
        let key = |name: &str| Keystroke::parse(name).unwrap();
        picker.update(cx, |picker, cx| {
            picker.set_under(vec!["Palette".into()]);
            assert_eq!(picker.trail(), ["Palette", "Pick"]);
            picker.confirm(cx);
            push_level(
                picker,
                &path(&["repo"]),
                level("Repo", Some(vec![leaf("pull")])),
                cx,
            );
            assert_eq!(picker.trail(), ["Palette", "Pick", "Repo"]);
            // Esc pops its own level first, then steps back below.
            picker.key_down(&key("escape"), cx);
            assert_eq!(picker.path(), Vec::<String>::new());
            picker.key_down(&key("left"), cx);
        });
        let events = events.borrow();
        assert!(events.contains(&PickerEvent::Back));
        assert!(!events.contains(&PickerEvent::Dismissed));
    }

    #[gpui::test]
    fn actions_inside_a_level_come_from_that_level_and_settle_with_its_path(
        cx: &mut TestAppContext,
    ) {
        let picker = picker(vec![opening("repo")], cx);
        let events = recorded(&picker, cx);
        picker.update(cx, |picker, cx| {
            picker.confirm(cx);
            let mut branches = level(
                "Branches",
                Some(vec![with_actions("main", &["checkout"]), leaf("plain")]),
            );
            branches.actions = vec![action("checkout")];
            push_level(picker, &path(&["repo"]), branches, cx);
            assert!(picker.show_actions(false, cx));
            assert_eq!(labels(picker), ["CHECKOUT"]);
            assert_eq!(picker.path(), path(&["repo"]));
            picker.confirm(cx);
        });
        assert!(events.borrow().contains(&PickerEvent::Action(
            "main".into(),
            "checkout".into(),
            String::new()
        )));
        // Leaving the action list returns to the level, not above it.
        picker.update(cx, |picker, cx| {
            assert!(picker.leave_actions(cx));
            assert_eq!(picker.path(), path(&["repo"]));
            assert_eq!(labels(picker), ["main", "plain"]);
        });
    }

    #[gpui::test]
    fn a_queried_level_asks_for_its_rows_and_drops_answers_for_other_levels(
        cx: &mut TestAppContext,
    ) {
        let picker = picker(vec![opening("repo")], cx);
        let events = recorded(&picker, cx);
        picker.update(cx, |picker, cx| {
            picker.confirm(cx);
            push_level(picker, &path(&["repo"]), level("Files", None), cx);
            // An answer meant for the top level does not apply.
            picker.supply(
                &[],
                &PickerAsk::new("", None),
                vec![leaf("stale")].into(),
                cx,
            );
            assert!(labels(picker).is_empty());
            picker.supply(
                &path(&["repo"]),
                &PickerAsk::new("", None),
                vec![leaf("main.rs")].into(),
                cx,
            );
            assert_eq!(labels(picker), ["main.rs"]);
            assert!(picker.pop_level(cx));
            assert_eq!(labels(picker), ["repo"]);
        });
        assert!(
            events
                .borrow()
                .contains(&PickerEvent::Queried(PickerAsk::new("", None)))
        );
    }

    #[gpui::test]
    fn an_open_that_fails_unfreezes_the_picker(cx: &mut TestAppContext) {
        let picker = picker(vec![opening("repo")], cx);
        picker.update(cx, |picker, cx| {
            picker.confirm(cx);
            picker.cancel_open(cx);
            picker.insert_text("r", cx);
            assert_eq!(picker.query(cx), "r");
        });
    }

    #[gpui::test]
    fn a_late_answer_to_an_earlier_open_of_the_same_row_is_ignored(cx: &mut TestAppContext) {
        let picker = picker(vec![opening("repo")], cx);
        let events = recorded(&picker, cx);
        picker.update(cx, |picker, cx| {
            picker.confirm(cx);
            picker.cancel_open(cx);
            picker.confirm(cx);
        });
        let opens: Vec<PickerOpen> = events
            .borrow()
            .iter()
            .filter_map(|event| match event {
                PickerEvent::Open(open) => Some(open.clone()),
                _ => None,
            })
            .collect();
        let [first, second] = opens.as_slice() else {
            panic!("expected two opens: {opens:?}");
        };
        picker.update(cx, |picker, cx| {
            picker.answer_open(first, None, cx);
            assert!(picker.is_opening());
            picker.answer_open(first, Some(level("Stale", Some(vec![]))), cx);
            assert!(picker.is_opening());
            picker.answer_open(second, None, cx);
            assert!(!picker.is_opening());
        });
    }

    #[gpui::test]
    fn right_opens_a_row_that_opens_and_cmd_k_still_lists_its_actions(cx: &mut TestAppContext) {
        let mut row = opening("repo");
        row.actions = vec!["more".into()];
        let picker = picker(vec![row], cx);
        let events = recorded(&picker, cx);
        picker.update(cx, |picker, cx| {
            picker.set_actions(vec![action("more")], cx);
            assert!(picker.show_actions(false, cx));
            assert!(picker.leave_actions(cx));
            assert!(picker.show_actions(true, cx));
        });
        assert!(events.borrow().contains(&PickerEvent::Open(PickerOpen {
            id: 1,
            path: path(&["repo"])
        })));
    }
}
