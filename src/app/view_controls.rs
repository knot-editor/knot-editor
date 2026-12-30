//! The labels, icons, checkboxes, buttons, and dropdowns of a layout's
//! controls member, laid out in a wrapping row.
//!
//! The controls hold no state of their own beyond focus and the text selected
//! in a selectable label: a click runs the item's command with the owner of
//! the layout as target, and the package sends the items again to change what
//! they show.

use gpui::{prelude::*, *};

use super::prepaint::PrepaintExt as _;
use knot_model::icons::{IconColor, IconDefinition, IconSource};
use knot_model::popup_list::Choice;
use knot_model::style::FontStyle;
use knot_protocol::{
    Command, CommandArgumentValue, FontFace, IconRef, TextStyle,
    arguments::{ArgumentValue, NamedTypes, ValueReader},
    contributions::FontWeight,
    declarations::{DecodeError, HostArguments},
};
use std::collections::HashMap;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use super::design_system;
use super::icons::{AppIcon, Spinner, ref_definition};
use super::running::track_index;
use super::theme::{color, theme};
use super::tooltip::tooltip;
use super::typography;
use super::view_layout::{RunCommand, toolbar_button_face};
use super::zoom;
use crate::app::convert::ThemePaint as _;

/// Where a controls row gathers its items: at its start, with buttons at its
/// end, or all at its center.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize, HostArguments)]
#[serde(rename_all = "camelCase")]
pub(crate) enum RowAlign {
    #[default]
    Start,
    Center,
}

/// One label, checkbox, button, or dropdown of a controls member.
#[derive(Clone, Debug, PartialEq, serde::Deserialize, HostArguments)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
#[argument(tag = "type", check = ControlItem::check)]
pub(crate) enum ControlItem {
    /// Text, muted unless its style gives a color.
    Label {
        text: LabelText,
        /// Times the size of interface text.
        #[serde(default)]
        size: Option<f32>,
        #[serde(default)]
        color: Option<String>,
        #[serde(default)]
        font_weight: Option<FontWeight>,
        #[serde(default)]
        font_style: Option<FontStyle>,
        #[serde(default)]
        #[argument(default)]
        underline: bool,
        /// The mouse selects its text, which Copy copies.
        #[serde(default)]
        #[argument(default)]
        selectable: bool,
    },
    /// An icon in its own colors or the surface's, `size` logical pixels
    /// square.
    Icon { icon: IconRef, size: f32 },
    Checkbox {
        label: String,
        #[serde(default)]
        #[argument(default)]
        checked: bool,
        command: String,
        #[serde(default)]
        #[argument(default)]
        arguments: CommandArgumentValue,
        #[serde(default)]
        tooltip: Option<String>,
        /// Has focus when the layout opens.
        #[serde(default)]
        #[argument(default)]
        focused: bool,
    },
    Button {
        /// The tooltip when the button has an icon.
        label: String,
        /// Drawn as an icon button in place of the label.
        #[serde(default)]
        icon: Option<IconRef>,
        /// Drawn as the main action.
        #[serde(default)]
        #[argument(default)]
        primary: bool,
        /// Dimmed, does nothing when clicked, and takes no focus.
        #[serde(default)]
        #[argument(default)]
        disabled: bool,
        command: String,
        #[serde(default)]
        #[argument(default)]
        arguments: CommandArgumentValue,
        /// Has focus when the layout opens.
        #[serde(default)]
        #[argument(default)]
        focused: bool,
    },
    /// An icon button whose click lists `options` under it; choosing one runs
    /// the command with the option's ID as the `choice` argument.
    Dropdown {
        /// The tooltip.
        label: String,
        icon: IconRef,
        command: String,
        /// An object, or null.
        #[serde(default)]
        #[argument(default)]
        arguments: CommandArgumentValue,
        options: Vec<DropdownOption>,
        /// Has focus when the layout opens.
        #[serde(default)]
        #[argument(default)]
        focused: bool,
    },
}

impl ControlItem {
    fn check(&self) -> Result<(), DecodeError> {
        let invalid = |field: &str, problem: &str| Err(DecodeError::invalid(problem).within(field));
        match self {
            Self::Label {
                size: Some(size), ..
            } if !(0.5..=4.).contains(size) => invalid("size", "must be from 0.5 to 4"),
            Self::Label {
                text: LabelText::Pieces(pieces),
                selectable: true,
                ..
            } if pieces.iter().any(|piece| piece.command.is_some()) => {
                invalid("selectable", "requires a label without links")
            }
            Self::Icon { size, .. } if !(8. ..=512.).contains(size) => {
                invalid("size", "must be from 8 to 512")
            }
            Self::Dropdown { arguments, .. } if !is_object_or_null(arguments) => {
                invalid("arguments", "must be an object")
            }
            _ => Ok(()),
        }
    }
}

/// Whether `arguments` can take a `choice`; see [`with_choice`].
pub(crate) fn is_object_or_null(arguments: &CommandArgumentValue) -> bool {
    matches!(
        arguments,
        CommandArgumentValue::Null | CommandArgumentValue::Object(_)
    )
}

/// One option of a dropdown.
#[derive(Clone, Debug, PartialEq, serde::Deserialize, HostArguments)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct DropdownOption {
    id: String,
    label: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    detail: Option<String>,
    #[serde(default)]
    #[argument(default)]
    selected: bool,
}

