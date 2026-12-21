//! Application-owned command discovery and dispatch for windows.

use gpui::*;

use super::catalog::{CommandCatalog, CommandDefinition, CommandMetadata, SharedCommandCatalog};
use crate::app::product::KnotWindow;
use crate::app::workbench::CommandView;
use crate::app::{CommandCompletion, CommandExecution};
use knot_model::commands::condition::Condition;
use knot_protocol::{Command, CommandArgumentValue, CommandOutcome, ViewId};

pub(crate) use crate::app::editor::native_commands::*;
pub(crate) use crate::app::product::commands::*;

#[derive(Clone, PartialEq, Action)]
#[action(namespace = knot, no_json)]
pub(crate) struct ProductCommandSource {
    pub(crate) name: SharedString,
}

impl ProductCommandSource {
    #[cfg(test)]
    pub(crate) fn new(name: &'static str) -> Self {
        Self { name: name.into() }
    }

    pub(crate) fn command(&self) -> Command {
        command(&self.name)
    }
}

/// A menu command that also runs with no window open, such as Quit or Open.
///
/// It is a separate action because gpui enables a menu item without a window
/// only when an application-level handler takes its action type, and the other
/// menu items need a window.
#[derive(Clone, PartialEq, Action)]
#[action(namespace = knot, no_json)]
pub(crate) struct ApplicationCommandSource {
    pub(crate) name: SharedString,
}

impl ApplicationCommandSource {
    pub(crate) fn command(&self) -> Command {
        command(&self.name)
    }
}

/// A command a package placed in the menu bar, with the arguments it was
/// placed with. Only a window handles it, so the item is disabled with no
/// window open, like the other window commands.
#[derive(Clone, PartialEq, Action)]
#[action(namespace = knot, no_json)]
pub(crate) struct ContributedMenuCommand {
    pub(crate) name: SharedString,
    pub(crate) arguments: CommandArgumentValue,
}

impl ContributedMenuCommand {
    pub(crate) fn command(&self) -> Command {
        Command {
            name: self.name.as_ref().into(),
            arguments: self.arguments.clone(),
        }
    }
}

/// The action of a menu item whose command is unavailable. Nothing handles
/// it, so gpui's menu validation, which checks action types rather than
/// values, shows the item disabled.
#[derive(Clone, PartialEq, Action)]
#[action(namespace = knot, no_json)]
pub(crate) struct UnavailableMenuCommand;

/// The commands that run from the menu with no window open.
pub(crate) const WINDOWLESS_COMMANDS: [&str; 7] = [
    QUIT_COMMAND,
    HIDE_COMMAND,
    HIDE_OTHERS_COMMAND,
    SHOW_ALL_COMMAND,
    NEW_COMMAND,
    NEW_WINDOW_COMMAND,
    OPEN_COMMAND,
];

/// The action a menu item for `name` runs, and its key equivalent labels.
pub(crate) fn menu_action(name: &str) -> Box<dyn Action> {
    let name = SharedString::from(name.to_owned());
    if WINDOWLESS_COMMANDS.contains(&name.as_ref()) {
        Box::new(ApplicationCommandSource { name })
    } else {
        Box::new(ProductCommandSource { name })
    }
}

fn command(name: &str) -> Command {
    Command {
        name: name.into(),
        arguments: CommandArgumentValue::Null,
    }
}

/// The exact tab presentation a command or an open was captured on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct TargetTab {
    pub(crate) pane: crate::app::workbench::PaneId,
    pub(crate) tab: crate::app::workbench::TabId,
    pub(crate) surface: crate::app::workbench::TabSurfaceId,
    pub(crate) presentation: crate::app::workbench::PresentationId,
}

impl TargetTab {
    /// Whether the workbench still shows this exact presentation.
    pub(crate) fn is_live(&self, workbench: &crate::app::workbench::Workbench) -> bool {
        workbench
            .capture_tab_move(self.pane, self.tab)
            .is_some_and(|capture| {
                capture.tab.surface == self.surface && capture.presentation == self.presentation
            })
    }
}

