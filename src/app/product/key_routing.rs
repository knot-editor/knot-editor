//! Key matching for a window. Its key-downs pass through one interceptor that
//! hands them to the window; a window without a native window takes keys and
//! text directly. The window first holds a key behind an
//! unfinished key-invoked extension command, and otherwise routes it
//! through its `KeyRouter` against the focused view's kind and live key
//! contexts while the workbench has focus. A key the keymap does not claim
//! goes to the surface with Knot-side focus: an open menu takes it,
//! and any other popup through gpui's dispatch; a key the surface
//! ignores becomes typed text, as if no binding existed; the keys of a sequence that
//! stops matching are delivered that way after the fact.
//!
//! gpui reports a modifier released with no key pressed since it went down as
//! a modifier tap keystroke. A mouse button pressed meanwhile cancels the tap.
//! A tap only ever matches the keymap; no surface receives it.

use std::collections::VecDeque;

use super::*;
use crate::app::commands::key_router::{KeyAction, KeyRouter};
use crate::app::convert::{keystroke_from_gpui, keystroke_to_gpui};
use crate::app::editor::EditorView;
use crate::app::keys::Keystroke;
use crate::app::transient::TransientSurface;
use crate::app::workbench::{CommandView, ExtensionView};
use knot_protocol::Command;

#[derive(Default)]
pub(super) struct KeyRouting {
    router: KeyRouter,
    /// What had focus when the pending sequence began.
    focus: Option<FocusTarget>,
    /// Bumped by every routed key, so a timer finds whether its sequence is
    /// still the pending one.
    generation: u64,
    /// The next key reaching the interceptor is one a failed sequence
    /// delivers natively.
    native: bool,
    /// A mouse button went down while a modifier was held, so releasing it
    /// is no tap.
    tap_cancelled: bool,
    /// The keys a web page's native key hook handed over while a sequence is
    /// pending, with their keystrokes, so the keys of a sequence that stops
    /// matching can be replayed into the page.
    web_keys: Vec<(Keystroke, knot_webview::Key)>,
}

/// The native view kind of keys typed in a picker. Only bindings scoped to
/// it apply there.
const PICKER_VIEW: &str = "picker";

/// Which commands' conditions hold where a key is typed.
pub(super) struct KeyAvailability {
    scope: knot_model::commands::condition::ContextScope,
    catalog: crate::app::commands::catalog::SharedCommandCatalog,
}

impl KeyAvailability {
    /// Whether the named command is available where the key is typed.
    pub(super) fn holds(&self, name: &str) -> bool {
        self.catalog.borrow().available(name, &self.scope)
    }
}

/// The editing commands every text surface takes.
const EDIT_COMMANDS: &[&str] = &[
    knot_model::editor::commands::UNDO_COMMAND,
    knot_model::editor::commands::REDO_COMMAND,
    knot_model::editor::commands::CUT_COMMAND,
    knot_model::editor::commands::COPY_COMMAND,
    knot_model::editor::commands::PASTE_COMMAND,
    knot_model::editor::commands::SELECT_ALL_COMMAND,
];

/// Whether the command `name` runs from a global binding or the menus while
/// a modal is open: the application's commands, such as Quit, and the
/// editing commands, which the modal's focused view takes.
pub(super) fn runs_under_modal(name: &str) -> bool {
    EDIT_COMMANDS.contains(&name)
        || crate::app::commands::declarations::registry().is_application_command(name)
}

/// How `typed` matches the keymap where it was typed; a binding whose
/// command is unavailable does not match. Under a `modal`, global bindings
/// apply only to the commands that [`runs_under_modal`] accepts.
fn match_keys(
    keymaps: &knot_model::commands::keymaps::BindingRegistry,
    typed: &[Keystroke],
    view: Option<&str>,
    contexts: &[&str],
    modal: bool,
    availability: &KeyAvailability,
) -> knot_model::commands::key_router::TypedMatch {
    let available = |command: &Command| availability.holds(command.name.as_ref());
    match view {
        Some(PICKER_VIEW) => keymaps.match_typed_scoped(typed, PICKER_VIEW, contexts, &available),
        _ if modal => keymaps.match_typed_limited(
            typed,
            view,
            contexts,
            &|command| runs_under_modal(command.name.as_ref()),
            &available,
        ),
        _ => keymaps.match_typed(typed, view, contexts, &available),
    }
}