impl DropdownOption {
    fn choice(&self) -> Choice {
        Choice {
            id: self.id.clone(),
            label: self.label.clone(),
            description: self.description.clone(),
            detail: self.detail.clone(),
            selected: self.selected,
        }
    }
}

/// `arguments` with `choice` added.
pub(crate) fn with_choice(
    arguments: &CommandArgumentValue,
    choice: String,
) -> CommandArgumentValue {
    let mut object = match arguments {
        CommandArgumentValue::Object(object) => object.clone(),
        _ => Default::default(),
    };
    object.insert("choice".into(), CommandArgumentValue::String(choice));
    CommandArgumentValue::Object(object)
}

/// The text of a label: plain, or pieces in their own style.
#[derive(Clone, Debug, PartialEq, serde::Deserialize)]
#[serde(untagged)]
pub(crate) enum LabelText {
    Plain(String),
    Pieces(Vec<LabelPiece>),
}

impl ArgumentValue for LabelText {
    fn decode(reader: &mut dyn ValueReader) -> Result<Self, DecodeError> {
        if let Some(text) = reader.text() {
            return Ok(Self::Plain(text));
        }
        if reader.length().is_none() {
            return Err(DecodeError::invalid(
                "must be text or an array of { text } pieces",
            ));
        }
        Vec::decode(reader).map(Self::Pieces)
    }

    fn typescript(types: &mut NamedTypes) -> String {
        format!("string | {}", Vec::<LabelPiece>::typescript(types))
    }
}

/// A part of a label, styled over the label's own style.
#[derive(Clone, Debug, PartialEq, serde::Deserialize, HostArguments)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct LabelPiece {
    text: String,
    #[serde(default)]
    color: Option<String>,
    #[serde(default)]
    font_weight: Option<FontWeight>,
    #[serde(default)]
    font_style: Option<FontStyle>,
    #[serde(default)]
    underline: Option<bool>,
    #[serde(default)]
    strikethrough: Option<bool>,
    /// Drawn as a link; a click runs it.
    #[serde(default)]
    command: Option<String>,
    #[serde(default)]
    #[argument(default)]
    arguments: CommandArgumentValue,
    /// With options, a click lists them as a dropdown does, and the command
    /// runs with the chosen ID.
    #[serde(default)]
    options: Option<Vec<DropdownOption>>,
}

/// What clicking a link piece does.
#[derive(Clone)]
enum Link {
    Run(Command),
    Choose(ChoiceList),
}

impl LabelText {
    /// What each piece that has a command does, with its byte range in the
    /// whole text.
    fn links(
        &self,
        run: &RunCommand,
        owner: &WeakEntity<ControlsView>,
        index: usize,
    ) -> Vec<(std::ops::Range<usize>, Link)> {
        let Self::Pieces(pieces) = self else {
            return Vec::new();
        };
        let mut start = 0;
        let mut links = Vec::new();
        for piece in pieces {
            let range = start..start + piece.text.len();
            start = range.end;
            if let Some(command) = &piece.command {
                let link = match &piece.options {
                    Some(options) => Link::Choose(ChoiceList {
                        run: run.clone(),
                        owner: owner.clone(),
                        index,
                        command: command.clone(),
                        arguments: piece.arguments.clone(),
                        choices: options.iter().map(DropdownOption::choice).collect(),
                    }),
                    None => Link::Run(Command {
                        name: command.as_str().into(),
                        arguments: piece.arguments.clone(),
                    }),
                };
                links.push((range, link));
            }
        }
        links
    }

    /// The whole text.
    fn joined(&self) -> String {
        match self {
            Self::Plain(text) => text.clone(),
            Self::Pieces(pieces) => pieces.iter().map(|piece| piece.text.as_str()).collect(),
        }
    }

    /// Each piece's byte range in the whole text and its style over `base`.
    fn styles(&self, base: &TextStyle) -> Vec<(std::ops::Range<usize>, TextStyle)> {
        let Self::Pieces(pieces) = self else {
            return vec![(0..self.joined().len(), base.clone())];
        };
        let mut start = 0;
        pieces
            .iter()
            .map(|piece| {
                let range = start..start + piece.text.len();
                start = range.end;
                let link = piece.command.is_some();
                let style = TextStyle {
                    color: if link {
                        Some(color::TEXT_ACCENT.into())
                    } else {
                        piece.color.clone().or_else(|| base.color.clone())
                    },
                    font: FontFace {
                        weight: piece
                            .font_weight
                            .map(|weight| weight.0)
                            .or(base.font.weight),
                        italic: piece
                            .font_style
                            .map_or(base.font.italic, |style| style == FontStyle::Italic),
                    },
                    underline: link || piece.underline.unwrap_or(base.underline),
                    strikethrough: piece.strikethrough.unwrap_or(base.strikethrough),
                };
                (range, style)
            })
            .collect()
    }
}

/// A list of choices that opens under some bounds; choosing one runs
/// `command` with its ID as the `choice` argument, the control at `index`
/// showing it running. A dropdown and a link piece with options open it the
/// same way.
#[derive(Clone)]
struct ChoiceList {
    run: RunCommand,
    owner: WeakEntity<ControlsView>,
    index: usize,
    command: String,
    arguments: CommandArgumentValue,
    choices: Vec<Choice>,
}

