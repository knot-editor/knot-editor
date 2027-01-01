//! The native picker shared by the command palette, native pickers, and
//! extension pickers.
//!
//! A [`PickerSession`] decides what the picker shows and what keys do. The
//! view owns the query field, passes its edits to the session, applies the
//! effects the session returns, and paints the rows. Events name items by
//! their index in the list shown. The picker reports the highlighted item
//! whenever it changes, so a consumer can preview it.

use crate::app::convert::ThemePaint as _;
use std::{cell::RefCell, ops::Range, rc::Rc};

use gpui::{prelude::*, *};

use super::icons::{AppIcon, ref_definition};
use super::keys::Keystroke;
use super::{
    design_system,
    scrollbar::{self, Scrollbars},
    zoom,
};
use knot_model::icons::IconDefinition;
use knot_model::matching::{MatchStyle, styles_from_names};
use knot_model::picker::{ListLine, PickerEffect, PickerList, PickerSession};
pub(crate) use knot_model::picker::{
    PickerAction, PickerAsk, PickerEntry, PickerEvent, PickerHighlight, PickerLevel, PickerOpen,
    PickerRequest, PickerSection, PickerTab, PickerToggle, SuppliedRows,
};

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

pub(crate) struct Picker {
    session: PickerSession,
    input: Entity<TextInput>,
    scroll: UniformListScrollHandle,
    /// Scrolls the plain column a sectioned picker shows.
    section_scroll: ScrollHandle,
    scrollbars: Rc<RefCell<Scrollbars>>,
    key_context: &'static str,
    /// Whether row badges end their rows instead of leading them.
    badges_at_end: bool,
    _input_subscription: Subscription,
}

impl Picker {
    pub(crate) fn new(
        title: Option<String>,
        entries: Vec<PickerEntry>,
        key_context: &'static str,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::build(PickerSession::new(title, Some(entries)), key_context, cx)
    }

    /// A picker with no rows until its owner answers the query it reports.
    pub(crate) fn supplied(
        title: Option<String>,
        key_context: &'static str,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::build(PickerSession::new(title, None), key_context, cx)
    }