/// `keystroke` with its typed letter uppercased when Caps Lock is on, which
/// the platform's key text ignores. A shifted key already carries its
/// uppercase text.
pub(in crate::app) fn with_capslock(mut keystroke: Keystroke, capslock: bool) -> Keystroke {
    if capslock
        && !keystroke.modifiers.shift
        && let Some(text) = &keystroke.key_char
        && text.chars().all(char::is_lowercase)
    {
        keystroke.key_char = Some(text.to_uppercase());
    }
    keystroke
}

/// The keystroke of a key a web page received.
fn web_keystroke(key: &knot_webview::Key) -> Keystroke {
    Keystroke {
        modifiers: knot_model::keys::Modifiers {
            control: key.modifiers.control,
            alt: key.modifiers.alt,
            shift: key.modifiers.shift,
            platform: key.modifiers.platform,
            function: false,
        },
        key: key.key.clone(),
        key_char: key.key_char.clone(),
    }
}

/// Marks the interceptor installed, so installing it again changes nothing.
struct KeyInterception;

impl Global for KeyInterception {}

/// Route key-downs in windows. Interceptors run before gpui's
/// bindings, view key handlers, and text input, so a handled key reaches
/// none of them.
pub(in crate::app) fn intercept_keys(cx: &mut App) {
    if cx.has_global::<KeyInterception>() {
        return;
    }
    cx.set_global(KeyInterception);
    super::key_hold::install_text_router(cx);
    cx.intercept_keystrokes(|event, native_window, cx| {
        knot_model::perf::trace_key("keystroke");
        let keystroke = with_capslock(
            keystroke_from_gpui(&event.keystroke),
            native_window.capslock().on,
        );
        if let Some(Some(floating)) = native_window.root::<super::floating::FloatingWindow>() {
            if floating.update(cx, |floating, cx| {
                floating.key_down(&keystroke, native_window, cx)
            }) {
                cx.stop_propagation();
            }
            return;
        }
        let Some(window) = super::window_of(native_window, cx) else {
            return;
        };
        // An unhandled key propagates to the window's text input.
        let handled = window.update(cx, |window, cx| {
            window.key_down(keystroke, Some(native_window), cx)
        });
        if handled {
            cx.stop_propagation();
        }
    })
    .detach();
}

impl KnotWindow {
    /// Take a key-down: held behind a running extension command, routed
    /// through the keymap, or given to the surface with Knot-side focus.
    /// False when nothing took it, so it becomes typed text.
    fn key_down(
        &mut self,
        keystroke: Keystroke,
        native_window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) -> bool {
        if keystroke.is_modifier_tap() {
            if !std::mem::take(&mut self.keys.tap_cancelled) && self.key_hold.is_none() {
                self.route_key(keystroke, native_window, cx);
            }
            return false;
        }
        if self.hold_key(&keystroke, cx) {
            return true;
        }
        if keystroke.key == "escape"
            && !keystroke.modifiers.modified()
            && !self.keys.router.is_pending()
            && self.dismiss_popover(false, cx)
        {
            return true;
        }
        if !std::mem::take(&mut self.keys.native)
            && self.route_key(keystroke.clone(), native_window, cx)
        {
            return true;
        }
        // A zone's views bind Escape before the zone takes it.
        if keystroke.key == "escape"
            && !keystroke.modifiers.modified()
            && !self.keys.router.is_pending()
            && self.dismiss_popover(true, cx)
        {
            return true;
        }
        if keystroke.key == "escape"
            && !keystroke.modifiers.modified()
            && !self.keys.router.is_pending()
            && self.dismiss_modal(cx)
        {
            return true;
        }
        // An open menu takes the key from the window; any other popup
        // through gpui's dispatch.
        if self.focus == Focus::Popup {
            return self.deliver_key(&keystroke, cx);
        }
        let escape = keystroke.key == "escape" && !keystroke.modifiers.modified();
        let in_tool = escape && self.focus == Focus::Workbench && self.focused_tool_view(cx);
        // A terminal and a web page use Escape themselves.
        let terminal = matches!(
            self.focused_command_view(cx),
            Some(CommandView::Terminal(_) | CommandView::Web(_))
        );
        let delivered = self.deliver_key(&keystroke, cx);
        if in_tool && !terminal && !delivered {
            return self.focus_editor_from_tool(cx);
        }
        delivered
    }