impl ChoiceList {
    fn open(self, bounds: Bounds<Pixels>, handle: AnyWindowHandle, cx: &mut App) {
        let Self {
            run,
            owner,
            index,
            command,
            arguments,
            choices,
        } = self;
        let choose = move |choice: String, cx: &mut App| {
            let command = Command {
                name: command.as_str().into(),
                arguments: with_choice(&arguments, choice),
            };
            let completion = run.run(handle, command, cx);
            track_index(
                owner.clone(),
                index,
                completion,
                |this| &mut this.running,
                cx,
            );
        };
        cx.defer(move |cx| {
            crate::app::product::open_choice_dropdown(handle, bounds, choices, choose, cx)
        });
    }
}

impl ControlItem {
    /// Whether the item is a focus stop: a checkbox, a dropdown, or a button
    /// that is not disabled.
    fn takes_focus(&self) -> bool {
        match self {
            Self::Label { .. } | Self::Icon { .. } => false,
            Self::Checkbox { .. } | Self::Dropdown { .. } => true,
            Self::Button { disabled, .. } => !disabled,
        }
    }

    /// Whether the package gives the item focus when the layout opens.
    fn marked_focused(&self) -> bool {
        match self {
            Self::Label { .. } | Self::Icon { .. } => false,
            Self::Checkbox { focused, .. }
            | Self::Button { focused, .. }
            | Self::Dropdown { focused, .. } => *focused,
        }
    }

    fn is_button(&self) -> bool {
        matches!(self, Self::Button { .. } | Self::Dropdown { .. })
    }

    /// Whether the item draws as an icon: a dropdown, or a button with an
    /// icon.
    fn is_icon_button(&self) -> bool {
        matches!(
            self,
            Self::Dropdown { .. } | Self::Button { icon: Some(_), .. }
        )
    }

    /// Whether the item is a label with no size or style of its own.
    fn plain_label(&self) -> bool {
        matches!(
            self,
            Self::Label {
                size: None,
                color: None,
                font_weight: None,
                font_style: None,
                underline: false,
                ..
            }
        )
    }

    /// The command a click runs, a dropdown's without its choice; a label has
    /// none.
    fn command(&self) -> Option<Command> {
        let (Self::Checkbox {
            command, arguments, ..
        }
        | Self::Button {
            command, arguments, ..
        }
        | Self::Dropdown {
            command, arguments, ..
        }) = self
        else {
            return None;
        };
        Some(Command {
            name: command.as_str().into(),
            arguments: arguments.clone(),
        })
    }
}

/// The view of a controls member. It holds focus for one of its items at a
/// time, which draws a focus ring while the view has focus.
pub(crate) struct ControlsView {
    items: Vec<ControlItem>,
    align: RowAlign,
    /// Whether an item that does not fit moves to a new line; otherwise the
    /// labels share the width the other items leave.
    wrap: bool,
    run: RunCommand,
    /// The item whose command is running; the other controls wait for it.
    running: Option<usize>,
    focus: FocusHandle,
    /// The item that has focus while the view has it.
    selected: usize,
    /// Where each dropdown was last drawn, which its list opens under.
    anchors: Rc<RefCell<HashMap<usize, Bounds<Pixels>>>>,
    /// The text selected in a selectable label.
    selection: Option<LabelSelection>,
    /// The label a mouse drag is selecting in, until the button is released.
    dragging: Option<usize>,
    /// The text of each selectable label as last laid out, which the mouse
    /// hits.
    texts: Rc<RefCell<HashMap<usize, TextLayout>>>,
}

/// Text selected in the label at `item`, between byte offsets `anchor`, where
/// the drag began, and `head`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct LabelSelection {
    item: usize,
    anchor: usize,
    head: usize,
}

impl LabelSelection {
    fn range(&self) -> std::ops::Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }
}

/// The word around byte offset `index` of `text`: a run of letters, digits,
/// and underscores, or the one other character there.
fn word_at(text: &str, index: usize) -> std::ops::Range<usize> {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let Some(at) = text[index..].chars().next() else {
        return index..index;
    };
    if !word(at) {
        return index..index + at.len_utf8();
    }
    let start = text[..index]
        .char_indices()
        .rev()
        .take_while(|(_, c)| word(*c))
        .last()
        .map_or(index, |(start, _)| start);
    let end = text[index..]
        .char_indices()
        .find(|(_, c)| !word(*c))
        .map_or(text.len(), |(end, _)| index + end);
    start..end
}

/// `styles` with `background` behind the bytes of `selected`, splitting the
/// ranges it cuts.
fn with_selection(
    styles: Vec<(std::ops::Range<usize>, HighlightStyle)>,
    selected: std::ops::Range<usize>,
    background: Hsla,
) -> Vec<(std::ops::Range<usize>, HighlightStyle)> {
    let mut split = Vec::new();
    for (range, style) in styles {
        let inside = range.start.max(selected.start)..range.end.min(selected.end);
        if inside.is_empty() {
            split.push((range, style));
            continue;
        }
        if range.start < inside.start {
            split.push((range.start..inside.start, style));
        }
        let highlighted = HighlightStyle {
            background_color: Some(background),
            ..style
        };
        split.push((inside.clone(), highlighted));
        if inside.end < range.end {
            split.push((inside.end..range.end, style));
        }
    }
    split
}

/// What a key does to the focused control.
#[derive(Clone, Copy, PartialEq)]
enum Activation {
    /// Space: toggles a checkbox, presses a button, opens a dropdown.
    Space,
    /// Enter: presses a button, opens a dropdown.
    Enter,
    /// Down: opens a dropdown.
    Down,
}