/// A layout view a window shows outside its tabs.
#[derive(Clone, PartialEq)]
pub(crate) enum WindowLayout {
    /// The empty center's, while no center tab is open.
    Center(WeakEntity<crate::app::layout_view::LayoutView>),
    /// The open modal's.
    Modal(WeakEntity<crate::app::layout_view::LayoutView>),
}

impl WindowLayout {
    pub(crate) fn view(&self) -> &WeakEntity<crate::app::layout_view::LayoutView> {
        match self {
            Self::Center(view) | Self::Modal(view) => view,
        }
    }
}

#[derive(Clone, PartialEq)]
pub(crate) struct ProductCommandTarget {
    /// The session the command runs in.
    pub(crate) window: WeakEntity<KnotWindow>,
    pub(crate) workbench: WeakEntity<crate::app::workbench::Workbench>,
    /// The focused tab, absent while no pane has focus, as in an empty
    /// window.
    pub(crate) tab: Option<TargetTab>,
    /// Whether the tab's view had Knot-side focus when captured; only a
    /// focused view takes its own commands.
    pub(crate) focused: bool,
    pub(crate) view: Option<ViewId>,
    /// The leaf view that had focus in the tab when captured. The command's
    /// editor is that exact view, whatever has focus later; a leaf that has
    /// left the tab's views makes the target invalid.
    pub(crate) leaf: Option<gpui::EntityId>,
    /// The window-level layout view the command was captured in with no
    /// tab, which holds the target's views as a tab does.
    pub(crate) layout: Option<WindowLayout>,
    /// The editor of the center's active tab when captured, at the view
    /// that has or last had focus in it: the editor a command acts on while
    /// focus is outside the center, such as in the file tree.
    pub(crate) active_editor: Option<WeakEntity<crate::app::editor::EditorView>>,
    /// The resource the command acts on, resolved when captured: the tab or
    /// tree row it was invoked on, else the selected row of the focused tree,
    /// else the document of the target's editor.
    pub(crate) resource: Option<knot_protocol::CommandResource>,
}

impl ProductCommandTarget {
    /// The session while it is open and still shows the captured workbench.
    pub(crate) fn window(&self, cx: &App) -> Option<Entity<KnotWindow>> {
        let workbench = self.workbench.upgrade()?;
        crate::app::product::window_is_live(&self.window, &workbench, cx)
            .then(|| self.window.upgrade())
            .flatten()
    }

    /// The window the session is shown in.
    pub(crate) fn native_window(&self, cx: &App) -> Option<AnyWindowHandle> {
        self.window(cx)?;
        crate::app::product::native_window(self.window.entity_id(), cx)
    }

    /// The captured tab; a command captured without one is unavailable.
    pub(crate) fn tab(&self) -> Result<TargetTab, CommandOutcome> {
        self.tab.ok_or(CommandOutcome::Unavailable)
    }

    /// The captured tab's surface, if any.
    pub(crate) fn surface(&self) -> Option<crate::app::workbench::TabSurfaceId> {
        self.tab.map(|tab| tab.surface)
    }

    /// Validate the session, its workbench, and the exact captured
    /// presentation.
    pub(crate) fn validate_tab(&self, cx: &App) -> Result<TargetTab, CommandOutcome> {
        let tab = self.tab()?;
        let workbench = self
            .workbench
            .upgrade()
            .ok_or(CommandOutcome::InvalidTarget)?;
        if crate::app::product::window_is_live(&self.window, &workbench, cx)
            && tab.is_live(workbench.read(cx))
        {
            Ok(tab)
        } else {
            Err(CommandOutcome::InvalidTarget)
        }
    }

    /// Stable contribution ID for a captured contributed tool surface.
    pub(crate) fn extension_tool_id(&self, cx: &App) -> Option<String> {
        let tab = self.validate_tab(cx).ok()?;
        let workbench = self.workbench.upgrade()?;
        let workbench = workbench.read(cx);
        match tab.surface {
            crate::app::workbench::TabSurfaceId::Tool(id) => {
                workbench.tool(id).map(|tool| tool.stable_id.clone())
            }
            crate::app::workbench::TabSurfaceId::Document(_)
            | crate::app::workbench::TabSurfaceId::Terminal(_)
            | crate::app::workbench::TabSurfaceId::Composite(_) => None,
        }
    }