    /// Close the popover with focus, else the newest, over the editor Escape
    /// is for, ahead of the keymap so that modal packages cannot shadow it; or,
    /// with `zones`, the zone with focus, after the keymap had the key. False
    /// when none is open or a bar field has the keys. A focused zone's views
    /// keep Escape from the popovers, which would otherwise close the newest.
    fn dismiss_popover(&mut self, zones: bool, cx: &mut Context<Self>) -> bool {
        if self.focus != Focus::Workbench {
            return false;
        }
        let target = self.capture_command_target(cx);
        let view = match target.popover_anchor(cx) {
            Some(anchor) => anchor,
            None => match Self::target_editor(&target, cx) {
                Some(view) => view,
                None => return false,
            },
        };
        let editor = view.read(cx).editor().clone();
        if editor.read(cx).bars().focused_bar().is_some() {
            return false;
        }
        editor.update(cx, |editor, cx| {
            if zones {
                editor.dismiss_zone(cx)
            } else {
                !editor.zone_focused(cx) && editor.dismiss_popover(cx)
            }
        })
    }

    /// Whether the focused pane belongs to a tool window.
    fn focused_tool_view(&self, cx: &App) -> bool {
        let workbench = self.workbench.read(cx);
        workbench
            .focused_pane_id()
            .is_some_and(|pane| workbench.pane_tool(pane).is_some())
    }

    /// Focus the editor, or the empty center's view, and leave the tool
    /// window shown.
    fn focus_editor_from_tool(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(pane) = self.workbench.read(cx).center_pane() else {
            if self.shown_empty_center(cx).is_none() {
                return false;
            }
            self.focus_empty_center(cx);
            cx.notify();
            return true;
        };
        self.workbench
            .update(cx, |workbench, _| workbench.focus_pane(pane));
        self.focus_active_surface(cx);
        cx.notify();
        true
    }

    /// Take a key that reached a web page's native view first: routed like
    /// any key, and false when nothing took it, so the page does. A key the
    /// keymap holds for a sequence waits, to be replayed into the page if the
    /// sequence stops matching.
    pub(crate) fn web_key_down(
        &mut self,
        key: &knot_webview::Key,
        native_window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let keystroke = web_keystroke(key);
        self.keys.web_keys.push((keystroke.clone(), key.clone()));
        let handled = self.key_down(keystroke, Some(native_window), cx);
        if !self.keys.router.is_pending() {
            self.keys.web_keys.clear();
        }
        handled
    }

    /// Give the focused web page the native key behind `keystroke`.
    fn replay_web_key(&mut self, keystroke: &Keystroke, cx: &mut Context<Self>) {
        let Some(index) = self
            .keys
            .web_keys
            .iter()
            .position(|(typed, _)| typed == keystroke)
        else {
            return;
        };
        let (_, key) = self.keys.web_keys.drain(..=index).next_back().unwrap();
        if let Some(CommandView::Web(view)) = self.focused_command_view(cx) {
            view.read(cx).replay(&key);
        }
    }

    /// Press a key in a window without a native window, as `key_down` takes it,
    /// typing its text when nothing does.
    pub(crate) fn press_key(&mut self, keystroke: Keystroke, cx: &mut Context<Self>) {
        let keystroke = keystroke.with_simulated_text();
        if !self.key_down(keystroke.clone(), None, cx) {
            self.type_key_text(&keystroke, cx);
        }
    }

    /// Type `text` into the focused surface, as committed platform input.
    pub(crate) fn type_text(&mut self, text: &str, cx: &mut Context<Self>) {
        match self.focus {
            Focus::Workbench | Focus::Modal => match self.focused_command_view(cx) {
                Some(CommandView::Editor(view)) => {
                    let editor = view.read(cx).editor().clone();
                    match editor.read(cx).focused_bar_input().cloned() {
                        Some(input) => {
                            input.update(cx, |input, cx| input.insert_text(None, text, cx))
                        }
                        None => self.type_into_editor(&editor, text, cx),
                    }
                }
                Some(CommandView::Terminal(view)) => {
                    view.update(cx, |view, cx| view.insert_text(text, cx));
                }
                Some(CommandView::Extension(ExtensionView::Tree(tree))) => {
                    tree.update(cx, |tree, cx| tree.edit_insert_text(text, cx));
                }
                _ => {}
            },
            Focus::Palette => {
                if let Some(palette) = &self.command_palette {
                    let picker = palette.picker().clone();
                    picker.update(cx, |picker, cx| picker.insert_text(text, cx));
                }
            }
            Focus::Popup => {}
            Focus::Transient => match self
                .transient
                .as_ref()
                .and_then(|active| active.surface.as_ref())
            {
                Some(TransientSurface::Picker(picker)) => {
                    picker
                        .clone()
                        .update(cx, |picker, cx| picker.insert_text(text, cx));
                }
                Some(TransientSurface::Input(input)) => {
                    input
                        .clone()
                        .update(cx, |input, cx| input.insert_text(text, cx));
                }
                None => {}
            },
        }
    }

