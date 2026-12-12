//! The bars an editor shows above its text: the text fields behind each
//! bar's fields, focus between them and the text, edit notifications, and
//! painting. What each bar shows and which field has focus is
//! [`EditorBars`](knot_model::editor::bars::EditorBars) state.

use knot_model::editor::bars::{BarCommand, BarFieldRef, BarSpec, EditorBar};
use knot_model::input_history::Recall;
use knot_protocol::ExtensionKey;
use knot_protocol::IconRef;

use super::*;
use crate::app::convert::ThemePaint as _;
use crate::app::design_system;
use crate::app::text_input::{TextInput, TextInputEvent};
use crate::app::zoom;

/// A field's text, typed by the user, changed in `owner`'s bar `bar`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct BarFieldEdited {
    pub owner: ExtensionKey,
    pub bar: String,
}

impl EventEmitter<BarFieldEdited> for Editor {}

/// The text field behind one bar field.
pub(super) struct BarInput {
    field: BarFieldRef,
    input: Entity<TextInput>,
    /// Changes the editor made itself and still to come back from the field,
    /// which are not edits to report.
    quiet: usize,
    /// Where Up and Down stand in the field's history.
    recall: Recall,
    _subscription: Subscription,
}

impl Editor {
    /// Open `owner`'s bar `id` below the others, or replace what it shows in
    /// place. A field that stays keeps its text; a new one starts with the
    /// spec's.
    pub(crate) fn open_bar(
        &mut self,
        owner: ExtensionKey,
        id: &str,
        spec: BarSpec,
        cx: &mut Context<Self>,
    ) {
        self.state.bars_mut().open(owner, id, spec);
        self.sync_bar_inputs(cx);
    }

    /// Close `owner`'s bar `id`; false when it has none.
    pub(crate) fn close_bar(
        &mut self,
        owner: ExtensionKey,
        id: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        let closed = self.state.bars_mut().close(owner, id);
        self.sync_bar_inputs(cx);
        closed
    }

    /// Give `field` the editor's focus, first replacing its text with `text`
    /// selected; false when no open bar has the field.
    pub(crate) fn focus_bar_field(
        &mut self,
        field: BarFieldRef,
        text: Option<String>,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.state.bars_mut().focus_field(field.clone()) {
            return false;
        }
        if let Some(text) = text
            && let Some(bar_input) = self.bar_inputs.iter_mut().find(|bar| bar.field == field)
        {
            bar_input.quiet += 1;
            bar_input.input.update(cx, |input, cx| {
                input.set_text(text, cx);
                input.select_range(0..usize::MAX, cx);
            });
        }
        cx.notify();
        true
    }

    /// Return the editor's focus from a bar field to the text.
    pub(crate) fn focus_text(&mut self, cx: &mut Context<Self>) {
        if self.state.bars().focused().is_some() {
            self.state.bars_mut().focus_text();
            cx.notify();
        }
    }

    /// Replace the focused field's text with its previous (`older`) or next
    /// history entry; false when the field has no history to step through.
    pub(crate) fn recall_bar_history(&mut self, older: bool, cx: &mut Context<Self>) -> bool {
        let Some(focused) = self.state.bars().focused().cloned() else {
            return false;
        };
        let Some(history) = self
            .state
            .bars()
            .get(focused.owner, &focused.bar)
            .and_then(|bar| bar.spec.fields.iter().find(|f| f.id == focused.field))
            .map(|field| field.history.clone())
            .filter(|history| !history.is_empty())
        else {
            return false;
        };
        let Some(bar_input) = self.bar_inputs.iter_mut().find(|bar| bar.field == focused) else {
            return false;
        };
        let text = bar_input.input.read(cx).text().to_string();
        let recalled = if older {
            bar_input.recall.previous(&history, &text)
        } else {
            bar_input.recall.next(&history, &text)
        };
        if let Some(recalled) = recalled {
            bar_input
                .input
                .update(cx, |input, cx| input.set_text(recalled, cx));
        }
        true
    }

    /// Move the editor's focus to the next or previous bar field.
    pub(crate) fn focus_adjacent_bar_field(&mut self, forward: bool, cx: &mut Context<Self>) {
        self.state.bars_mut().focus_adjacent(forward);
        cx.notify();
    }

    /// The text field of the bar field with the editor's focus.
    pub(crate) fn focused_bar_input(&self) -> Option<&Entity<TextInput>> {
        let focused = self.state.bars().focused()?;
        self.bar_input(focused)
    }

    pub(crate) fn bar_input(&self, field: &BarFieldRef) -> Option<&Entity<TextInput>> {
        self.bar_inputs
            .iter()
            .find(|bar| &bar.field == field)
            .map(|bar| &bar.input)
    }