    pub(crate) fn document_id(
        &self,
        cx: &App,
    ) -> Result<crate::app::documents::DocumentId, CommandOutcome> {
        match self.validate_tab(cx)?.surface {
            crate::app::workbench::TabSurfaceId::Document(document) => Ok(document),
            // A composite's editor shows a document when one owns its buffer.
            crate::app::workbench::TabSurfaceId::Composite(_) => {
                let Some(crate::app::workbench::CommandView::Editor(view)) = self.command_view(cx)
                else {
                    return Err(CommandOutcome::Unavailable);
                };
                let model = view.read(cx).model().clone();
                cx.global::<crate::app::documents::ApplicationDocuments>()
                    .0
                    .read(cx)
                    .document_for_model(&model)
                    .ok_or(CommandOutcome::Unavailable)
            }
            crate::app::workbench::TabSurfaceId::Terminal(_)
            | crate::app::workbench::TabSurfaceId::Tool(_) => Err(CommandOutcome::Unavailable),
        }
    }

    /// The view commands act on and the tree of views it belongs to: the
    /// captured tab's, or the empty center's layout while the center is empty.
    fn root(
        &self,
        cx: &App,
    ) -> Option<(
        crate::app::workbench::CommandView,
        crate::app::view_tree::ViewNode,
    )> {
        use crate::app::view_tree::ViewTree as _;
        if let Some(window_layout) = &self.layout {
            let layout = window_layout.view().upgrade()?;
            let workbench = self.workbench.upgrade()?;
            self.window(cx)?;
            // The empty center holds its views while the center stays empty;
            // a modal's view is dropped and cleared when it closes.
            if matches!(window_layout, WindowLayout::Center(_))
                && workbench.read(cx).center().is_some()
            {
                return None;
            }
            let view = layout.read(cx).target().command_view()?;
            return Some((view, layout.view_node(cx)));
        }
        let tab = self.validate_tab(cx).ok()?;
        let workbench = self.workbench.upgrade()?;
        let workbench = workbench.read(cx);
        let tab = workbench.tab(tab.pane, tab.tab)?;
        Some((workbench.command_view(tab)?, workbench.view_node(tab, cx)?))
    }

    pub(crate) fn command_view(&self, cx: &App) -> Option<crate::app::workbench::CommandView> {
        let (view, root) = self.root(cx)?;
        let Some(leaf) = self.leaf else {
            return Some(view);
        };
        // A captured editor stays the command's editor wherever focus moved.
        match root.path_to(leaf)?.last()?.editor.clone() {
            Some(editor) => Some(crate::app::workbench::CommandView::Editor(editor)),
            None => Some(view),
        }
    }

    /// The editor a popover floats over or a zone sits in when the captured
    /// leaf is a view inside it.
    pub(crate) fn popover_anchor(
        &self,
        cx: &App,
    ) -> Option<gpui::Entity<crate::app::editor::EditorView>> {
        let leaf = self.leaf?;
        let (_, root) = self.root(cx)?;
        let path = root.path_to(leaf)?;
        path.windows(2)
            .find(|pair| {
                matches!(
                    pair[1].kind,
                    crate::app::view_tree::ViewKind::Popover
                        | crate::app::view_tree::ViewKind::Zone
                )
            })
            .and_then(|pair| pair[0].editor.clone())
    }

    /// The views from the captured leaf up to the tab's root view, the leaf
    /// first.
    pub(crate) fn view_chain(&self, cx: &App) -> Vec<gpui::EntityId> {
        let Some(leaf) = self.leaf else {
            return Vec::new();
        };
        let Some((_, root)) = self.root(cx) else {
            return Vec::new();
        };
        root.path_to(leaf)
            .map(|path| path.into_iter().rev().map(|node| node.id).collect())
            .unwrap_or_default()
    }