    /// Give an unclaimed key to the surface with Knot-side focus; false when
    /// it ignores the key.
    fn deliver_key(&mut self, keystroke: &Keystroke, cx: &mut Context<Self>) -> bool {
        match self.focus {
            Focus::Workbench | Focus::Modal => match self.focused_command_view(cx) {
                Some(CommandView::Terminal(view)) => {
                    view.update(cx, |view, cx| view.key_down(keystroke, cx))
                }
                Some(CommandView::Extension(ExtensionView::Tree(tree))) => {
                    tree.update(cx, |tree, cx| tree.key_down(keystroke, cx))
                        || self.leave_tree(keystroke, cx)
                        || self.tab_in_layout(keystroke, cx)
                }
                Some(CommandView::Editor(view)) => {
                    let editor = view.read(cx).editor().clone();
                    let Some(input) = editor.read(cx).focused_bar_input().cloned() else {
                        return false;
                    };
                    let modifiers = keystroke.modifiers;
                    if keystroke.key == "tab"
                        && !(modifiers.platform || modifiers.control || modifiers.alt)
                    {
                        let forward = !modifiers.shift;
                        editor.update(cx, |editor, cx| {
                            editor.focus_adjacent_bar_field(forward, cx)
                        });
                        return true;
                    }
                    if matches!(keystroke.key.as_str(), "up" | "down")
                        && !modifiers.modified()
                        && editor.update(cx, |editor, cx| {
                            editor.recall_bar_history(keystroke.key == "up", cx)
                        })
                    {
                        return true;
                    }
                    input.update(cx, |input, cx| input.key_down(keystroke, cx))
                }
                Some(CommandView::Controls(view)) => {
                    if self.tab_in_layout(keystroke, cx) {
                        return true;
                    }
                    let Some(handle) = self.input_window() else {
                        return false;
                    };
                    view.update(cx, |view, cx| view.key_down(keystroke, handle, cx))
                }
                Some(CommandView::Extension(ExtensionView::Layout(..)) | CommandView::Web(_))
                | None => false,
            },
            Focus::Palette => {
                let Some(picker) = self
                    .command_palette
                    .as_ref()
                    .map(|palette| palette.picker().clone())
                else {
                    return false;
                };
                picker.update(cx, |picker, cx| picker.key_down(keystroke, cx))
            }
            Focus::Popup => {
                if let Some(menu) = self.stripe_menu.as_ref().or(self.surface_menu.as_ref()) {
                    return menu.key_down(keystroke, cx);
                }
                self.menu_tree
                    .as_ref()
                    .and_then(WeakEntity::upgrade)
                    .is_some_and(|tree| {
                        tree.update(cx, |tree, cx| tree.menu_key_down(keystroke, cx))
                    })
            }
            Focus::Transient => match self
                .transient
                .as_ref()
                .and_then(|active| active.surface.as_ref())
            {
                Some(TransientSurface::Picker(picker)) => picker
                    .clone()
                    .update(cx, |picker, cx| picker.key_down(keystroke, cx)),
                Some(TransientSurface::Input(input)) => input
                    .clone()
                    .update(cx, |input, cx| input.key_down(keystroke, cx)),
                None => false,
            },
        }
    }

    /// Move focus through the focused layout's stops for a Tab or Shift+Tab;
    /// false for any other key, or when the layout has no stop to move to.
    fn tab_in_layout(&mut self, keystroke: &Keystroke, cx: &mut Context<Self>) -> bool {
        let modifiers = keystroke.modifiers;
        keystroke.key == "tab"
            && !(modifiers.platform || modifiers.control || modifiers.alt)
            && self.step_layout_focus(!modifiers.shift, cx)
    }