/// Run `command` for the control at `index` of `owner` once the foreground is
/// free, showing it running until it finishes.
fn start(
    run: RunCommand,
    owner: WeakEntity<ControlsView>,
    index: usize,
    command: Command,
    handle: AnyWindowHandle,
    cx: &mut App,
) {
    cx.defer(move |cx| {
        let completion = run.run(handle, command, cx);
        track_index(owner, index, completion, |this| &mut this.running, cx);
    });
}

impl ControlsView {
    #[cfg(any(test, feature = "test-support"))]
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
    #[cfg(any(test, feature = "test-support"))]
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

    #[cfg(test)]
    pub(crate) fn running(&self) -> Option<usize> {
        self.running
    }

    pub(crate) fn new(
        items: Vec<ControlItem>,
        align: RowAlign,
        wrap: bool,
        run: RunCommand,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut view = Self {
            items: Vec::new(),
            align,
            wrap,
            run,
            running: None,
            focus: cx.focus_handle(),
            selected: 0,
            anchors: Rc::default(),
            selection: None,
            dragging: None,
            texts: Rc::default(),
        };
        view.set_items(items, align, wrap, cx);
        view
    }

    /// Show `items`, gathered as `align` says, in place of the current ones.
    /// Focus stays on the item of the same position while it still takes
    /// focus, else moves to the first item that does.
    pub(crate) fn set_items(
        &mut self,
        items: Vec<ControlItem>,
        align: RowAlign,
        wrap: bool,
        cx: &mut Context<Self>,
    ) {
        self.align = align;
        self.wrap = wrap;
        // A selection outlives the update while its label keeps its text.
        let text = |items: &[ControlItem], item: usize| match items.get(item) {
            Some(ControlItem::Label {
                text,
                selectable: true,
                ..
            }) => Some(text.joined()),
            _ => None,
        };
        if let Some(selection) = self.selection
            && text(&self.items, selection.item) != text(&items, selection.item)
        {
            self.selection = None;
            self.dragging = None;
        }
        self.items = items;
        if !self
            .items
            .get(self.selected)
            .is_some_and(ControlItem::takes_focus)
        {
            self.selected = self
                .items
                .iter()
                .position(ControlItem::takes_focus)
                .unwrap_or(0);
        }
        cx.notify();
    }

    /// Whether each item takes focus.
    pub(crate) fn stops(&self) -> Vec<bool> {
        self.items.iter().map(ControlItem::takes_focus).collect()
    }

    /// The item the package gives focus when the layout opens.
    pub(crate) fn marked_focused(&self) -> Option<usize> {
        self.items
            .iter()
            .position(|item| item.takes_focus() && item.marked_focused())
    }

    /// The text selected in a selectable label, unless empty.
    pub(crate) fn selected_text(&self) -> Option<String> {
        let selection = self.selection?;
        let ControlItem::Label { text, .. } = self.items.get(selection.item)? else {
            return None;
        };
        let text = text.joined();
        let selected = text.get(selection.range())?;
        (!selected.is_empty()).then(|| selected.to_owned())
    }

    /// Copy the selected text for Copy; declines any other command, and Copy
    /// with no text selected.
    pub(crate) fn handle_command(
        &self,
        command: &Command,
        cx: &mut App,
    ) -> super::commands::dispatch::CommandClaim {
        use super::commands::dispatch::{COPY_COMMAND, CommandClaim};
        match self.selected_text() {
            Some(text) if command.name.as_ref() == COPY_COMMAND => {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                CommandClaim::Finished(knot_protocol::CommandOutcome::Completed)
            }
            _ => CommandClaim::Declined,
        }
    }

    /// The byte offset of the label `item`'s text under `position`.
    fn text_index(&self, item: usize, position: Point<Pixels>) -> Option<usize> {
        let texts = self.texts.borrow();
        let index = texts.get(&item)?.index_for_position(position);
        Some(index.unwrap_or_else(|nearest| nearest))
    }

    /// Start selecting in the selectable label `item` for a press at
    /// `event`'s position: a caret for a click, the word for a double click,
    /// and the whole label for a triple click. The row takes focus, on the
    /// label, so Copy reaches it.
    fn begin_selection(
        &mut self,
        item: usize,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ControlItem::Label { text, .. }) = self.items.get(item) else {
            return;
        };
        let Some(index) = self.text_index(item, event.position) else {
            return;
        };
        let text = text.joined();
        let range = match event.click_count {
            0 | 1 => index..index,
            2 => word_at(&text, index),
            _ => 0..text.len(),
        };
        self.selection = Some(LabelSelection {
            item,
            anchor: range.start,
            head: range.end,
        });
        self.dragging = Some(item);
        self.selected = item;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Move the end of the selection being dragged to `position`.
    fn extend_selection(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(item) = self.dragging else {
            return;
        };
        let Some(index) = self.text_index(item, position) else {
            return;
        };
        if let Some(selection) = &mut self.selection
            && selection.head != index
        {
            selection.head = index;
            cx.notify();
        }
    }

    /// The item that has focus while the view has it.
    pub(crate) fn selected(&self) -> usize {
        self.selected
    }

    pub(crate) fn select(&mut self, item: usize, cx: &mut Context<Self>) {
        if self.selected != item {
            self.selected = item;
            cx.notify();
        }
    }