    /// The text of each field of `owner`'s bar `id`, in order; `None` when it
    /// has no such bar.
    pub(crate) fn bar_field_texts(
        &self,
        owner: ExtensionKey,
        id: &str,
        cx: &App,
    ) -> Option<Vec<(String, String)>> {
        let bar = self.state.bars().get(owner, id)?;
        Some(
            bar.spec
                .fields
                .iter()
                .map(|field| {
                    let reference = BarFieldRef::new(owner, id, field.id.clone());
                    let text = self
                        .bar_input(&reference)
                        .map(|input| input.read(cx).text().to_owned())
                        .unwrap_or_default();
                    (field.id.clone(), text)
                })
                .collect(),
        )
    }

    /// Give every open bar field a text field and drop the rest, then apply
    /// placeholders and notify.
    pub(super) fn sync_bar_inputs(&mut self, cx: &mut Context<Self>) {
        let fields = self.state.bars().fields().collect::<Vec<_>>();
        self.bar_inputs
            .retain(|bar_input| fields.contains(&bar_input.field));
        for field in fields {
            let (placeholder, text) = self
                .state
                .bars()
                .get(field.owner, &field.bar)
                .and_then(|bar| bar.spec.fields.iter().find(|f| f.id == field.field))
                .map(|f| (f.placeholder.clone(), f.text.clone()))
                .unwrap_or_default();
            let input = match self.bar_input(&field) {
                Some(input) => input.clone(),
                None => {
                    let input = cx.new(|cx| TextInput::new(text, cx));
                    let subscription = cx.subscribe(&input, Self::bar_input_changed);
                    self.bar_inputs.push(BarInput {
                        field,
                        input: input.clone(),
                        quiet: 0,
                        recall: Recall::default(),
                        _subscription: subscription,
                    });
                    input
                }
            };
            input.update(cx, |input, cx| input.set_placeholder(placeholder, cx));
        }
        cx.notify();
    }

    fn bar_input_changed(
        &mut self,
        input: Entity<TextInput>,
        _: &TextInputEvent,
        cx: &mut Context<Self>,
    ) {
        let Some(bar_input) = self.bar_inputs.iter_mut().find(|bar| bar.input == input) else {
            return;
        };
        if bar_input.quiet > 0 {
            bar_input.quiet -= 1;
            return;
        }
        cx.emit(BarFieldEdited {
            owner: bar_input.field.owner,
            bar: bar_input.field.bar.clone(),
        });
    }
}