    /// Move focus to the next focus stop of the focused layout, or the
    /// previous one unless `forward`, wrapping; false when it has none to
    /// move to.
    pub(crate) fn step_layout_focus(&mut self, forward: bool, cx: &mut Context<Self>) -> bool {
        let layout = self.focused_layout(cx);
        if !layout.is_some_and(|layout| layout.step_focus(forward, cx)) {
            return false;
        }
        crate::app::extensions::host::application_changed(cx);
        self.follow_focus(cx);
        cx.notify();
        true
    }

    /// Move focus to the neighboring tree of the focused layout's continuous
    /// column for an Up or Down the focused tree handed back past its edge;
    /// false when there is none.
    fn leave_tree(&mut self, keystroke: &Keystroke, cx: &mut Context<Self>) -> bool {
        let forward = match keystroke.key.as_str() {
            _ if keystroke.modifiers.modified() => return false,
            "up" => false,
            "down" => true,
            _ => return false,
        };
        let layout = self.focused_layout(cx);
        if !layout.is_some_and(|layout| layout.step_tree(forward, cx)) {
            return false;
        }
        crate::app::extensions::host::application_changed(cx);
        self.follow_focus(cx);
        cx.notify();
        true
    }

    /// The layout holding the view with Knot-side focus: the modal's, the
    /// focused pane's, or the empty center's.
    fn focused_layout(&self, cx: &App) -> Option<std::rc::Rc<crate::app::view_layout::Shared>> {
        if self.focus == Focus::Modal {
            return self.modal_view()?.read(cx).target().shared();
        }
        let workbench = self.workbench.read(cx);
        match workbench.focused_pane_id() {
            Some(_) => workbench.focused_layout(),
            None => self
                .shown_empty_center(cx)
                .and_then(|view| view.read(cx).target().shared()),
        }
    }

    /// Deliver an unclaimed key without a window: to the focused surface,
    /// otherwise as the text it types, as a window's text input would.
    fn deliver_unclaimed(&mut self, keystroke: &Keystroke, cx: &mut Context<Self>) {
        if !self.deliver_key(keystroke, cx) {
            self.type_key_text(keystroke, cx);
        }
    }

    /// Type the text a key produces, when it produces any.
    fn type_key_text(&mut self, keystroke: &Keystroke, cx: &mut Context<Self>) {
        let modifiers = keystroke.modifiers;
        if let Some(text) = &keystroke.key_char
            && !modifiers.platform
            && !modifiers.control
        {
            self.type_text(text, cx);
        }
    }

    /// The modal's focused view while it has focus, else the view of the
    /// focused pane's active tab, or, while no pane has focus, the empty
    /// center's.
    pub(super) fn focused_command_view(&self, cx: &App) -> Option<CommandView> {
        if self.focus == Focus::Modal {
            return self.modal_view()?.read(cx).target().command_view();
        }
        let workbench = self.workbench.read(cx);
        match workbench.focused_pane_id() {
            Some(_) => workbench.focused_command_view(),
            None => self.empty_center_command_view(cx),
        }
    }

    /// Route a typed key while the workbench has focus; false when the
    /// keymap leaves it unclaimed.
    fn route_key(
        &mut self,
        keystroke: Keystroke,
        native_window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) -> bool {
        if !matches!(self.focus, Focus::Workbench | Focus::Modal | Focus::Popup)
            && self.focused_picker().is_none()
        {
            return false;
        }
        // → moves the caret unless it would show the row's actions.
        if keystroke.key == "right"
            && !keystroke.modifiers.modified()
            && self
                .focused_picker()
                .is_some_and(|picker| !picker.read(cx).right_shows_actions(cx))
        {
            return false;
        }
        let focus = Some(self.focus_target(cx));
        if self.keys.router.is_pending() && self.keys.focus != focus {
            self.keys.router.clear();
        }
        let was_pending = self.keys.router.is_pending();
        let (view, contexts, language, resource) = self.key_scope(cx);
        let availability =
            self.availability_in(view.clone(), contexts.clone(), language, resource, cx);
        let contexts = contexts.iter().map(String::as_str).collect::<Vec<_>>();
        let Some(ApplicationKeymaps(keymaps)) = cx.try_global::<ApplicationKeymaps>() else {
            return false;
        };
        let modal = self.modal.is_some();
        let actions = self.keys.router.key(keystroke.clone(), |typed| {
            match_keys(
                keymaps,
                typed,
                view.as_deref(),
                &contexts,
                modal,
                &availability,
            )
        });
        self.keys.generation += 1;
        if self.keys.router.is_pending() {
            self.keys.focus = focus;
            self.flush_keys_after_timeout(cx);
        }
        match actions.as_slice() {
            [] => true,
            [KeyAction::Native(native)] if !was_pending && *native == keystroke => false,
            [KeyAction::Run(command)] if !was_pending => self.run_key_command(command.clone(), cx),
            _ => {
                self.perform_key_actions(actions.into(), native_window, cx);
                true
            }
        }
    }