    /// Act on a key typed while the view has focus: Space, Enter, or Down on
    /// the focused item, in the window `handle`. False for any other key, or
    /// a key the item does not take.
    pub(crate) fn key_down(
        &mut self,
        keystroke: &crate::app::keys::Keystroke,
        handle: AnyWindowHandle,
        cx: &mut Context<Self>,
    ) -> bool {
        if keystroke.modifiers.modified() {
            return false;
        }
        let activation = match keystroke.key.as_str() {
            "space" => Activation::Space,
            "enter" => Activation::Enter,
            "down" => Activation::Down,
            _ => return false,
        };
        let index = self.selected;
        let Some(item) = self.items.get(index) else {
            return false;
        };
        let takes = match item {
            ControlItem::Label { .. } | ControlItem::Icon { .. } => false,
            ControlItem::Checkbox { .. } => activation == Activation::Space,
            ControlItem::Button { .. } => activation != Activation::Down,
            ControlItem::Dropdown { .. } => true,
        };
        if !takes {
            return false;
        }
        // Whether the command is available asks the window, which is busy
        // routing this key.
        let owner = cx.weak_entity();
        cx.defer(move |cx| {
            owner
                .update(cx, |view, cx| view.activate(index, handle, cx))
                .ok();
        });
        true
    }

    /// Run the control at `index` as a click would, unless it is disabled or
    /// unavailable or a control's command runs.
    fn activate(&mut self, index: usize, handle: AnyWindowHandle, cx: &mut Context<Self>) {
        let Some(item) = self.items.get(index) else {
            return;
        };
        let blocked = item.command().is_some_and(|command| {
            self.run
                .unavailable(handle, cx)
                .contains(command.name.as_ref())
        });
        let disabled = matches!(item, ControlItem::Button { disabled: true, .. });
        if blocked || disabled || self.running.is_some() {
            return;
        }
        let owner = cx.weak_entity();
        match item {
            ControlItem::Dropdown {
                command,
                arguments,
                options,
                ..
            } => {
                let bounds = self
                    .anchors
                    .borrow()
                    .get(&index)
                    .copied()
                    .unwrap_or_default();
                ChoiceList {
                    run: self.run.clone(),
                    owner,
                    index,
                    command: command.clone(),
                    arguments: arguments.clone(),
                    choices: options.iter().map(DropdownOption::choice).collect(),
                }
                .open(bounds, handle, cx);
            }
            _ => {
                if let Some(command) = item.command() {
                    start(self.run.clone(), owner, index, command, handle, cx);
                }
            }
        }
    }
}