    fn build(session: PickerSession, key_context: &'static str, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| {
            let mut input =
                TextInput::new("", cx).interface_text(design_system::list::PICKER_INPUT_SIZE);
            input.set_placeholder(session.placeholder(), cx);
            input
        });
        let subscription = cx.subscribe(
            &input,
            |this: &mut Self, _input, _event: &TextInputEvent, cx| this.sync_query(cx),
        );
        let this = Self {
            session,
            input,
            scroll: UniformListScrollHandle::new(),
            section_scroll: ScrollHandle::new(),
            scrollbars: Rc::default(),
            key_context,
            badges_at_end: false,
            _input_subscription: subscription,
        };
        this.scroll_to_selected();
        this
    }

    /// Carry out what a transition of the session asks for.
    fn apply(&mut self, effects: Vec<PickerEffect>, cx: &mut Context<Self>) {
        for effect in effects {
            match effect {
                PickerEffect::SetText(text) => self
                    .input
                    .update(cx, |input, cx| input.set_text_quietly(text, cx)),
                PickerEffect::SetPlaceholder(placeholder) => self
                    .input
                    .update(cx, |input, cx| input.set_placeholder(placeholder, cx)),
                PickerEffect::ScrollToTop => {
                    self.scroll.scroll_to_item(0, ScrollStrategy::Top);
                    self.section_scroll.scroll_to_item(0);
                }
                PickerEffect::ScrollToSelected => self.scroll_to_selected(),
                PickerEffect::Emit(event) => cx.emit(event),
            }
        }
        cx.notify();
    }

    /// As [`Self::apply`]; false when the session did not act.
    fn apply_some(&mut self, effects: Option<Vec<PickerEffect>>, cx: &mut Context<Self>) -> bool {
        let Some(effects) = effects else {
            return false;
        };
        self.apply(effects, cx);
        true
    }

    /// Pass the field's text to the session if it changed.
    fn sync_query(&mut self, cx: &mut Context<Self>) {
        let effects = self
            .session
            .edit_query(self.input.read(cx).text(), &completion_styles(cx));
        self.apply_some(effects, cx);
    }

    fn list(&self) -> &PickerList {
        self.session.list()
    }

    pub(crate) fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.read(cx).focus_handle()
    }

    /// See [`PickerSession::set_tabs`].
    pub(crate) fn set_tabs(
        &mut self,
        tabs: Vec<PickerTab>,
        initial: usize,
        cx: &mut Context<Self>,
    ) {
        let effects = self.session.set_tabs(tabs, initial, &completion_styles(cx));
        self.apply(effects, cx);
    }

    /// See [`PickerSession::set_sections`].
    pub(crate) fn set_sections(&mut self, sections: Vec<PickerSection>, cx: &mut Context<Self>) {
        let effects = self.session.set_sections(sections, &completion_styles(cx));
        self.apply(effects, cx);
    }

    /// See [`PickerSession::set_actions`].
    pub(crate) fn set_actions(&mut self, actions: Vec<PickerAction>, cx: &mut Context<Self>) {
        self.session.set_actions(actions);
        cx.notify();
    }

    /// Replace the rows with the highlighted row's actions. With
    /// `only_at_end` the caret must be at the end of the query, and a row
    /// that opens a list opens it instead. False when nothing applies.
    pub(crate) fn show_actions(&mut self, only_at_end: bool, cx: &mut Context<Self>) -> bool {
        let effects = if only_at_end {
            self.session.step_right(self.input.read(cx).caret_at_end())
        } else {
            self.session.show_actions()
        };
        self.apply_some(effects, cx)
    }

    /// The IDs of the rows opened to reach the list shown.
    pub(crate) fn path(&self) -> Vec<String> {
        self.session.path()
    }

    #[cfg(test)]
    pub(crate) fn trail(&self) -> Vec<String> {
        self.session.trail()
    }

    /// The titles from the top down to the list shown.
    pub(crate) fn titles(&self) -> Vec<String> {
        self.session.titles()
    }

    /// See [`PickerSession::set_under`].
    pub(crate) fn set_under(&mut self, titles: Vec<String>) {
        self.session.set_under(titles);
    }

    /// See [`PickerSession::go_back`].
    pub(crate) fn go_back(&mut self, cx: &mut Context<Self>) -> bool {
        let effects = self.session.go_back();
        self.apply_some(effects, cx)
    }

    /// See [`PickerSession::answer_open`].
    pub(crate) fn answer_open(
        &mut self,
        open: &PickerOpen,
        level: Option<PickerLevel>,
        cx: &mut Context<Self>,
    ) {
        let effects = self.session.answer_open(open, level);
        self.apply_some(effects, cx);
    }

    /// Show `level` for the row `item` of the list shown.
    pub(crate) fn open_level(&mut self, item: String, level: PickerLevel, cx: &mut Context<Self>) {
        let effects = self.session.open_level(item, level);
        self.apply(effects, cx);
    }

    /// Stop waiting for the list a row was to open.
    pub(crate) fn cancel_open(&mut self, cx: &mut Context<Self>) {
        let effects = self.session.cancel_open();
        self.apply_some(effects, cx);
    }

    /// Whether the owner supplies the rows shown.
    pub(crate) fn is_supplied(&self) -> bool {
        self.session.is_supplied()
    }

    /// Whether a row was accepted to open a list not answered yet.
    pub(crate) fn is_opening(&self) -> bool {
        self.session.is_opening()
    }

    /// Choose `action` on the highlighted row; false when it does not offer
    /// it.
    pub(crate) fn run_action(&mut self, action: &str, cx: &mut Context<Self>) -> bool {
        let effects = self.session.run_action(action);
        self.apply_some(effects, cx)
    }

    pub(crate) fn set_badges_at_end(&mut self, at_end: bool) {
        self.badges_at_end = at_end;
    }

    /// See [`PickerSession::set_accepts_query`].
    pub(crate) fn set_accepts_query(&mut self, accepts: bool) {
        self.session.set_accepts_query(accepts);
    }

    /// See [`PickerSession::confirm_alternate`].
    pub(crate) fn confirm_alternate(&mut self, cx: &mut Context<Self>) {
        let effects = self.session.confirm_alternate();
        self.apply(effects, cx);
    }

    /// The scroll position of the list as it is laid out.
    pub(crate) fn scroll_handle(&self) -> ScrollHandle {
        if !self.list().sectioned() {
            self.scroll.0.borrow().base_handle.clone()
        } else {
            self.section_scroll.clone()
        }
    }

    fn scroll_to_selected(&self) {
        let line = self.list().selected_line();
        self.scroll.scroll_to_item(line, ScrollStrategy::Center);
        self.section_scroll.scroll_to_item(line);
    }

    /// The shown lines, headers as `# label`.
    #[cfg(test)]
    pub(crate) fn shown_lines(&self) -> Vec<String> {
        self.list()
            .lines()
            .iter()
            .map(|line| match line {
                ListLine::Header(label) => format!("# {label}"),
                ListLine::Match(index) => {
                    let found = &self.list().matches()[*index];
                    self.entry(found.entry).label.clone()
                }
            })
            .collect()
    }

    #[cfg(test)]
    pub(crate) fn footer(&self) -> Option<&str> {
        self.session.footer()
    }

    #[cfg(test)]
    pub(crate) fn placeholder(&self, cx: &App) -> String {
        self.input.read(cx).placeholder().to_string()
    }

    /// Whether → at the caret would open the highlighted row's list or show
    /// its actions.
    pub(crate) fn right_shows_actions(&self, cx: &App) -> bool {
        self.session
            .can_step_right(self.input.read(cx).caret_at_end())
    }

    /// The active tab's ID, when the picker has tabs.
    #[cfg(test)]
    pub(crate) fn active_tab_id(&self) -> Option<String> {
        self.list().active_tab().map(|tab| tab.id.clone())
    }

    /// Make the tab `delta` places from the active one active, wrapping.
    /// False when the picker has fewer than two tabs.
    pub(crate) fn cycle_tab(&mut self, delta: isize, cx: &mut Context<Self>) -> bool {
        let effects = self.session.cycle_tab(delta, &completion_styles(cx));
        self.apply_some(effects, cx)
    }

    fn select_tab(&mut self, tab: usize, cx: &mut Context<Self>) {
        let effects = self.session.select_tab(tab, &completion_styles(cx));
        self.apply(effects, cx);
    }

    /// The entry index of the selected row.
    pub(crate) fn selected_entry(&self) -> Option<usize> {
        self.session.selected_entry()
    }

    /// Entry indices of the visible rows, best first.
    #[cfg(test)]
    pub(crate) fn visible_entries(&self) -> Vec<usize> {
        self.list()
            .matches()
            .iter()
            .map(|found| found.entry)
            .collect()
    }

    /// Labels of the visible rows, best first.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn visible_labels(&self) -> Vec<String> {
        self.list()
            .matches()
            .iter()
            .map(|found| self.entry(found.entry).label.clone())
            .collect()
    }

    pub(crate) fn entry(&self, index: usize) -> &PickerEntry {
        self.list().entry(index)
    }

    /// Replace the field's text.
    pub(crate) fn set_query(&mut self, query: &str, cx: &mut Context<Self>) {
        self.input
            .update(cx, |input, cx| input.set_text_quietly(query, cx));
        self.sync_query(cx);
    }

    /// The title, which names the kind of picker.
    pub(crate) fn title(&self) -> Option<&str> {
        self.session.title()
    }

    /// Select the whole query, so typing replaces it.
    pub(crate) fn select_query(&mut self, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| {
            input.select_all();
            cx.notify();
        });
    }

    /// See [`PickerSession::rows_query`].
    pub(crate) fn rows_query(&self) -> &str {
        self.session.rows_query()
    }

    #[cfg(test)]
    pub(crate) fn query(&self) -> &str {
        self.session.query()
    }

    /// What supplied rows must answer now.
    pub(crate) fn ask(&self) -> PickerAsk {
        self.session.ask()
    }

    /// Show `toggles` beside the field.
    pub(crate) fn set_toggles(&mut self, toggles: Vec<PickerToggle>, cx: &mut Context<Self>) {
        self.session.set_toggles(toggles);
        cx.notify();
    }

    /// See [`PickerSession::flip_toggle`].
    pub(crate) fn flip_toggle(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        let effects = self.session.flip_toggle(id);
        self.apply_some(effects, cx)
    }

    /// See [`PickerSession::supply`]. False when the rows no longer answer.
    pub(crate) fn supply(
        &mut self,
        path: &[String],
        ask: &PickerAsk,
        rows: SuppliedRows,
        cx: &mut Context<Self>,
    ) -> bool {
        let effects = self.session.supply(path, ask, rows);
        self.apply_some(effects, cx)
    }

    /// See [`PickerSession::end_answers`].
    pub(crate) fn end_answers(&mut self, path: &[String], ask: &PickerAsk, cx: &mut Context<Self>) {
        let effects = self.session.end_answers(path, ask);
        self.apply_some(effects, cx);
    }

    #[cfg(test)]
    pub(crate) fn awaits_first_answer(&self) -> bool {
        !self.session.is_answered()
    }

    /// See [`PickerSession::show_tab`].
    pub(crate) fn show_tab(&mut self, id: &str, cx: &mut Context<Self>) {
        let effects = self.session.show_tab(id);
        self.apply_some(effects, cx);
    }

    #[cfg(test)]
    pub(crate) fn move_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        let effects = self.session.move_selection(delta);
        self.apply(effects, cx);
    }

    #[cfg(test)]
    pub(crate) fn confirm(&mut self, cx: &mut Context<Self>) {
        let effects = self.session.confirm();
        self.apply(effects, cx);
    }

    fn confirm_entry(&mut self, entry: usize, cx: &mut Context<Self>) {
        let effects = self.session.confirm_entry(entry);
        self.apply(effects, cx);
    }

    /// Handle a key the keymap left unclaimed, the query field first; false
    /// when the picker ignores it.
    pub(crate) fn key_down(&mut self, keystroke: &Keystroke, cx: &mut Context<Self>) -> bool {
        let effects = self.session.key_before_field(keystroke);
        if self.apply_some(effects, cx) {
            return true;
        }
        if self
            .input
            .update(cx, |input, cx| input.key_down(keystroke, cx))
        {
            self.sync_query(cx);
            return true;
        }
        let effects = self.session.key_after_field(keystroke);
        self.apply_some(effects, cx)
    }

    /// Type `text` into the query.
    pub(crate) fn insert_text(&mut self, text: &str, cx: &mut Context<Self>) {
        if self.session.frozen() {
            return;
        }
        self.input
            .update(cx, |input, cx| input.insert_text(None, text, cx));
        self.sync_query(cx);
    }
}