    /// Which commands' conditions hold for a view of kind `view` holding
    /// `view_contexts`, targeting an editor of `language` and a resource of
    /// kind `resource`.
    pub(super) fn availability_in(
        &self,
        view: Option<String>,
        view_contexts: Vec<String>,
        language: Option<String>,
        resource: Option<knot_protocol::CommandResourceKind>,
        cx: &App,
    ) -> KeyAvailability {
        KeyAvailability {
            scope: knot_model::commands::condition::ContextScope {
                view,
                view_contexts,
                language,
                resource,
                window: self.key_contexts().clone(),
                roots: self.workspace_roots(),
                ..Self::application_scope(cx)
            },
            catalog: Self::command_dispatcher(cx).read(cx).catalog(),
        }
    }

    /// The keymap view kind of the focused view, its live key contexts, the
    /// language of the editor it targets, and the kind of the resource it
    /// targets. The contexts are the view's
    /// own rather than gpui's, which reflect the last rendered frame, since
    /// the previous key may have changed them.
    fn key_scope(
        &mut self,
        cx: &mut Context<Self>,
    ) -> (
        Option<String>,
        Vec<String>,
        Option<String>,
        Option<knot_protocol::CommandResourceKind>,
    ) {
        if self.focused_picker().is_some() {
            return (Some(PICKER_VIEW.to_owned()), Vec::new(), None, None);
        }
        // An open menu has the keys, so only global bindings match.
        if self.focus == Focus::Popup {
            return (None, Vec::new(), None, None);
        }
        let target = self.capture_command_target(cx);
        let (view, contexts) = Self::target_view_scope(&target, cx);
        (
            view,
            contexts,
            Self::target_language(&target, cx),
            target.resource.as_ref().map(|resource| resource.kind),
        )
    }

    /// The language of the editor a target captured, else, while focus is on
    /// no editor, of the center's active editor.
    fn target_language(target: &ProductCommandTarget, cx: &App) -> Option<String> {
        Self::target_editor(target, cx)
            .or_else(|| target.active_editor.as_ref()?.upgrade())
            .map(|editor| {
                crate::app::languages::effective_language(editor.read(cx).model().read(cx), cx)
            })
    }

    /// The keymap view kind and live key contexts of the view a target
    /// captured.
    fn target_view_scope(target: &ProductCommandTarget, cx: &App) -> (Option<String>, Vec<String>) {
        let mut contexts: Vec<String> = Self::target_editor(target, cx)
            .map(|editor| {
                let view = editor.read(cx);
                match view.editor().read(cx).bars().focused_bar() {
                    // A bar field's keys resolve against the bar alone.
                    Some(bar) => vec![bar.id.clone()],
                    None => view.key_contexts(cx),
                }
            })
            .unwrap_or_default();
        // A view inside a popover or zone also has the contexts the open
        // popovers and zones put on the editor they belong to.
        if let Some(anchor) = target.popover_anchor(cx) {
            let state = anchor.read(cx).editor().read(cx);
            let overlays = state
                .popovers()
                .contexts()
                .chain(state.zones().contexts())
                .map(str::to_owned)
                .collect::<Vec<_>>();
            for context in overlays {
                if !contexts.contains(&context) {
                    contexts.push(context);
                }
            }
        }
        // A view inside the modal also has the modal's context.
        if let Some(WindowLayout::Modal(modal)) = &target.layout
            && let Some(modal) = modal.upgrade()
        {
            contexts.push(format!("modal:{}", modal.read(cx).kind()));
        }
        (Self::target_view_kind(target, cx), contexts)
    }

    /// What a command's condition is evaluated against for the view a target
    /// captured in this window.
    pub(crate) fn context_scope(
        &self,
        target: &ProductCommandTarget,
        cx: &App,
    ) -> knot_model::commands::condition::ContextScope {
        let (view, view_contexts) = Self::target_view_scope(target, cx);
        knot_model::commands::condition::ContextScope {
            view,
            view_contexts,
            language: Self::target_language(target, cx),
            resource: target.resource.as_ref().map(|resource| resource.kind),
            window: self.key_contexts().clone(),
            roots: self.workspace_roots(),
            ..Self::application_scope(cx)
        }
    }