impl Focusable for ControlsView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for ControlsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let running = self.running;
        let owner = cx.weak_entity();
        let unavailable = self.run.unavailable(window.window_handle(), cx);
        let ringed = self
            .focus
            .is_focused(window)
            .then_some(self.selected)
            .filter(|index| self.items.get(*index).is_some_and(ControlItem::takes_focus));
        let items = self.items.iter().enumerate().map(|(index, item)| {
            let dropdown_owner = owner.clone();
            let link_owner = owner.clone();
            let (run, command, owner) = (self.run.clone(), item.command(), owner.clone());
            let click = move |window: &mut Window, cx: &mut App| {
                if let Some(command) = command.clone() {
                    start(
                        run.clone(),
                        owner.clone(),
                        index,
                        command,
                        window.window_handle(),
                        cx,
                    );
                }
            };
            let started = running == Some(index);
            let blocked = item
                .command()
                .is_some_and(|command| unavailable.contains(command.name.as_ref()));
            let control = match item {
                ControlItem::Label {
                    text,
                    size,
                    color: key,
                    font_weight,
                    font_style,
                    underline,
                    selectable,
                } => {
                    let base = TextStyle {
                        color: Some(key.clone().unwrap_or_else(|| color::TEXT_MUTED.into())),
                        font: FontFace {
                            weight: font_weight.map(|weight| weight.0),
                            italic: *font_style == Some(FontStyle::Italic),
                        },
                        underline: *underline,
                        strikethrough: false,
                    };
                    let theme = theme(cx);
                    let mut styles = text
                        .styles(&base)
                        .into_iter()
                        .map(|(range, style)| (range, theme.paint_text_style(&style)))
                        .collect::<Vec<_>>();
                    if let Some(selection) = self.selection.filter(|selection| {
                        *selectable && selection.item == index && selection.anchor != selection.head
                    }) {
                        styles = with_selection(
                            styles,
                            selection.range(),
                            theme.paint_color(color::EDITOR_SELECTION),
                        );
                    }
                    let styled = StyledText::new(text.joined()).with_highlights(styles);
                    let links = text.links(&self.run, &link_owner, index);
                    let anchor = Rc::new(Cell::new(Bounds::default()));
                    let text = if *selectable {
                        self.texts
                            .borrow_mut()
                            .insert(index, styled.layout().clone());
                        let owner = link_owner.clone();
                        div()
                            .cursor(CursorStyle::IBeam)
                            .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                                owner
                                    .update(cx, |view, cx| {
                                        view.begin_selection(index, event, window, cx)
                                    })
                                    .ok();
                            })
                            .child(styled)
                            .into_any_element()
                    } else if links.is_empty() {
                        styled.into_any_element()
                    } else {
                        let (ranges, links): (Vec<_>, Vec<_>) = links.into_iter().unzip();
                        let (run, owner) = (self.run.clone(), link_owner.clone());
                        let busy = running.is_some();
                        let unavailable = unavailable.clone();
                        let anchor = anchor.clone();
                        InteractiveText::new(("control-text", index), styled)
                            .on_click(ranges, move |which, window, cx| {
                                let (run, owner) = (run.clone(), owner.clone());
                                match links[which].clone() {
                                    Link::Run(command) => {
                                        if busy || unavailable.contains(command.name.as_ref()) {
                                            return;
                                        }
                                        start(
                                            run,
                                            owner,
                                            index,
                                            command,
                                            window.window_handle(),
                                            cx,
                                        );
                                    }
                                    Link::Choose(list) => {
                                        if busy || unavailable.contains(list.command.as_str()) {
                                            return;
                                        }
                                        list.open(anchor.get(), window.window_handle(), cx);
                                    }
                                }
                            })
                            .into_any_element()
                    };
                    div()
                        .when_some(*size, |label, size| {
                            label.text_size(zoom::rems(size * typography::TEXT_SIZE))
                        })
                        .on_prepaint(move |painted, _, _| anchor.set(painted))
                        .child(text)
                        .into_any_element()
                }
                ControlItem::Icon { icon, size } => div()
                    .flex_none()
                    .text_size(zoom::rems(*size))
                    .child(AppIcon::new(ref_definition(icon, false, cx)))
                    .into_any_element(),
                ControlItem::Checkbox {
                    label,
                    checked,
                    tooltip,
                    ..
                } => {
                    let disabled = blocked || running.is_some();
                    let checkbox = checkbox(index, label, *checked, disabled, cx)
                        .when(!disabled, |checkbox| {
                            checkbox.on_click(move |_, window, cx| click(window, cx))
                        })
                        .when_some(tooltip.clone(), |checkbox, text| {
                            checkbox.tooltip(super::tooltip::tooltip(text))
                        });
                    div()
                        .flex()
                        .items_center()
                        .gap(zoom::rems(design_system::controls::SPINNER_GAP))
                        .child(checkbox)
                        .when(started, |row| row.child(Spinner))
                        .into_any_element()
                }
                ControlItem::Button {
                    label,
                    icon: Some(icon),
                    disabled,
                    ..
                } => {
                    let disabled = *disabled || blocked || (running.is_some() && !started);
                    icon_button(index, label, icon, disabled, started, cx)
                        .when(!disabled && !started, |button| {
                            button.on_click(move |_, window, cx| click(window, cx))
                        })
                        .into_any_element()
                }
                ControlItem::Dropdown {
                    label,
                    icon,
                    command,
                    arguments,
                    options,
                    ..
                } => {
                    let disabled = blocked || (running.is_some() && !started);
                    let anchors = self.anchors.clone();
                    let list = ChoiceList {
                        run: self.run.clone(),
                        owner: dropdown_owner,
                        index,
                        command: command.clone(),
                        arguments: arguments.clone(),
                        choices: options.iter().map(DropdownOption::choice).collect(),
                    };
                    let open = {
                        let anchors = anchors.clone();
                        move |window: &mut Window, cx: &mut App| {
                            let bounds = anchors.borrow().get(&index).copied().unwrap_or_default();
                            list.clone().open(bounds, window.window_handle(), cx)
                        }
                    };
                    icon_button(index, label, icon, disabled, started, cx)
                        .on_prepaint(move |painted, _, _| {
                            anchors.borrow_mut().insert(index, painted);
                        })
                        .when(!disabled && !started, |button| {
                            button.on_click(move |_, window, cx| open(window, cx))
                        })
                        .into_any_element()
                }
                ControlItem::Button {
                    label,
                    primary,
                    disabled,
                    ..
                } => {
                    let disabled = *disabled || blocked || (running.is_some() && !started);
                    button(index, label, *primary, disabled || started, cx)
                        .when(started && !*primary, |button| {
                            button.opacity(design_system::opacity::BUSY)
                        })
                        .when(started, |button| {
                            button.child(
                                div()
                                    .debug_selector(move || format!("control-spinner-{index}"))
                                    .child(Spinner),
                            )
                        })
                        .when(!disabled && !started, |button| {
                            button.on_click(move |_, window, cx| click(window, cx))
                        })
                        .into_any_element()
                }
            };
            let slot = div()
                .relative()
                .debug_selector(move || format!("control-{index}"))
                .child(control)
                .when(ringed == Some(index), |slot| slot.child(focus_ring(cx)));
            (item.is_icon_button(), slot)
        });
        // Buttons gather at the right of the row, after the options, unless
        // the row is centered; icon buttons side by side are spaced as in a
        // toolbar.
        let center = self.align == RowAlign::Center;
        let wrap = self.wrap;
        let mut children: Vec<AnyElement> = Vec::new();
        let mut icons: Option<Div> = None;
        let mut buttons_started = false;
        for ((icon, slot), item) in items.zip(&self.items) {
            let first_button = item.is_button() && !buttons_started && !center;
            buttons_started |= item.is_button();
            if icon {
                let cluster = icons.take().unwrap_or_else(|| {
                    div()
                        .flex()
                        .items_center()
                        .flex_none()
                        .gap(zoom::rems(design_system::toolbar::GAP))
                        .when(first_button, |cluster| cluster.ml_auto())
                });
                icons = Some(cluster.child(slot));
                continue;
            }
            children.extend(icons.take().map(IntoElement::into_any_element));
            let slot = match item {
                ControlItem::Label { .. } if !wrap => slot.flex_1().min_w_0(),
                _ if !wrap => slot.flex_none(),
                _ => slot,
            };
            let slot = if first_button { slot.ml_auto() } else { slot };
            children.push(slot.into_any_element());
        }
        let ends_with_icons = icons.is_some();
        children.extend(icons.map(IntoElement::into_any_element));
        let header = wrap && is_header(&self.items);
        div()
            .debug_selector(|| "controls".to_owned())
            .track_focus(&self.focus)
            // A click runs a control without moving focus to it.
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            // A press anywhere drops the selection; one on a selectable label
            // then starts a new one.
            .capture_any_mouse_down(cx.listener(|this, _, _, cx| {
                this.dragging = None;
                if this.selection.take().is_some() {
                    cx.notify();
                }
            }))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                if event.pressed_button == Some(MouseButton::Left) {
                    this.extend_selection(event.position, cx);
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.dragging = None),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.dragging = None),
            )
            .text_size(zoom::rems(design_system::controls::TEXT_SIZE))
            .pl(zoom::rems(design_system::controls::EDGE_PADDING))
            .pr(zoom::rems(if ends_with_icons {
                design_system::toolbar::EDGE_PADDING
            } else {
                design_system::controls::EDGE_PADDING
            }))
            .when(header, |row| {
                row.h(zoom::rems(design_system::controls::HEADER_HEIGHT))
            })
            .flex()
            .flex_row()
            .map(|row| {
                if wrap {
                    row.flex_wrap().items_center()
                } else {
                    row.items_start()
                }
            })
            .when(center, |row| row.justify_center())
            .gap(zoom::rems(design_system::controls::GAP))
            .when(!header, |row| {
                row.pt(zoom::rems(design_system::controls::PADDING_TOP))
                    .pb(zoom::rems(design_system::controls::PADDING_BOTTOM))
            })
            .children(children)
    }
}