    /// Validate the captured tab or empty center and its view, or, for a
    /// target captured without either, the session; a command that needs a tab asks for it
    /// with [`tab`](Self::tab).
    pub(crate) fn validate(&self, cx: &App) -> Result<(), CommandOutcome> {
        if self.tab.is_some() {
            self.validate_tab(cx)?;
            self.validate_view(cx)
        } else if self.layout.is_some() {
            self.validate_view(cx)
        } else {
            self.window(cx)
                .map(|_| ())
                .ok_or(CommandOutcome::InvalidTarget)
        }
    }

    pub(crate) fn validate_view(&self, cx: &App) -> Result<(), CommandOutcome> {
        let Some(view) = self.command_view(cx) else {
            return Err(CommandOutcome::InvalidTarget);
        };
        if !self.focused {
            return Err(CommandOutcome::InvalidTarget);
        }
        if self.view.is_some_and(|view_id| {
            !matches!(
                view,
                crate::app::workbench::CommandView::Extension(ref extension)
                    if extension.instance_id(cx) == view_id
            )
        }) {
            return Err(CommandOutcome::InvalidTarget);
        }
        Ok(())
    }
}

pub(crate) struct ApplicationProductCommands(pub(crate) Entity<ProductCommandDispatcher>);

impl Global for ApplicationProductCommands {}

pub(crate) struct ProductCommandDispatcher {
    catalog: SharedCommandCatalog,
    next_invocation: u64,
    last_outcome: Option<CommandOutcome>,
}

type PendingCommandStart = Box<dyn FnOnce(&mut App) -> Result<(), CommandOutcome>>;

pub(crate) enum CommandClaim {
    Declined,
    Finished(CommandOutcome),
    Pending(PendingCommandStart),
    Extension {
        handler: super::catalog::CommandTarget,
        view: Option<ViewId>,
    },
}

impl ProductCommandDispatcher {
    pub(crate) fn new(_cx: &mut Context<Self>) -> Self {
        let mut catalog = CommandCatalog::new();
        for (name, metadata) in crate::app::commands::declarations::registry().definitions() {
            catalog
                .register_native(
                    name.into(),
                    CommandMetadata {
                        title: metadata.title.to_owned(),
                        description: metadata.description.map(str::to_owned),
                        palette: metadata.palette,
                        keywords: metadata
                            .keywords
                            .iter()
                            .map(|word| (*word).to_owned())
                            .collect(),
                        icon: metadata.icon.map(str::to_owned),
                        when: Condition::parse(metadata.when)
                            .expect("native command conditions are valid"),
                        opens: false,
                    },
                )
                .expect("product command names are unique");
        }

        Self {
            catalog: std::rc::Rc::new(std::cell::RefCell::new(catalog)),
            next_invocation: 1,
            last_outcome: None,
        }
    }

    pub(crate) fn definitions(&self) -> impl Iterator<Item = CommandDefinition> {
        self.catalog
            .borrow()
            .definitions()
            .cloned()
            .collect::<Vec<_>>()
            .into_iter()
    }

    pub(crate) fn catalog(&self) -> SharedCommandCatalog {
        self.catalog.clone()
    }