    /// What a command's condition is evaluated against with no window: the
    /// application's keys alone.
    pub(crate) fn application_scope(cx: &App) -> knot_model::commands::condition::ContextScope {
        knot_model::commands::condition::ContextScope {
            application: cx
                .try_global::<crate::app::commands::ApplicationKeyContexts>()
                .map(|keys| keys.0.clone())
                .unwrap_or_default(),
            owners: crate::app::folder_config::owner_scope(cx),
            ..Default::default()
        }
    }

    /// The picker that has Knot-side focus.
    fn focused_picker(&self) -> Option<Entity<Picker>> {
        if self.focus != Focus::Transient {
            return None;
        }
        match self.transient.as_ref()?.surface.as_ref()? {
            TransientSurface::Picker(picker) => Some(picker.clone()),
            TransientSurface::Input(_) => None,
        }
    }

    /// Run `act` on the focused picker; false when it declines or none has
    /// focus.
    pub(crate) fn with_focused_picker(
        &mut self,
        act: impl FnOnce(&mut Picker, &mut Context<Picker>) -> bool,
        cx: &mut Context<Self>,
    ) -> bool {
        self.focused_picker()
            .is_some_and(|picker| picker.update(cx, act))
    }

    /// Switch the focused picker's tab by `delta`; false when it has no tabs.
    pub(crate) fn cycle_picker_tab(&mut self, delta: isize, cx: &mut Context<Self>) -> bool {
        self.focused_picker()
            .is_some_and(|picker| picker.update(cx, |picker, cx| picker.cycle_tab(delta, cx)))
    }

    /// Whether `command` runs natively, in the dispatch turn.
    fn is_native_command(command: &Command, cx: &App) -> bool {
        matches!(
            Self::command_dispatcher(cx)
                .read(cx)
                .catalog()
                .borrow()
                .resolve(command.name.as_ref()),
            Ok(crate::app::commands::catalog::CommandTargetKind::Native)
        )
    }

    /// Dispatch `command` against `target`. Later input waits for an
    /// extension command, as it does for a key.
    pub(super) fn dispatch_holding_keys(
        &mut self,
        command: Command,
        target: ProductCommandTarget,
        cx: &mut Context<Self>,
    ) {
        let native = Self::is_native_command(&command, cx);
        let editor = Self::target_editor(&target, cx).map(|view| view.read(cx).editor().clone());
        let execution = Self::command_dispatcher(cx).update(cx, |dispatcher, cx| {
            dispatcher.dispatch(command, target, cx)
        });
        if !native && self.key_hold.is_none() {
            self.hold_keys_until(execution.completion, editor, cx);
        }
    }

    /// The editor a captured target's focus is in.
    fn target_editor(target: &ProductCommandTarget, cx: &App) -> Option<Entity<EditorView>> {
        Self::target_view_kind(target, cx)?;
        match target.command_view(cx)? {
            CommandView::Editor(editor) => Some(editor),
            _ => None,
        }
    }

    /// Run a key's command in the focused view, or the focused picker. Later input waits for an
    /// extension command; native ones run in this turn. False when nothing
    /// can be targeted.
    fn run_key_command(&mut self, command: Command, cx: &mut Context<Self>) -> bool {
        let mut target = self.capture_command_target(cx);
        if self.focused_picker().is_some() {
            // A picker's keys act on the picker, not on the pane behind it.
            target.tab = None;
            target.layout = None;
            target.view = None;
        }
        let editor = Self::target_editor(&target, cx);
        let dispatcher = Self::command_dispatcher(cx);
        let native = Self::is_native_command(&command, cx);
        // Only commands that act on the editor's text record; a window-level
        // command such as opening the palette is not input to replay. A key in
        // a bar field edits the bar, not the document.
        if let Some(view) = &editor
            && (!native
                || crate::app::commands::declarations::registry()
                    .is_editor_command(command.name.as_ref()))
        {
            let editor = view.read(cx).editor().clone();
            editor.update(cx, |editor, _| {
                if editor.bars().focused_bar().is_none() {
                    editor.record_command(&command);
                }
            });
        }
        let execution = dispatcher.update(cx, |dispatcher, cx| {
            dispatcher.dispatch(command, target, cx)
        });
        if !native && self.key_hold.is_none() {
            let editor = editor.map(|view| view.read(cx).editor().clone());
            self.hold_keys_until(execution.completion, editor, cx);
        }
        true
    }