/// The ring around the focused control, outside its bounds.
fn focus_ring(cx: &App) -> Div {
    use design_system::focus_ring as tokens;
    let offset = zoom::rems(-tokens::OFFSET);
    div()
        .absolute()
        .top(offset)
        .bottom(offset)
        .left(offset)
        .right(offset)
        .border(zoom::rems(tokens::WIDTH))
        .rounded(zoom::rems(tokens::RADIUS))
        .border_color(theme(cx).paint_color(color::INPUT_FOCUSED_BORDER))
}

/// Whether a row of `items` is a header, drawn as small muted text: plain
/// labels, with icon buttons or not.
fn is_header(items: &[ControlItem]) -> bool {
    items.iter().any(ControlItem::plain_label)
        && items
            .iter()
            .all(|item| item.plain_label() || item.is_icon_button())
}

/// A labeled button in the theme's button colors, or its primary button
/// colors for the main action of a row; faded and inert while `disabled`.
fn button(index: usize, label: &str, primary: bool, disabled: bool, cx: &App) -> Stateful<Div> {
    let theme = theme(cx);
    let (background, hover, foreground) = if primary {
        (
            color::BUTTON_PRIMARY_BACKGROUND,
            color::BUTTON_PRIMARY_HOVER_BACKGROUND,
            color::BUTTON_PRIMARY_FOREGROUND,
        )
    } else {
        (
            color::BUTTON_BACKGROUND,
            color::BUTTON_HOVER_BACKGROUND,
            color::TEXT,
        )
    };
    let hover = theme.paint_color(hover);
    div()
        .id(("control", index))
        .h(zoom::rems(design_system::controls::BUTTON_HEIGHT))
        .px(zoom::rems(design_system::controls::BUTTON_PADDING))
        .flex()
        .items_center()
        .gap(zoom::rems(design_system::controls::BUTTON_GAP))
        .rounded(zoom::rems(design_system::controls::BUTTON_RADIUS))
        .bg(theme.paint_color(background))
        .text_color(theme.paint_color(foreground))
        .font_weight(design_system::controls::BUTTON_WEIGHT)
        .child(label.to_owned())
        .when(disabled, |button| {
            button.opacity(design_system::opacity::DISABLED)
        })
        .when(!disabled, |button| {
            button.cursor_pointer().hover(|style| style.bg(hover))
        })
}

/// A box, filled with a check mark in the primary button colors when
/// `checked`, and its label; faded while `disabled`.
fn checkbox(index: usize, label: &str, checked: bool, disabled: bool, cx: &App) -> Stateful<Div> {
    use design_system::checkbox as tokens;
    let theme = theme(cx);
    let mark = IconDefinition {
        source: IconSource::Lucide("check".to_owned()),
        color: IconColor::Key(color::BUTTON_PRIMARY_FOREGROUND.to_owned()),
    };
    let indicator = div()
        .size(zoom::rems(tokens::BOX_SIZE))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(zoom::rems(tokens::RADIUS))
        .border(zoom::rems(design_system::size::LINE))
        .text_size(zoom::rems(tokens::MARK_SIZE))
        .map(|indicator| {
            if checked {
                let primary = theme.paint_color(color::BUTTON_PRIMARY_BACKGROUND);
                indicator
                    .bg(primary)
                    .border_color(primary)
                    .child(AppIcon::new(mark))
            } else {
                indicator
                    .bg(theme.paint_color(color::INPUT_BACKGROUND))
                    .border_color(theme.paint_color(color::TEXT_MUTED))
            }
        })
        .when(disabled, |indicator| {
            indicator.opacity(design_system::opacity::MUTED)
        });
    div()
        .id(("control", index))
        .flex()
        .items_center()
        .gap(zoom::rems(tokens::GAP))
        .text_color(theme.paint_color(if disabled {
            color::TEXT_MUTED
        } else {
            color::TEXT
        }))
        .child(indicator)
        .child(label.to_owned())
        .when(!disabled, |checkbox| checkbox.cursor_pointer())
}