    pub(crate) fn dispatch(
        &mut self,
        command: Command,
        target: ProductCommandTarget,
        cx: &mut Context<Self>,
    ) -> CommandExecution {
        let id = knot_protocol::CommandInvocationId::new(self.next_invocation);
        self.next_invocation = self
            .next_invocation
            .checked_add(1)
            .expect("product command invocation space exhausted");
        let (completion, receiver) = CommandCompletion::new();
        let execution = CommandExecution {
            id,
            completion: receiver,
        };

        let resolved = self.catalog.borrow().resolve(command.name.as_ref());
        let admitted = resolved.is_ok();
        let owner = match resolved {
            Ok(super::catalog::CommandTargetKind::Extension(handler)) => Some(handler),
            _ => None,
        };
        let dispatcher = cx.entity();
        // Release any window on the update stack before reentering it in this turn's effect cycle.
        cx.defer(move |cx| {
            let owner = match owner {
                Some(handler) => {
                    crate::app::extensions::host::ApplicationExtensionHost::package_label(
                        handler, cx,
                    )
                    .unwrap_or_else(|| "unknown package".to_owned())
                }
                None => "native".to_owned(),
            };
            completion.started_by_user(command.name.to_string(), owner);
            let claim = if !admitted {
                CommandClaim::Declined
            } else {
                dispatch_to_captured_target(&command, &target, completion.clone(), cx)
            };
            let outcome = match claim {
                CommandClaim::Declined => CommandOutcome::Unavailable,
                CommandClaim::Finished(outcome) => outcome,
                CommandClaim::Pending(start) => match start(cx) {
                    Ok(()) => return,
                    Err(outcome) => outcome,
                },
                CommandClaim::Extension { handler, view } => {
                    let result = if view.is_some() {
                        crate::app::extensions::host::start_view_command(
                            command.clone(),
                            target.clone(),
                            handler,
                            completion.clone(),
                            cx,
                        )
                    } else {
                        crate::app::extensions::host::start_global_command(
                            command.clone(),
                            target.clone(),
                            handler,
                            completion.clone(),
                            cx,
                        )
                    };
                    match result {
                        Ok(()) => return,
                        Err(outcome) => outcome,
                    }
                }
            };
            completion.complete(outcome.clone());
            dispatcher.update(cx, |dispatcher, cx| {
                dispatcher.last_outcome = Some(outcome);
                cx.notify();
            });
        });
        execution
    }

    #[cfg(test)]
    pub(crate) fn last_outcome(&self) -> Option<&CommandOutcome> {
        self.last_outcome.as_ref()
    }

    pub(crate) fn record_outcome(&mut self, outcome: CommandOutcome, cx: &mut Context<Self>) {
        self.last_outcome = Some(outcome);
        cx.notify();
    }
}

pub(crate) fn break_captured_history_group(target: &ProductCommandTarget, cx: &mut App) {
    let (Some(workbench), Some(captured)) = (target.workbench.upgrade(), target.tab) else {
        return;
    };
    let workbench = workbench.read(cx);
    let model = workbench
        .tab(captured.pane, captured.tab)
        .filter(|tab| tab.surface_id() == captured.surface)
        .and_then(|tab| workbench.editor(tab))
        .map(|editor| editor.read(cx).model().clone());
    if let Some(model) = model {
        model.update(cx, |model, _| model.break_history_group());
    }
}

pub(crate) fn dispatch_open_to_captured_target(
    target: &ProductCommandTarget,
    completion: CommandCompletion,
    cx: &mut App,
) -> Result<(), CommandOutcome> {
    let window = target.window(cx).ok_or(CommandOutcome::InvalidTarget)?;
    if target.tab.is_some() {
        target.validate_tab(cx)?;
    }
    break_captured_history_group(target, cx);
    let target = target.clone();
    window.update(cx, |window, cx| {
        window.start_open_dialog(target, completion, cx)
    });
    Ok(())
}

pub(crate) fn dispatch_save_to_captured_target(
    target: &ProductCommandTarget,
    save_as: bool,
    completion: CommandCompletion,
    cx: &mut App,
) -> Result<(), CommandOutcome> {
    let window = target.window(cx).ok_or(CommandOutcome::InvalidTarget)?;
    target.document_id(cx)?;
    break_captured_history_group(target, cx);
    let target = target.clone();
    window.update(cx, |window, cx| {
        window.start_save_command(save_as, target, completion, cx);
    });
    Ok(())
}

pub(crate) fn dispatch_close_to_captured_target(
    target: &ProductCommandTarget,
    kind: crate::app::product::ProtectedCloseKind,
    completion: CommandCompletion,
    cx: &mut App,
) -> Result<(), CommandOutcome> {
    target.window(cx).ok_or(CommandOutcome::InvalidTarget)?;
    target.validate(cx)?;
    break_captured_history_group(target, cx);
    KnotWindow::begin_protected_close(kind, target.clone(), Some(completion), cx);
    Ok(())
}

/// The generated command that toggles the tool window of view `id`.
pub(crate) fn tool_toggle_command(id: &str) -> String {
    format!("{id}.toggle")
}

