//! The checkboxes and buttons of a layout's controls member, laid out in a
//! wrapping row.
//!
//! The controls hold no state of their own: a click runs the item's command
//! with the owner of the layout as target, and the package sends the items
//! again to change what they show.

use gpui::{prelude::*, *};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::checkbox::Checkbox;
use gpui_component::{Disableable as _, Sizable as _};
use knot_model::style::FontStyle;
use knot_protocol::{Command, CommandArgumentValue, FontFace, TextStyle};

use super::icons::Spinner;
use super::running::track_index;
use super::theme::{color, theme};
use super::typography;
use super::view_layout::RunCommand;
use super::zoom;
use crate::app::convert::ThemePaint as _;

/// One checkbox or button of a controls member.
#[derive(Clone, Debug, PartialEq, serde::Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum ControlItem {
    /// Text, muted unless its style gives a color.
    Label {
        text: String,
        /// Times the size of interface text.
        #[serde(default)]
        size: Option<f32>,
        #[serde(default)]
        color: Option<String>,
        #[serde(default)]
        font_weight: Option<u16>,
        #[serde(default)]
        font_style: Option<FontStyle>,
        #[serde(default)]
        underline: bool,
    },
    Checkbox {
        label: String,
        #[serde(default)]
        checked: bool,
        command: String,
        #[serde(default = "no_arguments")]
        arguments: CommandArgumentValue,
        #[serde(default)]
        tooltip: Option<String>,
    },
    Button {
        label: String,
        /// Drawn as the main action.
        #[serde(default)]
        primary: bool,
        /// Dimmed, and does nothing when clicked.
        #[serde(default)]
        disabled: bool,
        command: String,
        #[serde(default = "no_arguments")]
        arguments: CommandArgumentValue,
    },
}

fn no_arguments() -> CommandArgumentValue {
    CommandArgumentValue::Null
}

impl ControlItem {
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

    /// The command a click runs; a label has none.
    fn command(&self) -> Option<Command> {
        let (Self::Checkbox {
            command, arguments, ..
        }
        | Self::Button {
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

/// The view of a controls member.
pub(crate) struct ControlsView {
    items: Vec<ControlItem>,
    run: RunCommand,
    /// The item whose command is running; the other controls wait for it.
    running: Option<usize>,
}

impl ControlsView {
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn labels(&self) -> Vec<String> {
        self.items
            .iter()
            .filter_map(|item| match item {
                ControlItem::Label { text, .. } => Some(text.clone()),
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

    pub(crate) fn new(items: Vec<ControlItem>, run: RunCommand) -> Self {
        Self {
            items,
            run,
            running: None,
        }
    }
}

impl Render for ControlsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let running = self.running;
        let owner = cx.weak_entity();
        let unavailable = self.run.unavailable(window.window_handle(), cx);
        let items = self.items.iter().enumerate().map(|(index, item)| {
            let (run, command, owner) = (self.run.clone(), item.command(), owner.clone());
            let click = move |window: &mut Window, cx: &mut App| {
                let handle = window.window_handle();
                let (run, Some(command), owner) = (run.clone(), command.clone(), owner.clone())
                else {
                    return;
                };
                cx.defer(move |cx| {
                    let completion = run.run(handle, command, cx);
                    track_index(owner, index, completion, |this| &mut this.running, cx);
                });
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
                } => {
                    let style = theme(cx).paint_text_style(&TextStyle {
                        color: Some(key.clone().unwrap_or_else(|| color::TEXT_MUTED.into())),
                        font: FontFace {
                            weight: *font_weight,
                            italic: *font_style == Some(FontStyle::Italic),
                        },
                        underline: *underline,
                        strikethrough: false,
                    });
                    let text =
                        StyledText::new(text.clone()).with_highlights([(0..text.len(), style)]);
                    div()
                        .when_some(*size, |label, size| {
                            label.text_size(zoom::rems(size * typography::TEXT_SIZE))
                        })
                        .child(text)
                        .into_any_element()
                }
                ControlItem::Checkbox {
                    label,
                    checked,
                    tooltip,
                    ..
                } => {
                    let checkbox = Checkbox::new(("control", index))
                        .small()
                        .label(label.clone())
                        .checked(*checked)
                        .disabled(blocked || running.is_some())
                        .on_click(move |_, window, cx| click(window, cx));
                    let checkbox = match tooltip {
                        Some(tooltip) => checkbox.tooltip(tooltip.clone()),
                        None => checkbox,
                    };
                    div()
                        .flex()
                        .items_center()
                        .gap(zoom::rems(4.))
                        .child(checkbox)
                        .when(started, |row| row.child(Spinner))
                        .into_any_element()
                }
                ControlItem::Button {
                    label,
                    primary,
                    disabled,
                    ..
                } => {
                    let button = Button::new(("control", index))
                        .small()
                        .label(label.clone())
                        .disabled(*disabled || blocked || (running.is_some() && !started))
                        .when(started, |button| {
                            button.opacity(0.7).child(
                                div()
                                    .debug_selector(move || format!("control-spinner-{index}"))
                                    .child(Spinner),
                            )
                        })
                        .on_click(move |_, window, cx| {
                            if !started {
                                click(window, cx);
                            }
                        });
                    if *primary { button.primary() } else { button }.into_any_element()
                }
            };
            // Buttons gather at the right of the row, after the options.
            let first_button = matches!(item, ControlItem::Button { .. })
                && !self.items[..index]
                    .iter()
                    .any(|item| matches!(item, ControlItem::Button { .. }));
            let slot = div().debug_selector(move || format!("control-{index}"));
            if first_button { slot.ml_auto() } else { slot }.child(control)
        });
        // A row of only labels is a header: small muted text over a hairline.
        let header = self.items.iter().all(ControlItem::plain_label);
        div()
            .when(header, |row| {
                row.text_xs()
                    .h(zoom::rems(22.))
                    .px(zoom::rems(10.))
                    .border_b_1()
                    .border_color(theme(cx).paint_color(color::BORDER))
            })
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(zoom::rems(8.))
            .when(!header, |row| row.px(zoom::rems(8.)).py(zoom::rems(4.)))
            .children(items)
    }
}