/// A toolbar-style button showing `icon`, or a spinner once `started`.
fn icon_button(
    index: usize,
    label: &str,
    icon: &IconRef,
    disabled: bool,
    started: bool,
    cx: &App,
) -> Stateful<Div> {
    toolbar_button_face(div().id(("control", index)), false, disabled, false, cx)
        .child(if started {
            Spinner.into_any_element()
        } else {
            AppIcon::new(ref_definition(icon, false, cx)).into_any_element()
        })
        .tooltip(tooltip(label.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::{ControlItem, Link, TextStyle, is_header, with_selection, word_at};

    #[test]
    fn a_word_is_a_run_of_word_characters_or_one_other_character() {
        let text = "Commit 1a2b_3c, ok";
        assert_eq!(word_at(text, 0), 0..6);
        assert_eq!(word_at(text, 3), 0..6);
        assert_eq!(word_at(text, 10), 7..14);
        assert_eq!(word_at(text, 6), 6..7);
        assert_eq!(word_at(text, 14), 14..15);
        assert_eq!(word_at(text, text.len()), text.len()..text.len());
    }

    #[test]
    fn a_selection_splits_the_styles_it_cuts_and_keeps_their_style() {
        let style = |weight: f32| gpui::HighlightStyle {
            font_weight: Some(gpui::FontWeight(weight)),
            ..Default::default()
        };
        let background = gpui::Hsla::default();
        let selected = |weight: f32| gpui::HighlightStyle {
            background_color: Some(background),
            ..style(weight)
        };
        let split = with_selection(
            vec![
                (0..4, style(400.)),
                (4..8, style(700.)),
                (8..10, style(400.)),
            ],
            2..6,
            background,
        );
        assert_eq!(
            split,
            [
                (0..2, style(400.)),
                (2..4, selected(400.)),
                (4..6, selected(700.)),
                (6..8, style(700.)),
                (8..10, style(400.)),
            ]
        );
    }

    fn items(json: &str) -> Vec<ControlItem> {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn plain_labels_with_or_without_icon_buttons_are_a_header() {
        let label = r#"{ "type": "label", "text": [{ "text": "to " }, { "text": "knot", "fontWeight": 700 }] }"#;
        let dropdown = r#"{ "type": "dropdown", "label": "Pick", "icon": "file", "command": "c", "options": [] }"#;
        let icon = r#"{ "type": "button", "label": "Go", "icon": "file", "command": "c" }"#;
        let button = r#"{ "type": "button", "label": "Go", "command": "c" }"#;
        let styled = r#"{ "type": "label", "text": "Knot", "size": 2 }"#;
        assert!(is_header(&items(&format!("[{label}]"))));
        assert!(is_header(&items(&format!("[{label}, {dropdown}, {icon}]"))));
        assert!(!is_header(&items(&format!("[{label}, {button}]"))));
        assert!(!is_header(&items(&format!("[{styled}]"))));
        assert!(!is_header(&items(&format!("[{dropdown}]"))));
    }

    #[test]
    fn a_piece_with_a_command_is_a_link() {
        let item: ControlItem = serde_json::from_str(
            r#"{ "type": "label", "text": [{ "text": "to " }, { "text": "knöt", "command": "c", "arguments": { "a": 1 } }] }"#,
        )
        .unwrap();
        let ControlItem::Label { text, .. } = item else {
            panic!("a label");
        };
        let links = text.links(
            &crate::app::view_layout::ignore_commands(),
            &gpui::WeakEntity::new_invalid(),
            0,
        );
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].0, 3..8);
        assert!(matches!(&links[0].1, Link::Run(command) if command.name.as_ref() == "c"));
        let styles = text.styles(&TextStyle::default());
        assert!(styles[1].1.underline && !styles[0].1.underline);
    }

    #[test]
    fn label_pieces_style_their_ranges_over_the_labels_style() {
        let item: ControlItem = serde_json::from_str(
            r#"{ "type": "label", "text": [{ "text": "to " }, { "text": "knöt", "fontWeight": 700, "color": "text" }, { "text": " on" }], "underline": true }"#,
        )
        .unwrap();
        let ControlItem::Label { text, .. } = item else {
            panic!("a label");
        };
        assert_eq!(text.joined(), "to knöt on");
        let base = TextStyle {
            color: Some("muted".into()),
            underline: true,
            ..TextStyle::default()
        };
        let styles = text.styles(&base);
        let ranges: Vec<_> = styles.iter().map(|(range, _)| range.clone()).collect();
        assert_eq!(ranges, [0..3, 3..8, 8..11]);
        assert_eq!(styles[0].1, base);
        assert_eq!(styles[1].1.color.as_deref(), Some("text"));
        assert_eq!(styles[1].1.font.weight, Some(700));
        assert!(styles[1].1.underline);
    }
}