    /// Perform routed actions in order. A key delivered natively goes
    /// through the window again once this turn ends, and the actions after
    /// it follow it.
    fn perform_key_actions(
        &mut self,
        mut actions: VecDeque<KeyAction>,
        mut native_window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        while let Some(action) = actions.pop_front() {
            match action {
                KeyAction::Run(command) => {
                    self.run_key_command(command, cx);
                }
                KeyAction::Native(keystroke) => {
                    if self.focus == Focus::Workbench
                        && matches!(self.focused_command_view(cx), Some(CommandView::Web(_)))
                    {
                        self.replay_web_key(&keystroke, cx);
                        continue;
                    }
                    let Some(native_window) = native_window.as_deref_mut() else {
                        self.deliver_unclaimed(&keystroke, cx);
                        continue;
                    };
                    let window = cx.entity().downgrade();
                    native_window.defer(cx, move |native_window, cx| {
                        deliver_natively(&window, keystroke, actions, native_window, cx)
                    });
                    return;
                }
            }
        }
    }

    /// Note a mouse button going down while `modifiers` are held.
    pub(super) fn mouse_down_for_taps(&mut self, modifiers: knot_model::keys::Modifiers) {
        if modifiers.modified() {
            self.keys.tap_cancelled = true;
        }
    }

    /// Note the modifiers held changing; releasing them all ends a cancelled
    /// tap.
    pub(super) fn modifiers_changed_for_taps(&mut self, modifiers: knot_model::keys::Modifiers) {
        if !modifiers.modified() {
            self.keys.tap_cancelled = false;
        }
    }

    fn flush_keys_after_timeout(&mut self, cx: &mut Context<Self>) {
        let generation = self.keys.generation;
        let timeout = self.keys.router.timeout();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(timeout).await;
            cx.update(|cx| {
                let Some(this) = this.upgrade() else {
                    return;
                };
                let flush = |this: &mut Self,
                             native_window: Option<&mut Window>,
                             cx: &mut Context<Self>| {
                    if this.keys.generation != generation || !this.keys.router.is_pending() {
                        return;
                    }
                    if this.keys.focus != Some(this.focus_target(cx)) {
                        this.keys.router.clear();
                        return;
                    }
                    let (view, contexts, language, resource) = this.key_scope(cx);
                    let availability = this.availability_in(
                        view.clone(),
                        contexts.clone(),
                        language,
                        resource,
                        cx,
                    );
                    let contexts = contexts.iter().map(String::as_str).collect::<Vec<_>>();
                    let keymaps = &cx.global::<ApplicationKeymaps>().0;
                    let modal = this.modal.is_some();
                    let actions = this.keys.router.flush(|typed| {
                        match_keys(
                            keymaps,
                            typed,
                            view.as_deref(),
                            &contexts,
                            modal,
                            &availability,
                        )
                    });
                    this.perform_key_actions(actions.into(), native_window, cx);
                };
                match this.read(cx).native_window {
                    Some(native_window) => {
                        let _ = native_window.update(cx, |_, native_window, cx| {
                            this.update(cx, |this, cx| flush(this, Some(native_window), cx))
                        });
                    }
                    None => this.update(cx, |this, cx| flush(this, None, cx)),
                }
            });
        })
        .detach();
    }

    #[cfg(test)]
    pub(super) fn waiting_web_keys(&self) -> usize {
        self.keys.web_keys.len()
    }

    #[cfg(test)]
    pub(super) fn has_pending_keys(&self) -> bool {
        self.keys.router.is_pending()
    }
}

/// Deliver `keystroke` as if no binding existed, then perform `rest`.
fn deliver_natively(
    window: &WeakEntity<KnotWindow>,
    keystroke: Keystroke,
    rest: VecDeque<KeyAction>,
    native_window: &mut Window,
    cx: &mut App,
) {
    let Some(window) = window.upgrade() else {
        return;
    };
    window.update(cx, |window, _| window.keys.native = true);
    native_window.dispatch_keystroke(keystroke_to_gpui(&keystroke), cx);
    window.update(cx, |window, cx| {
        window.keys.native = false;
        window.perform_key_actions(rest, Some(native_window), cx);
    });
}