impl EditorView {
    /// The bars above the text, top to bottom.
    pub(super) fn render_bars(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let editor = self.editor.read(cx);
        let theme = theme(cx);
        let focused = editor.bars().focused();
        editor
            .bars()
            .bars()
            .iter()
            .enumerate()
            .map(|(index, bar)| {
                let fields = bar.spec.fields.iter().filter_map(|field| {
                    let reference = BarFieldRef::new(bar.owner, bar.id.clone(), field.id.clone());
                    let input = editor.bar_input(&reference)?.clone();
                    let has_focus = focused == Some(&reference);
                    let target = self.editor.clone();
                    Some(
                        div()
                            .w(zoom::rems(design_system::chrome::BAR_FIELD_WIDTH))
                            .flex_shrink_0()
                            .px(zoom::rems(design_system::space::XS))
                            .rounded(crate::app::zoom::rems(
                                crate::app::design_system::radius::SM,
                            ))
                            .border_1()
                            .border_color(theme.paint_color(if has_focus {
                                color::INPUT_FOCUSED_BORDER
                            } else {
                                color::INPUT_BORDER
                            }))
                            .bg(theme.paint_color(color::INPUT_BACKGROUND))
                            .capture_any_mouse_down(move |_, _, cx| {
                                target.update(cx, |editor, cx| {
                                    editor.focus_bar_field(reference.clone(), None, cx);
                                });
                            })
                            .child(input),
                    )
                });
                let toggles = bar.spec.toggles.iter().map(|toggle| {
                    bar_control(
                        bar,
                        &toggle.id,
                        &toggle.icon,
                        toggle.tooltip.as_deref(),
                        Some(toggle.active),
                        &toggle.command,
                        cx,
                    )
                });
                let buttons = bar.spec.buttons.iter().map(|button| {
                    bar_control(
                        bar,
                        &button.id,
                        &button.icon,
                        button.tooltip.as_deref(),
                        None,
                        &button.command,
                        cx,
                    )
                });
                div()
                    .id(("editor-bar", index))
                    .flex()
                    .flex_row()
                    .flex_shrink_0()
                    .items_center()
                    .gap(zoom::rems(design_system::space::MD))
                    .px(zoom::rems(design_system::space::MD))
                    .py(zoom::rems(design_system::space::XS))
                    .bg(theme.paint_color(color::EDITOR_BAR_BACKGROUND))
                    .border_b_1()
                    .border_color(theme.paint_color(color::EDITOR_BAR_BORDER))
                    // A click in a bar never reaches the text below it. It
                    // focuses the view, keeping a field's focus, so the
                    // view's pane has focus when a control runs its command.
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, window, cx| {
                            cx.stop_propagation();
                            this.focus_bar_surface(window, cx);
                        }),
                    )
                    .children(fields)
                    .children(toggles)
                    .when_some(bar.spec.message.clone(), |row, message| {
                        row.child(
                            div()
                                .truncate()
                                .text_size(zoom::rems(design_system::text::UI))
                                .text_color(theme.paint_color(color::TEXT_MUTED))
                                .child(message),
                        )
                    })
                    .children(buttons)
                    .into_any_element()
            })
            .collect()
    }

    /// Focus the field that has the editor's focus, or else the text.
    fn focus_bar_surface(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let handle = self
            .editor
            .read(cx)
            .focused_bar_input()
            .map(|input| input.read(cx).focus_handle())
            .unwrap_or_else(|| self.focus.clone());
        window.focus(&handle, cx);
    }

    /// Have the window focus what has the editor's focus, a bar field or the
    /// text, while focus is in this view and not in one of its popovers. A field the window focused stays in
    /// this view after its bar closes, so focus returns to the text.
    pub(super) fn follow_bar_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let closed_field = self
            .focused_field
            .take()
            .is_some_and(|field| field.is_focused(window));
        if !closed_field && !self.focus.contains_focused(window, cx) {
            return;
        }
        // A view inside a popover floating over the text keeps its focus.
        if !closed_field
            && self
                .editor
                .read(cx)
                .hosted_focus_handles(cx)
                .iter()
                .any(|handle| handle.contains_focused(window, cx))
        {
            return;
        }
        let desired = self
            .editor
            .read(cx)
            .focused_bar_input()
            .map(|input| input.read(cx).focus_handle())
            .unwrap_or_else(|| self.focus.clone());
        if desired != self.focus {
            self.focused_field = Some(desired.clone());
        }
        if !desired.is_focused(window) {
            window.defer(cx, move |window, cx| window.focus(&desired, cx));
        }
    }
}

/// An icon button of `bar` that runs `command` when clicked; a toggle also
/// shows whether it is `active`.
fn bar_control(
    bar: &EditorBar,
    id: &str,
    icon: &IconRef,
    tooltip: Option<&str>,
    active: Option<bool>,
    command: &BarCommand,
    cx: &App,
) -> AnyElement {
    let theme = theme(cx);
    let selector = format!("bar-control-{}-{id}", bar.id);
    let command = knot_protocol::Command {
        name: command.name.clone().into(),
        arguments: command.arguments.clone(),
    };
    let hover = theme.paint_color(color::BUTTON_HOVER_BACKGROUND);
    let icon = crate::app::icons::AppIcon::new(crate::app::icons::ref_definition(icon, false, cx));
    div()
        .id(SharedString::from(selector.clone()))
        .debug_selector(move || selector.clone())
        .flex()
        .items_center()
        .justify_center()
        .p(zoom::rems(design_system::space::XXS))
        .rounded(crate::app::zoom::rems(
            crate::app::design_system::radius::SM,
        ))
        .cursor_pointer()
        .when(active == Some(true), |element| {
            element.bg(theme.paint_color(color::LIST_SELECTED_BACKGROUND))
        })
        .hover(move |style| style.bg(hover))
        .when_some(tooltip.map(str::to_owned), |element, tooltip| {
            let tooltip = SharedString::from(tooltip);
            element.tooltip(move |window, cx| {
                gpui_component::tooltip::Tooltip::new(tooltip.clone())
                    .text_size(zoom::rems(design_system::text::SMALL))
                    .build(window, cx)
            })
        })
        .on_click(move |_, window, cx| {
            let command = command.clone();
            // The command captures its target from the shell, after the
            // click's own handlers have finished with their views.
            window.defer(cx, move |window, cx| {
                if let Some(Some(shell)) = window.root::<crate::app::product::KnotWindow>() {
                    shell.update(cx, |shell, cx| shell.dispatch_source(command, cx));
                }
            });
        })
        .child(icon)
        .into_any_element()
}