/// Run a generated Toggle <Tool> command on the target's window.
fn claim_tool_toggle(
    command: &Command,
    target: &ProductCommandTarget,
    cx: &mut App,
) -> CommandClaim {
    let Some(stable_id) = command.name.as_ref().strip_suffix(".toggle") else {
        return CommandClaim::Declined;
    };
    let Some(window) = target.window(cx) else {
        return CommandClaim::Declined;
    };
    let known = target
        .workbench
        .upgrade()
        .is_some_and(|workbench| workbench.read(cx).tool_by_stable_id(stable_id).is_some());
    if !known {
        return CommandClaim::Declined;
    }
    window.update(cx, |window, cx| window.toggle_tool(stable_id, cx));
    CommandClaim::Finished(CommandOutcome::Completed)
}

/// Whether the command's condition, if it has one, holds for the target.
fn condition_holds(command: &Command, target: &ProductCommandTarget, cx: &App) -> bool {
    let condition = cx
        .global::<ApplicationProductCommands>()
        .0
        .read(cx)
        .catalog()
        .borrow()
        .condition(command.name.as_ref())
        .cloned();
    let Some(condition) = condition else {
        return true;
    };
    let Some(window) = target.window(cx) else {
        return false;
    };
    let keys = window.read(cx).key_contexts().clone();
    condition.holds(&KnotWindow::context_scope(target, keys, cx))
}

pub(crate) fn dispatch_to_captured_target(
    command: &Command,
    target: &ProductCommandTarget,
    completion: CommandCompletion,
    cx: &mut App,
) -> CommandClaim {
    if target.window(cx).is_none() {
        return CommandClaim::Finished(CommandOutcome::InvalidTarget);
    }
    if let Err(outcome) = target.validate(cx) {
        return CommandClaim::Finished(outcome);
    }
    if !condition_holds(command, target, cx) {
        return CommandClaim::Declined;
    }
    if let Some(view) = target.command_view(cx)
        && target.focused
    {
        let result = match view {
            CommandView::Extension(view) => view.handle_command(command, cx),
            CommandView::Controls(view) => {
                view.update(cx, |view, cx| view.handle_command(command, cx))
            }
            CommandView::Editor(_) => crate::app::commands::declarations::registry().dispatch(
                crate::app::commands::declarations::Participant::Editor,
                command,
                target,
                completion.clone(),
                cx,
            ),
            CommandView::Terminal(_) => crate::app::commands::declarations::registry().dispatch(
                crate::app::commands::declarations::Participant::Terminal,
                command,
                target,
                completion.clone(),
                cx,
            ),
            CommandView::Web(_) => crate::app::commands::declarations::registry().dispatch(
                crate::app::commands::declarations::Participant::Web,
                command,
                target,
                completion.clone(),
                cx,
            ),
        };
        if !matches!(result, CommandClaim::Declined) {
            return result;
        }
    }
    let result = crate::app::commands::declarations::registry().dispatch(
        crate::app::commands::declarations::Participant::Workbench,
        command,
        target,
        completion.clone(),
        cx,
    );
    if !matches!(result, CommandClaim::Declined) {
        return result;
    }
    let result = crate::app::commands::declarations::registry().dispatch(
        crate::app::commands::declarations::Participant::Application,
        command,
        target,
        completion,
        cx,
    );
    if !matches!(result, CommandClaim::Declined) {
        return result;
    }
    let result = claim_tool_toggle(command, target, cx);
    if !matches!(result, CommandClaim::Declined) {
        return result;
    }
    let catalog = cx
        .global::<ApplicationProductCommands>()
        .0
        .read(cx)
        .catalog();
    let handler = match catalog.borrow().resolve(command.name.as_ref()) {
        Ok(super::catalog::CommandTargetKind::Extension(handler)) => handler,
        _ => return CommandClaim::Declined,
    };
    CommandClaim::Extension {
        handler,
        view: None,
    }
}

#[cfg(test)]
pub(crate) fn product_command_names() -> impl Iterator<Item = &'static str> {
    crate::app::commands::declarations::registry()
        .definitions()
        .map(|(name, _)| name)
}