fn completion_styles(cx: &App) -> Vec<MatchStyle> {
    styles_from_names(&crate::app::settings::value(
        crate::app::settings::COMPLETION_STYLES,
        cx,
    ))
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
        strikethrough: Some(StrikethroughStyle {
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
        .when(toggle.toggled, |element| {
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
        let index = match &self.list().lines()[line] {
            ListLine::Header(label) => {
                return picker_header(label.clone(), line, cx);
            }
            ListLine::Match(index) => *index,
        };
        let found = &self.list().matches()[index];
        let confirmed = found.entry;
        let entity = entity.clone();
        picker_row(
            PickerRowContent {
                entry: self.list().entry(found.entry),
                label_matches: &found.label,
                description_matches: &found.description,
                badge_slot,
                badge_at_end: self.badges_at_end,
                compact: false,
            },
            index,
            index == self.list().selected(),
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
            .children(self.list().tabs().iter().enumerate().map(|(index, tab)| {
                let active = index == self.list().active_tab_index();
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
        let has_detail = self
            .list()
            .entries()
            .iter()
            .any(|entry| entry.detail.is_some());
        let zoom = zoom::factor(cx);
        let row_height = row_height(has_detail, zoom);
        let rows = self.list().matches().len();
        let badge_slot = self
            .list()
            .entries()
            .iter()
            .any(|entry| entry.badge.is_some());
        let content_height = self.list().lines().len() as f32 * row_height;
        let max_height = PANEL_MAX_HEIGHT * zoom;
        let list_height = content_height.min(max_height);
        // Section headers are about as tall as rows.
        let scrollbar_padding = zoom::rems(if content_height > max_height {
            scrollbar::LIST_PADDING
        } else {
            0.
        });
        let trail = self.session.trail();
        let nested = !trail.is_empty();
        let trail = trail.join(" › ");
        let list = if !self.list().sectioned() {
            uniform_list(
                "picker-rows",
                self.list().lines().len(),
                move |range, _, cx| {
                    let picker = entity.read(cx);
                    range
                        .map(|line| picker.line_element(line, row_height, badge_slot, &entity, cx))
                        .collect()
                },
            )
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
                    (0..self.list().lines().len())
                        .map(|line| self.line_element(line, row_height, badge_slot, &entity, cx)),
                )
                .into_any_element()
        };
        let list = scrollbar::over_list(list, self.scroll_handle(), self.scrollbars.clone());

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
                        self.session
                            .toggles()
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
            .when(self.list().tabs().len() > 1, |panel| {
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
            .when_some(self.session.footer().map(str::to_owned), |panel, footer| {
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
    use gpui::{AppContext as _, Entity, TestAppContext};

    use super::{Picker, PickerAction, PickerEntry, PickerEvent};

    fn entry(label: &str) -> PickerEntry {
        PickerEntry {
            id: Some(label.to_owned()),
            ..PickerEntry::new(label)
        }
    }

    fn picker(entries: Vec<PickerEntry>, cx: &mut TestAppContext) -> Entity<Picker> {
        cx.new(|cx| Picker::new(Some("Pick".into()), entries, "picker", cx))
    }

    #[gpui::test]
    fn the_completion_styles_setting_selects_how_rows_match(cx: &mut TestAppContext) {
        let picker = picker(
            ["set", "xset", "reset", "toggle word"]
                .iter()
                .map(|label| entry(label))
                .collect(),
            cx,
        );
        let query = |query: &str, styles: serde_json::Value, cx: &mut TestAppContext| {
            cx.update(|cx| {
                cx.default_global::<crate::app::settings::ApplicationSettings>()
                    .0
                    .set(
                        crate::app::settings::COMPLETION_STYLES.key(),
                        styles,
                        Default::default(),
                    )
                    .unwrap();
            });
            picker.update(cx, |picker, cx| {
                picker.set_query("", cx);
                picker.set_query(query, cx);
                picker.visible_labels()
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
    fn keys_edit_the_query_and_move_and_confirm_the_selection(cx: &mut TestAppContext) {
        let picker = picker(vec![entry("Alpha"), entry("Beta"), entry("Gamma")], cx);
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
        picker.read_with(cx, |picker, _| {
            assert_eq!(picker.visible_labels(), ["Gamma"])
        });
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

    #[gpui::test]
    fn the_field_follows_the_query_and_placeholder_of_the_list_shown(cx: &mut TestAppContext) {
        let row = PickerEntry {
            actions: vec!["open".into()],
            ..entry("one")
        };
        let picker = picker(vec![row], cx);
        let field = |picker: &Picker, cx: &gpui::App| {
            (
                picker.input.read(cx).text().to_owned(),
                picker.placeholder(cx),
            )
        };
        picker.update(cx, |picker, cx| {
            assert_eq!(field(picker, cx), (String::new(), "Pick".into()));
            let action = PickerAction {
                id: "open".into(),
                label: "Open".into(),
                icon: None,
            };
            picker.set_actions(vec![action], cx);
            picker.insert_text("o", cx);
            // → applies only with the caret at the end of the field.
            picker.key_down(&Keystroke::parse("home").unwrap(), cx);
            assert!(!picker.right_shows_actions(cx));
            assert!(!picker.show_actions(true, cx));
            picker.key_down(&Keystroke::parse("end").unwrap(), cx);
            assert!(picker.right_shows_actions(cx));
            assert!(picker.show_actions(true, cx));
            assert_eq!(field(picker, cx), (String::new(), "one".into()));
            picker.key_down(&Keystroke::parse("left").unwrap(), cx);
            assert_eq!(field(picker, cx), ("o".into(), "Pick".into()));
        });
    }

    #[gpui::test]
    fn a_frozen_picker_keeps_text_out_of_the_field(cx: &mut TestAppContext) {
        let picker = cx.new(|cx| Picker::supplied(None, "picker", cx));
        picker.update(cx, |picker, cx| {
            picker.insert_text("ab", cx);
            picker.confirm(cx);
            picker.insert_text("zz", cx);
            assert_eq!(picker.input.read(cx).text(), "ab");
        });
    }
}
