//! Windows backed by application documents and workbenches, each rendered by
//! a native window.
//!
//! This module owns window state, focus, command routing, terminals, and
//! transient interactions. Save, open, protected closure, tools, rendering, and
//! launch live in submodules.

use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap, HashSet},
    future::Future,
    path::Path,
    pin::Pin,
    sync::{Arc, OnceLock},
    time::Duration,
};

use gpui::{prelude::FluentBuilder, *};

mod about;
mod application_log;
mod closure;
pub(super) mod commands;
mod config_error;
mod document_watch;
mod dropdown;
mod extension_entitlements;
mod extension_restart;
mod file_locations;
pub(crate) mod floating;
pub(crate) mod jumps;
mod key_hold;
mod key_routing;
mod language_mode;
mod launch;
mod messages;
mod modal;
pub(crate) use modal::{ModalClose, ModalRejection, ModalSpec, ModalUpdate};
mod capture;
mod navigation;
mod notifications;
mod open;
pub(super) mod operations;
mod recovery_listing;
mod relocate;
mod render;
mod reopen;
mod reports;
mod roots;
mod save;
pub(super) mod sessions;
mod show_keybindings;
mod stripes;
pub(crate) mod surface_menu;
mod tab_drag;
mod terminal_files;
mod tool_commands;
mod tool_picker;
mod tools;
mod trust_prompt;
mod trusted_folders;
mod typed_completion;
mod view_state;

#[cfg(test)]
use super::commands::dispatch::SHOW_COMPLETIONS_COMMAND;
use super::commands::keymaps::SEARCH_EVERYWHERE_COMMAND;
use closure::install_protected_window_close;
pub(crate) use dropdown::{open_breadcrumb_dropdown, open_choice_dropdown};
use knot_model::launch::{Destination, PlacedRequest, PlacementWindow, place};
#[cfg(test)]
pub(super) use launch::bind_product_keys;
pub(super) use launch::finish_product_startup;
use launch::open_tab_tear_out_window;
#[cfg(any(test, feature = "test-support"))]
#[cfg(test)]
use launch::product_filesystems;
#[cfg(test)]
use launch::{dispatch_launch_request, open_tab_transfer_window};
pub(crate) use launch::{open_product_window, run};

use super::{
    CommandCompletion, CommandPalette,
    commands::dispatch::{
        ApplicationCommandSource, ApplicationProductCommands, CLOSE_TAB_COMMAND,
        CLOSE_WINDOW_COMMAND, COPY_COMMAND, CUT_COMMAND, ContributedMenuCommand, HIDE_COMMAND,
        HIDE_OTHERS_COMMAND, MINIMIZE_WINDOW_COMMAND, NEW_COMMAND, NEW_TERMINAL_COMMAND,
        NEW_WINDOW_COMMAND, OPEN_COMMAND, PASTE_COMMAND, ProductCommandDispatcher,
        ProductCommandSource, ProductCommandTarget, QUIT_COMMAND, REDO_COMMAND, RESET_ZOOM_COMMAND,
        SAVE_AS_COMMAND, SAVE_COMMAND, SELECT_ALL_COMMAND, SHOW_ALL_COMMAND,
        SPLIT_HORIZONTAL_COMMAND, SPLIT_VERTICAL_COMMAND, TargetTab, UNDO_COMMAND, WindowLayout,
        ZOOM_IN_COMMAND, ZOOM_OUT_COMMAND, ZOOM_WINDOW_COMMAND, dispatch_close_to_captured_target,
        dispatch_open_to_captured_target, dispatch_save_to_captured_target,
    },
    commands::keymaps::ApplicationKeymaps,
    documents::{ApplicationDocuments, DocumentCollection, DocumentId, DocumentState},
    entry::{LaunchBatch, OpenRequest},
    extensions::host::handlers::TransientError,
    filesystem::{
        FileSystemProviderRegistry, LocalFileSystemProvider, ResourceError, ResourceKind,
        ResourceStat, ResourceVersion,
    },
    model::{Buffer, BufferModel},
    open::{OpenResource, load_resource},
    picker::{
        Picker, PickerAction, PickerEntry, PickerEvent, PickerHighlight, PickerRequest,
        PickerSection, PickerTab,
    },
    terminal::session::{CommandSpec, TerminalSession, TerminalSessionEvent},
    terminal::view::TerminalView,
    transient::{
        InputEvent, InputSpec, InputView, PromptText, TransientOutcome, TransientOwner,
        TransientSurface,
    },
    view_tree::ViewNode,
    workbench::{
        Area, CloseRequestOutcome, DockLocation, DocumentCloseDisposition, PaneId, SplitDirection,
        SplitPlacement, TabId, TabSurfaceId, TerminalSessionId, ToolContent, ToolFrameId,
        Workbench, WorkbenchLayout,
    },
    workspace::WorkspaceState,
};

/// Every open window. A window opens when it is created and closes with its
/// native window. The registry answers which workbench and native window a
/// window has without reading the window, which may be updating.
#[derive(Default)]
struct ApplicationWindows(RefCell<Vec<OpenWindow>>);

struct OpenWindow {
    /// When the window was last activated, from a count over all windows;
    /// zero while it never was.
    activated: u64,
    window: WeakEntity<KnotWindow>,
    workbench: WeakEntity<Workbench>,
    native_window: Option<AnyWindowHandle>,
    /// The native dialog window of the window's modal, which belongs to the
    /// window as its native window does.
    modal_window: Option<AnyWindowHandle>,
    /// Whether this window was activated last, which makes it the active
    /// window while it has no native window.
    active: bool,
}

impl Global for ApplicationWindows {}

/// Present in tests that open windows without a native window, which the
/// application's own launch and window commands then create. It owns each
/// window until it ends, as its native window would.
#[cfg(any(test, feature = "test-support"))]
#[derive(Default)]
pub(crate) struct HeadlessWindows(RefCell<Vec<Entity<KnotWindow>>>);

#[cfg(any(test, feature = "test-support"))]
impl Global for HeadlessWindows {}

struct ApplicationProtectedClosure(RefCell<bool>);

impl Global for ApplicationProtectedClosure {}

struct ApplicationTerminalSessions(RefCell<TerminalSessions>);

impl Global for ApplicationTerminalSessions {}

struct ApplicationLaunchGate(RefCell<LaunchGate>);

impl Global for ApplicationLaunchGate {}

enum LaunchGate {
    Pending(Vec<Option<LaunchBatch>>),
    Ready,
    Failed,
}

impl LaunchGate {
    fn request(&mut self, request: Option<LaunchBatch>) -> Option<Option<LaunchBatch>> {
        match self {
            Self::Pending(requests) => {
                requests.push(request);
                None
            }
            Self::Ready => Some(request),
            Self::Failed => None,
        }
    }

    /// The queued batches; `None` entries are reopen requests without a
    /// resource.
    fn complete(&mut self) -> Vec<Option<LaunchBatch>> {
        match std::mem::replace(self, Self::Ready) {
            Self::Pending(requests) => requests,
            Self::Ready => Vec::new(),
            Self::Failed => {
                *self = Self::Failed;
                Vec::new()
            }
        }
    }

    /// The batches queued so far, which stay pending.
    fn take_queued(&mut self) -> Vec<LaunchBatch> {
        match self {
            Self::Pending(requests) => std::mem::take(requests).into_iter().flatten().collect(),
            Self::Ready | Self::Failed => Vec::new(),
        }
    }

    fn fail(&mut self) {
        *self = Self::Failed;
    }
}

#[derive(Default)]
struct TerminalSessions {
    next_id: u64,
    sessions: HashMap<TerminalSessionId, Entity<TerminalSession>>,
}

impl TerminalSessions {
    fn allocate_id(&mut self) -> TerminalSessionId {
        self.next_id = self
            .next_id
            .checked_add(1)
            .expect("terminal identity exhausted");
        TerminalSessionId(self.next_id)
    }

    fn remove(&mut self, id: TerminalSessionId) -> Option<Entity<TerminalSession>> {
        self.sessions.remove(&id)
    }
}

use crate::app::notifications::{NoticeAction, NoticeSpec, Severity, SystemDelivery};
pub(crate) use knot_model::workbench::closure::CloseKind as ProtectedCloseKind;
use knot_model::workbench::closure::{
    Approval as CloseApproval, ApprovalKind as CloseApprovalKind, ViewKey as ProtectedViewKey,
};

#[derive(Clone)]
struct ProtectedCloseRequest {
    kind: ProtectedCloseKind,
    origin: ProductCommandTarget,
    caller: Option<operations::OperationCaller>,
    /// Whether dirty documents losing their final view close without asking,
    /// their changes discarded once the close commits.
    discard: bool,
}

#[derive(Clone)]
struct ProtectedView {
    key: ProtectedViewKey,
    pinned: bool,
    /// The documents the view shows or edits, each once.
    documents: Vec<DocumentId>,
    /// The area of the view's pane.
    area: Area,
    target: Option<ProductCommandTarget>,
}

struct ProtectedClosePlan {
    request: ProtectedCloseRequest,
    scope: Vec<ProtectedViewKey>,
    prompts: Vec<(DocumentId, ProductCommandTarget)>,
    /// Discards approved without asking, at the revision the plan saw.
    discarded: Vec<CloseApproval>,
    /// Quit keeps dirty documents in durable recovery instead of asking about them.
    hot_exit: bool,
}

#[derive(Debug)]
enum ProtectedCloseFailure {
    InvalidTarget,
    InProgress,
    Cancelled,
    PersistenceFailed { message: String },
}

impl ProtectedCloseFailure {
    fn command_outcome(self) -> knot_protocol::CommandOutcome {
        use knot_protocol::CommandOutcome;
        match self {
            Self::InvalidTarget => CommandOutcome::InvalidTarget,
            Self::InProgress => CommandOutcome::Unavailable,
            Self::Cancelled => CommandOutcome::Cancelled,
            Self::PersistenceFailed { message } => CommandOutcome::HandlerFailure { message },
        }
    }
}

type ProtectedCloseCompletion = Box<
    dyn FnOnce(Result<knot_protocol::PresentationCloseOutcome, ProtectedCloseFailure>, &mut App),
>;

pub(crate) struct ApplicationFileSystems(pub(crate) Arc<FileSystemProviderRegistry>);

impl Global for ApplicationFileSystems {}

#[derive(Clone)]
enum OpenDialogOutcome {
    Selected(std::path::PathBuf),
    Cancelled,
    Failed(String),
}

type OpenDialogFuture = Pin<Box<dyn Future<Output = OpenDialogOutcome> + Send + 'static>>;

trait ProductOpenDialog: Send + Sync {
    fn select(&self) -> OpenDialogFuture;
}

struct ApplicationOpenDialog(Arc<dyn ProductOpenDialog>);

impl Global for ApplicationOpenDialog {}

#[derive(Clone)]
enum SaveDialogOutcome {
    Selected(super::resource::ResourceUri),
    Cancelled,
    Failed(String),
}

type SaveDialogFuture = Pin<Box<dyn Future<Output = SaveDialogOutcome> + Send + 'static>>;

trait ProductSaveDialog: Send + Sync {
    fn select(&self, suggested_name: String) -> SaveDialogFuture;
}

struct ApplicationSaveDialog(Arc<dyn ProductSaveDialog>);

impl Global for ApplicationSaveDialog {}

impl ApplicationWindows {
    /// Open `window`, or record the workbench an open one now shows.
    fn register(&self, window: WeakEntity<KnotWindow>, workbench: &Entity<Workbench>) {
        let mut windows = self.0.borrow_mut();
        match windows.iter_mut().find(|open| open.window == window) {
            Some(open) => open.workbench = workbench.downgrade(),
            None => windows.push(OpenWindow {
                activated: 0,
                window,
                workbench: workbench.downgrade(),
                native_window: None,
                modal_window: None,
                active: false,
            }),
        }
    }

    /// Record the native window an open window is shown in.
    fn attach(&self, window: EntityId, native_window: AnyWindowHandle) {
        if let Some(open) = self
            .0
            .borrow_mut()
            .iter_mut()
            .find(|open| open.window.entity_id() == window)
        {
            open.native_window = Some(native_window);
        }
    }

    /// Record the native dialog window of `window`'s modal, or that it has
    /// none.
    fn set_modal_window(&self, window: EntityId, modal_window: Option<AnyWindowHandle>) {
        if let Some(open) = self
            .0
            .borrow_mut()
            .iter_mut()
            .find(|open| open.window.entity_id() == window)
        {
            open.modal_window = modal_window;
        }
    }

    /// Mark `window` as the one activated last.
    fn activate(&self, window: EntityId) {
        let mut windows = self.0.borrow_mut();
        let stamp = windows.iter().map(|open| open.activated).max().unwrap_or(0) + 1;
        for open in windows.iter_mut() {
            open.active = open.window.entity_id() == window;
            if open.active {
                open.activated = stamp;
            }
        }
    }

    /// The open windows, the most recently activated first; windows never
    /// activated follow, the most recently opened first.
    fn by_activation(&self) -> Vec<Entity<KnotWindow>> {
        let mut windows = self.0.borrow_mut();
        windows.retain(|open| open.window.upgrade().is_some());
        let mut order = windows.iter().enumerate().collect::<Vec<_>>();
        order.sort_by_key(|(index, open)| std::cmp::Reverse((open.activated, *index)));
        order
            .into_iter()
            .filter_map(|(_, open)| open.window.upgrade())
            .collect()
    }

    /// The activated window, when it has no native window.
    fn active_without_window(&self) -> Option<Entity<KnotWindow>> {
        self.0
            .borrow()
            .iter()
            .find(|open| open.active && open.native_window.is_none())
            .and_then(|open| open.window.upgrade())
    }

    /// Close `window`. When it was the activated one, the window opened last
    /// takes over, as the platform activates another native window.
    fn close(&self, window: EntityId) {
        let mut windows = self.0.borrow_mut();
        let was_active = windows
            .iter()
            .any(|open| open.active && open.window.entity_id() == window);
        windows.retain(|open| open.window.entity_id() != window);
        if was_active && let Some(last) = windows.last_mut() {
            last.active = true;
        }
    }

    fn is_open(&self, window: EntityId) -> bool {
        self.0
            .borrow()
            .iter()
            .any(|open| open.window.entity_id() == window)
    }

    /// The open windows, in the order they opened.
    fn windows(&self) -> Vec<Entity<KnotWindow>> {
        let mut windows = self.0.borrow_mut();
        windows.retain(|open| open.window.upgrade().is_some());
        windows
            .iter()
            .filter_map(|open| open.window.upgrade())
            .collect()
    }

    /// The open window with the given public ID.
    fn find(&self, id: &str) -> Option<Entity<KnotWindow>> {
        self.windows()
            .into_iter()
            .find(|window| window_id(window.entity_id()) == id)
    }

    /// The native window an open window is shown in.
    fn native_window(&self, window: EntityId) -> Option<AnyWindowHandle> {
        self.0
            .borrow()
            .iter()
            .find(|open| open.window.entity_id() == window)
            .and_then(|open| open.native_window)
    }

    /// The open window shown in `native_window`, or whose modal it shows.
    fn in_native_window(&self, native_window: AnyWindowHandle) -> Option<Entity<KnotWindow>> {
        self.0
            .borrow()
            .iter()
            .find(|open| {
                open.native_window == Some(native_window)
                    || open.modal_window == Some(native_window)
            })
            .and_then(|open| open.window.upgrade())
    }

    /// The open window showing `workbench`.
    fn window_for(&self, workbench: &Entity<Workbench>) -> Option<WeakEntity<KnotWindow>> {
        self.0.borrow().iter().find_map(|open| {
            (open.workbench.upgrade().as_ref() == Some(workbench)).then(|| open.window.clone())
        })
    }

    fn view_count(&self, document: DocumentId, cx: &App) -> usize {
        let mut windows = self.0.borrow_mut();
        windows
            .retain(|open| open.window.upgrade().is_some() && open.workbench.upgrade().is_some());
        windows
            .iter()
            .filter_map(|open| open.workbench.upgrade())
            .map(|workbench| {
                let workbench = workbench.read(cx);
                workbench.view_count(document) + workbench.popover_view_count(document, cx)
            })
            .sum()
    }
}

/// The public ID of `window`: `WindowTarget.window` names it.
pub(crate) fn window_id(window: EntityId) -> String {
    window.as_u64().to_string()
}

/// Whether `window` is open and shows `workbench`.
pub(super) fn window_is_live(
    window: &WeakEntity<KnotWindow>,
    workbench: &Entity<Workbench>,
    cx: &App,
) -> bool {
    cx.global::<ApplicationWindows>()
        .window_for(workbench)
        .is_some_and(|open| open == *window)
}

/// The open windows, in the order they opened.
pub(crate) fn windows(cx: &App) -> Vec<Entity<KnotWindow>> {
    cx.try_global::<ApplicationWindows>()
        .map(ApplicationWindows::windows)
        .unwrap_or_default()
}

/// The open window a public ID names.
pub(crate) fn find_window(id: &str, cx: &App) -> Option<Entity<KnotWindow>> {
    cx.try_global::<ApplicationWindows>()?.find(id)
}

/// The open windows, the most recently activated first.
pub(crate) fn windows_by_activation(cx: &App) -> Vec<Entity<KnotWindow>> {
    cx.try_global::<ApplicationWindows>()
        .map(ApplicationWindows::by_activation)
        .unwrap_or_default()
}

/// The window whose content `native_window` shows: its root, or the window
/// whose modal it shows.
pub(crate) fn window_of(native_window: &Window, cx: &App) -> Option<Entity<KnotWindow>> {
    if let Some(Some(window)) = native_window.root::<KnotWindow>() {
        return Some(window);
    }
    native_window
        .root::<modal::ModalWindow>()
        .flatten()
        .and_then(|modal| modal.read(cx).parent())
}

/// The window shown in `native_window`, or whose modal it shows.
pub(crate) fn window_in(native_window: AnyWindowHandle, cx: &App) -> Option<Entity<KnotWindow>> {
    cx.try_global::<ApplicationWindows>()?
        .in_native_window(native_window)
}

/// The window shown in the active native window, or without one the window
/// activated last when it has no native window.
pub(crate) fn active_window(cx: &App) -> Option<Entity<KnotWindow>> {
    match cx.active_window() {
        Some(native_window) => window_in(native_window, cx),
        None => cx
            .try_global::<ApplicationWindows>()?
            .active_without_window(),
    }
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    static TEST_WINDOW_IDS: RefCell<HashMap<u64, String>> = RefCell::default();
}

/// The public ID of the window last shown in `native_window`.
#[cfg(any(test, feature = "test-support"))]
pub(crate) fn test_window_id(native_window: AnyWindowHandle) -> String {
    TEST_WINDOW_IDS.with_borrow(|ids| ids[&native_window.window_id().as_u64()].clone())
}

/// Run the command a click on an editor contribution names, in the window the
/// click happened in.
pub(crate) fn run_contribution_action(
    action: super::editor::EditorContributionAction,
    cx: &mut App,
) {
    let Some(window) = cx
        .try_global::<ApplicationWindows>()
        .and_then(|windows| windows.in_native_window(action.window))
    else {
        return;
    };
    window.update(cx, |window, cx| window.run_contribution_action(&action, cx));
}

/// Run the command of a clicked line, in the window the click happened in,
/// against the view holding `focus`.
pub(crate) fn run_line_action(
    native_window: AnyWindowHandle,
    focus: WeakFocusHandle,
    action: knot_protocol::ContributionCommand,
    cx: &mut App,
) {
    let Some(window) = cx
        .try_global::<ApplicationWindows>()
        .and_then(|windows| windows.in_native_window(native_window))
    else {
        return;
    };
    window.update(cx, |window, cx| {
        if let Some(target) = window.clicked_view_target(&focus, cx) {
            let command = super::editor::native_commands::line_command(action);
            window.dispatch_command(command, target, cx);
        }
    });
}

/// Run the command of a clicked toolbar button of `composite`, in the window
/// it was clicked in.
pub(crate) fn run_toolbar_command(
    native_window: AnyWindowHandle,
    composite: Entity<super::composite_view::CompositeView>,
    command: knot_protocol::Command,
    cx: &mut App,
) -> Option<crate::app::running::Completion> {
    let window = cx
        .try_global::<ApplicationWindows>()
        .and_then(|windows| windows.in_native_window(native_window))?;
    window.update(cx, |window, cx| {
        window.run_toolbar_command(&composite, command, cx)
    })
}

/// Run the command of a clicked control or toolbar button of the layout tool
/// window `layout`, in the window it was clicked in.
pub(crate) fn run_layout_command(
    native_window: AnyWindowHandle,
    layout: Entity<super::layout_view::LayoutView>,
    command: knot_protocol::Command,
    cx: &mut App,
) -> Option<crate::app::running::Completion> {
    let window = cx
        .try_global::<ApplicationWindows>()
        .and_then(|windows| windows.in_native_window(native_window))?;
    window.update(cx, |window, cx| {
        window.run_layout_command(&layout, command, cx)
    })
}

/// Run the command of a clicked toolbar button of the popover whose content
/// view is `popover`, in the window it was clicked in.
pub(crate) fn run_popover_command(
    native_window: AnyWindowHandle,
    popover: EntityId,
    command: knot_protocol::Command,
    cx: &mut App,
) -> Option<crate::app::running::Completion> {
    let window = cx
        .try_global::<ApplicationWindows>()
        .and_then(|windows| windows.in_native_window(native_window))?;
    window.update(cx, |window, cx| {
        window.run_popover_command(popover, command, cx)
    })
}

/// The commands a button of `composite`'s toolbar shows disabled.
pub(crate) fn unavailable_toolbar_commands(
    native_window: AnyWindowHandle,
    composite: &Entity<super::composite_view::CompositeView>,
    cx: &mut App,
) -> std::collections::BTreeSet<String> {
    unavailable_in(native_window, cx, |window, cx| {
        window.target_unavailable(window.toolbar_target(composite, cx), cx)
    })
}

/// The commands a control of the layout tool window `layout` shows disabled.
pub(crate) fn unavailable_layout_commands(
    native_window: AnyWindowHandle,
    layout: &Entity<super::layout_view::LayoutView>,
    cx: &mut App,
) -> std::collections::BTreeSet<String> {
    unavailable_in(native_window, cx, |window, cx| {
        window.layout_unavailable(layout, cx)
    })
}

/// The commands a button of the popover `popover` shows disabled.
pub(crate) fn unavailable_popover_commands(
    native_window: AnyWindowHandle,
    popover: EntityId,
    cx: &mut App,
) -> std::collections::BTreeSet<String> {
    unavailable_in(native_window, cx, |window, cx| {
        window.target_unavailable(window.popover_target(popover, cx), cx)
    })
}

/// The commands whose condition is false for a view of `kind` in the window
/// named `window`, as its tree buttons see it.
pub(crate) fn unavailable_for_view(
    window: &str,
    kind: &str,
    cx: &mut App,
) -> std::collections::BTreeSet<String> {
    find_window(window, cx)
        .map(|window| window.update(cx, |window, cx| window.view_unavailable(kind, cx)))
        .unwrap_or_default()
}

/// The `resource` menu items of a row of a tree of kind `kind` in `window`
/// that stands for `row`, and the commands among them unavailable on it.
pub(crate) fn row_menu_groups(
    window: &str,
    kind: &str,
    row: knot_protocol::TreeResource,
    cx: &mut App,
) -> (
    Vec<Vec<crate::app::menus::MenuEntry>>,
    std::collections::BTreeSet<String>,
) {
    find_window(window, cx)
        .map(|window| window.read(cx).row_menu_groups(kind, row, cx))
        .unwrap_or_default()
}

fn unavailable_in(
    native_window: AnyWindowHandle,
    cx: &mut App,
    unavailable: impl FnOnce(&KnotWindow, &Context<KnotWindow>) -> std::collections::BTreeSet<String>,
) -> std::collections::BTreeSet<String> {
    let Some(window) = cx
        .try_global::<ApplicationWindows>()
        .and_then(|windows| windows.in_native_window(native_window))
    else {
        return Default::default();
    };
    window.update(cx, |window, cx| unavailable(window, cx))
}

/// The native window an open window is shown in, without reading the window.
pub(crate) fn native_window(window: EntityId, cx: &App) -> Option<AnyWindowHandle> {
    cx.global::<ApplicationWindows>().native_window(window)
}

/// Where an open lands: beside the captured tab, or in the center when the
/// open was captured without one.
#[derive(Clone)]
struct OpenTarget {
    window: WeakEntity<KnotWindow>,
    workbench: WeakEntity<Workbench>,
    tab: Option<TargetTab>,
}

impl OpenTarget {
    fn from_command(target: &ProductCommandTarget) -> Self {
        Self {
            window: target.window.clone(),
            workbench: target.workbench.clone(),
            tab: target.tab,
        }
    }

    /// A target at a live tab of `workbench`.
    fn at(
        window: WeakEntity<KnotWindow>,
        workbench: &Entity<Workbench>,
        pane: PaneId,
        tab: TabId,
        cx: &App,
    ) -> Self {
        let capture = workbench
            .read(cx)
            .capture_tab_move(pane, tab)
            .expect("open targets name live tabs");
        Self {
            window,
            workbench: workbench.downgrade(),
            tab: Some(TargetTab {
                pane,
                tab,
                surface: capture.tab.surface,
                presentation: capture.presentation,
            }),
        }
    }

    fn matches_presentation(&self, workbench: &Entity<Workbench>, cx: &App) -> bool {
        self.workbench.upgrade().as_ref() == Some(workbench)
            && self.tab.is_none_or(|tab| tab.is_live(workbench.read(cx)))
    }
}

/// State committed by resource Open, independent of command dispatch outcomes.
#[derive(Clone)]
enum OpenCommit {
    Document {
        document: DocumentId,
        target: OpenTarget,
    },
    /// A document opened without a tab.
    Loaded(DocumentId),
    Workspace(
        #[cfg_attr(
            not(test),
            allow(dead_code, reason = "tests inspect the installed workspace")
        )]
        super::workspace::WorkspaceSnapshot,
    ),
}

#[derive(Debug)]
enum OpenFailure {
    InvalidTarget,
    Cancelled,
    Resource(super::open::OpenResourceError),
}

impl OpenFailure {
    fn command_outcome(self) -> knot_protocol::CommandOutcome {
        use knot_protocol::CommandOutcome;
        match self {
            Self::InvalidTarget => CommandOutcome::InvalidTarget,
            Self::Cancelled => CommandOutcome::Cancelled,
            Self::Resource(error) => CommandOutcome::HandlerFailure {
                message: error.to_string(),
            },
        }
    }
}

/// The title of the Show Extension Startup Report tab.
pub(crate) const STARTUP_REPORT_TITLE: &str = "Extension Startup Report";
/// The language reports show in.
const MARKDOWN: &str = "markdown";
/// The title of the Show Extension Memory tab.
pub(crate) const EXTENSION_MEMORY_TITLE: &str = "Extension Memory";

pub(crate) struct KnotWindow {
    workbench: Entity<Workbench>,
    native_window: Option<AnyWindowHandle>,
    /// The window was activated before its native window opened, which
    /// activates once it does.
    activate_on_attach: bool,
    tab_drag: std::rc::Rc<RefCell<tab_drag::TabDragState>>,
    dock_resize: Option<DockResizeDrag>,
    slot_resize: Option<SlotResizeDrag>,
    /// The open menu of a tool stripe button or tool window header.
    stripe_menu: Option<crate::app::popup_menu::PopupMenu>,
    /// Where each tool window's options button (⋮) was last painted.
    tool_options_bounds: std::rc::Rc<RefCell<HashMap<ToolFrameId, Bounds<Pixels>>>>,
    /// The open right-click menu of a tab header.
    surface_menu: Option<crate::app::popup_menu::PopupMenu>,
    /// The tree whose context menu is open, which takes the menu's keys.
    menu_tree: Option<WeakEntity<crate::app::tree_view::TreeView>>,
    /// The open dropdown of a breadcrumb segment.
    list_dropdown: Option<dropdown::ListDropdown>,
    dropdown_generation: u64,
    /// Whether a stripe button is being dragged, which shows empty stripes.
    stripe_dragging: std::rc::Rc<std::cell::Cell<bool>>,
    split_resize: Option<SplitResizeDrag>,
    recent_walk: Option<knot_model::workbench::RecentWalk>,
    /// The pane rendered over the whole workbench, while it stays focused.
    maximized: Option<PaneId>,
    /// Per tool window, the pane that was maximized when the window was
    /// hidden; showing the window again maximizes it.
    hidden_maximized: Vec<(ToolFrameId, PaneId)>,
    /// Closed tabs Reopen Closed Tab recreates, most recent last.
    closed_tabs: knot_model::workbench::RecentlyClosed<reopen::ClosedTab>,
    /// The open tab of each report.
    reports: HashMap<reports::Report, reports::ReportTab>,
    command_palette: Option<CommandPalette<ProductCommandTarget>>,
    command_palette_subscription: Option<Subscription>,
    transient: Option<ActiveTransient>,
    modal: Option<modal::WindowModal>,
    trust_asks: trust_prompt::TrustAsks,
    workspace: WorkspaceState,
    /// The key contexts set for this window, by Knot and by lifecycles.
    key_contexts: knot_model::commands::condition::KeyContexts,
    /// Keeps the file index of each workspace root alive.
    file_index_leases: Vec<super::file_index::FileIndexLease>,
    /// The document of the last focused document tab, which new terminals
    /// follow while a terminal or tool has focus.
    last_focused_document: Option<DocumentId>,
    /// The last focused document tab, which the status bar keeps describing
    /// while its tab stays visible and focus is elsewhere.
    last_focused_editor_tab: Option<TabId>,
    application_observer: Option<Subscription>,
    /// The document of the editor that last had Knot-side focus, which saves
    /// when focus moves elsewhere.
    focus_document: Option<uuid::Uuid>,
    /// The positions jumps left from, which Back and Forward step through.
    jumps: Entity<jumps::WindowJumps>,
    workbench_observer: Option<Subscription>,
    application_activation: Option<Subscription>,
    _appearance_observer: Option<Subscription>,
    /// Repaints the status bar when its items or settings change.
    _status_bar_observers: Vec<Subscription>,
    notices: notifications::NoticePopups,
    message: messages::WindowMessage,
    application_focus: Vec<(FocusHandle, Subscription, Subscription)>,
    contributed_views: BTreeMap<String, ContributedView>,
    /// The container tool windows contributed by extensions, by stable ID,
    /// with the command that opens a tab in each.
    contributed_containers: BTreeMap<String, Option<String>>,
    /// The layout view registered for the empty center, by stable ID.
    empty_center: Option<(String, ContributedView)>,
    _contributed_view_release: Option<Subscription>,
    _window_closed: Option<Subscription>,
    _extension_host_release: Option<Subscription>,
    open_generation: u64,
    tasks: Vec<Task<()>>,
    extension_host_subscription: Option<Subscription>,
    view_state: view_state::ViewStateTracking,
    /// Creation order across windows; native window identities are reused.
    created: u64,
    /// Input waiting for a key-invoked extension command to finish.
    key_hold: Option<key_hold::KeyHold>,
    key_hold_generation: u64,
    keys: key_routing::KeyRouting,
    /// What has Knot-side focus. The attached window focuses its handle and
    /// reports focus a click moves.
    focus: Focus,
    /// The empty center's handle, which takes keyboard input while no pane
    /// has focus.
    empty_focus: FocusHandle,
}

/// What has Knot-side focus, by identity.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct FocusTarget {
    layer: Focus,
    pane: Option<PaneId>,
    tab: Option<TabId>,
}

/// The layer of a window that has focus: the focused pane's active
/// surface, the modal over it, the command palette, the transient
/// interaction, or an open context menu.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum Focus {
    #[default]
    Workbench,
    /// The modal, which takes the workbench's focus while it is open.
    Modal,
    Palette,
    Transient,
    /// An open context menu, which takes the keys the keymap leaves.
    Popup,
}

/// One live transient interaction owned by this window. Native interactions
/// have no extension owner and are never cancelled by extension lifecycles.
struct ActiveTransient {
    owner: Option<TransientOwner>,
    surface: Option<TransientSurface>,
    focus: Option<FocusHandle>,
    completion: Option<tokio::sync::oneshot::Sender<TransientOutcome>>,
    restore_focus: Focus,
    _subscription: Option<Subscription>,
    /// The picker this one was shown for a row of, hidden until this one
    /// steps back to it.
    below: Option<Box<ActiveTransient>>,
}

impl ActiveTransient {
    fn render(&self) -> Option<AnyElement> {
        self.surface.as_ref().map(|surface| match surface {
            TransientSurface::Picker(view) => view.clone().into_any_element(),
            TransientSurface::Input(view) => view.clone().into_any_element(),
        })
    }

    fn picker(&self) -> Option<&Entity<Picker>> {
        match self.surface.as_ref()? {
            TransientSurface::Picker(picker) => Some(picker),
            TransientSurface::Input(_) => None,
        }
    }

    fn settle(&mut self, outcome: TransientOutcome) {
        if let Some(completion) = self.completion.take() {
            let _ = completion.send(outcome);
        }
    }
}

struct ContributedView {
    content: super::workbench::ExtensionView,
    _event: Option<Subscription>,
    _observer: Subscription,
}

impl ContributedView {
    fn instance_id(&self, cx: &App) -> knot_protocol::ViewId {
        self.content.instance_id(cx)
    }

    pub(crate) fn layout(&self) -> &Entity<super::layout_view::LayoutView> {
        match &self.content {
            super::workbench::ExtensionView::Layout(view, _) => view,
            _ => panic!("contributed view is not a layout"),
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    fn tree(&self) -> &Entity<super::tree_view::TreeView> {
        match &self.content {
            super::workbench::ExtensionView::Tree(view) => view,
            super::workbench::ExtensionView::Layout(..) => {
                panic!("contributed view is not a tree")
            }
        }
    }
}

#[derive(Clone, Copy)]
struct DockResizeDrag {
    dock: DockLocation,
    start_pointer: Point<Pixels>,
    start_size: f32,
}

/// The divider between a side's two tool windows being dragged: the first
/// window's share of the side at the start, and the painted extent along the
/// split.
#[derive(Clone, Copy)]
struct SlotResizeDrag {
    side: DockLocation,
    start_pointer: Point<Pixels>,
    start_share: f32,
    extent: f32,
}

/// An ordinary divider being dragged: its split, identified by its boundary
/// pane, and the split's painted extent along its direction.
#[derive(Clone, Copy)]
struct SplitResizeDrag {
    boundary: PaneId,
    horizontal: bool,
    start_pointer: Point<Pixels>,
    start_ratio: f32,
    extent: f32,
}

/// The smallest extent, in logical pixels, a divider drag leaves either side.
const MIN_DRAGGED_PANE_SIZE: f32 = 120.;

/// What an extension picker declares beside its rows.
#[derive(Default)]
pub(crate) struct PickerScope {
    pub(crate) tabs: Vec<knot_protocol::PickerTab>,
    /// The index of the tab that starts active.
    pub(crate) initial_tab: usize,
    pub(crate) sections: Vec<knot_protocol::PickerSection>,
    pub(crate) actions: Vec<knot_protocol::PickerAction>,
    /// The options beside the field, which every list shares.
    pub(crate) toggles: Vec<knot_protocol::PickerToggle>,
    /// The text the field starts with, in the list the path ends at.
    pub(crate) query: String,
    /// The IDs of the rows already opened, outermost first, with the list
    /// each opened.
    pub(crate) path: Vec<String>,
    pub(crate) levels: Vec<knot_protocol::PickerLevel>,
    /// Whether the alternate accept key settles with the query.
    pub(crate) accepts_query: bool,
    /// Whether row badges end their rows instead of leading them.
    pub(crate) badges_at_end: bool,
    /// Whether the picker reopens with the query it last held in the
    /// workspace.
    pub(crate) restore_query: bool,
}

/// What the icon slot of a terminal's tab shows.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum TerminalTabIcon {
    Spinner,
    /// A Lucide glyph and the color key that tints it.
    Glyph(&'static str, Option<&'static str>),
}

impl KnotWindow {
    /// Open a window showing `workbench`, without a native window.
    fn new(workbench: Entity<Workbench>, cx: &mut Context<Self>) -> Self {
        cx.global::<ApplicationWindows>()
            .register(cx.weak_entity(), &workbench);
        document_watch::install(cx);
        #[cfg(test)]
        {
            let stored = Self::stored_tool_layout(cx);
            workbench.update(cx, |workbench, _| {
                let id = workbench.register_container(
                    crate::app::terminal::TERMINAL_TOOL_ID,
                    "Terminal",
                    crate::app::terminal::TERMINAL_SLOT,
                );
                workbench.place_registered_tool(id, stored.as_ref(), false);
            });
        }
        Self {
            workbench,
            native_window: None,
            activate_on_attach: false,
            tab_drag: Default::default(),
            dock_resize: None,
            slot_resize: None,
            stripe_menu: None,
            tool_options_bounds: Default::default(),
            list_dropdown: None,
            dropdown_generation: 0,
            surface_menu: None,
            menu_tree: None,
            stripe_dragging: Default::default(),
            split_resize: None,
            recent_walk: None,
            maximized: None,
            hidden_maximized: Vec::new(),
            closed_tabs: knot_model::workbench::RecentlyClosed::new(reopen::CLOSED_TAB_LIMIT),
            reports: HashMap::new(),
            command_palette: None,
            command_palette_subscription: None,
            transient: None,
            modal: None,
            trust_asks: Default::default(),
            workspace: WorkspaceState::default(),
            key_contexts: Default::default(),
            file_index_leases: Vec::new(),
            last_focused_document: None,
            last_focused_editor_tab: None,
            focus_document: None,
            jumps: jumps::window_jumps(cx),
            workbench_observer: None,
            application_observer: None,
            application_activation: None,
            _appearance_observer: None,
            _status_bar_observers: Vec::new(),
            notices: Default::default(),
            message: Default::default(),
            application_focus: Vec::new(),
            contributed_views: BTreeMap::new(),
            contributed_containers: BTreeMap::new(),
            empty_center: None,
            _contributed_view_release: None,
            _window_closed: None,
            _extension_host_release: None,
            open_generation: 0,
            tasks: Vec::new(),
            extension_host_subscription: None,
            view_state: Default::default(),
            created: {
                static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
                NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            },
            key_hold: None,
            key_hold_generation: 0,
            keys: Default::default(),
            focus: Focus::default(),
            empty_focus: cx.focus_handle(),
        }
    }

    /// Bring the native window to the front once the current update ends.
    fn activate_window(&mut self, cx: &mut Context<Self>) {
        let Some(native_window) = self.native_window else {
            self.activate_on_attach = true;
            #[cfg(any(test, feature = "test-support"))]
            {
                cx.global::<ApplicationWindows>().activate(cx.entity_id());
                super::extensions::host::application_changed(cx);
            }
            return;
        };
        cx.defer(move |cx| {
            let _ = native_window.update(cx, |_, window, _| window.activate_window());
        });
    }

    /// The modifier keys held in the native window; none without one.
    fn modifiers(&self, cx: &mut App) -> Modifiers {
        self.input_window()
            .and_then(|native_window| {
                native_window
                    .update(cx, |_, window, _| window.modifiers())
                    .ok()
            })
            .unwrap_or_default()
    }

    /// Ask with a native prompt in the native window once the current
    /// update ends, so a caller may hold the window or its native window.
    pub(super) fn prompt(
        &self,
        level: PromptLevel,
        title: impl Into<String>,
        detail: Option<String>,
        buttons: Vec<PromptButton>,
        cx: &mut App,
    ) -> PromptAnswer {
        prompt(
            self.input_window(),
            level,
            title.into(),
            detail,
            buttons,
            cx,
        )
    }

    /// Orders windows by creation.
    pub(crate) fn creation_order(&self) -> u64 {
        self.created
    }

    /// Show the window in `native_window`, which focuses what the window has
    /// focused. Closing the native window ends the window: its live frames and
    /// pending transient interaction go, while other windows keep theirs.
    pub(super) fn attach_window(&mut self, native_window: &mut Window, cx: &mut Context<Self>) {
        if self.native_window.is_some() {
            return;
        }
        let handle = native_window.window_handle();
        self.native_window = Some(handle);
        cx.global::<ApplicationWindows>()
            .attach(cx.entity_id(), handle);
        #[cfg(any(test, feature = "test-support"))]
        TEST_WINDOW_IDS.with_borrow_mut(|ids| {
            ids.insert(handle.window_id().as_u64(), window_id(cx.entity_id()))
        });
        let window = cx.weak_entity();
        self._window_closed = Some(cx.on_window_closed(move |cx, _| {
            let window = window.clone();
            cx.defer(move |cx| {
                let Some(window) = window.upgrade() else {
                    return;
                };
                if cx.windows().contains(&handle) {
                    return;
                }
                window.update(cx, |this, cx| this.end(cx));
            });
        }));
        self.follow_focus(cx);
        crate::app::perf::window_attached(cx.entity_id(), native_window, cx);
        if std::mem::take(&mut self.activate_on_attach) {
            self.activate_window(cx);
        }
    }

    /// Close the window without its native window.
    fn end(&mut self, cx: &mut Context<Self>) {
        // Prompts still waiting go unanswered, which asks again later.
        self.trust_asks.drop_waiting();
        self.close_modal(ModalClose::Window, cx);
        cx.global::<ApplicationWindows>().close(cx.entity_id());
        #[cfg(any(test, feature = "test-support"))]
        if let Some(headless) = cx.try_global::<HeadlessWindows>() {
            let id = cx.entity_id();
            headless
                .0
                .borrow_mut()
                .retain(|window| window.entity_id() != id);
        }
        let ids = self
            .contributed_views
            .keys()
            .chain(self.contributed_containers.keys())
            .cloned()
            .collect::<Vec<_>>();
        for id in ids {
            self.detach_contributed_view(&id, cx);
        }
        self.finish_transient(TransientOutcome::Cancelled, cx);
    }

    /// Close the native window, which ends the window, or end a window
    /// without one.
    fn close_window(&mut self, cx: &mut Context<Self>) -> Result<(), ProtectedCloseFailure> {
        // Ending the native window is deferred past the removal of the
        // window's documents, which takes their resources.
        self.workbench.read(cx).record_view_states(cx);
        let Some(native_window) = self.native_window else {
            self.end(cx);
            return Ok(());
        };
        // The dialog goes first, so the window closes with no sheet on it.
        if let Some(dialog) = self.modal_window() {
            let _ = cx.update_window(dialog, |_, window, _| window.remove_window());
        }
        cx.update_window(native_window, |_, window, cx| {
            tab_drag::cancel_source_window(window, cx);
            window.remove_window();
        })
        .map_err(|_| ProtectedCloseFailure::InvalidTarget)
    }

    /// Show the window in `native_window` and follow its activation,
    /// appearance, and notices.
    fn observe_extension_host(&mut self, native_window: &mut Window, cx: &mut Context<Self>) {
        self.attach_window(native_window, cx);
        self.observe_window_bounds(native_window, cx);
        self.application_activation = Some(cx.observe_window_activation(
            native_window,
            |this, window, cx| {
                super::extensions::host::application_changed(cx);
                if window.is_window_active() {
                    cx.global::<ApplicationWindows>().activate(cx.entity_id());
                    super::notifications::withdraw_system(cx);
                    this.read_shown_terminal_notices(cx);
                    this.show_next_trust_ask(cx);
                    cx.defer(launch::refresh_menu_availability);
                    document_watch::recheck_all(cx);
                } else {
                    super::autosave::window_deactivated(cx);
                }
            },
        ));
        self._appearance_observer = Some(
            native_window.observe_window_appearance(|_, cx| super::themes::selection_changed(cx)),
        );
        // The bar and settings change only what the window paints, so they
        // redraw it without notifying the window, which extensions observe.
        self._status_bar_observers = vec![
            cx.observe_global_in::<super::window_titles::ApplicationWindowTitles>(
                native_window,
                |_, window, _| window.refresh(),
            ),
            cx.observe_global_in::<super::status_bar::ApplicationStatusBar>(
                native_window,
                |_, window, _| window.refresh(),
            ),
            cx.observe_global_in::<super::settings::ApplicationSettings>(
                native_window,
                |this, window, cx| this.sync_notices(window, cx),
            ),
            cx.observe_global_in::<super::notifications::ApplicationNotifications>(
                native_window,
                |this, window, cx| this.sync_notices(window, cx),
            ),
        ];
        self.sync_notices(native_window, cx);
    }

    /// Report the window to extensions as it changes and show their
    /// contributed frames, which needs no native window.
    pub(crate) fn observe_application(&mut self, cx: &mut Context<Self>) {
        #[cfg(test)]
        if cx.has_global::<tools::TestToolInEveryWindow>() {
            self.ensure_test_tool(false, cx);
        }
        self.application_observer = Some(cx.observe(&cx.entity(), |this, _, cx| {
            super::extensions::host::application_changed(cx);
            this.schedule_view_state(cx);
            this.prompt_external_change(cx);
            this.focus_moved(cx);
            this.see_terminal_results(cx);
        }));
        self.workbench_observer = Some(cx.observe(&self.workbench, |this, _, cx| {
            this.focus_moved(cx);
            this.see_terminal_results(cx);
        }));
        self.focus_moved(cx);
        super::extensions::host::application_changed(cx);
        if let Some(host) = super::extensions::host::entity(cx) {
            self.extension_host_subscription = Some(cx.observe(&host, |this, _, cx| {
                this.sync_contributed_views(cx);
                cx.notify();
            }));
            self._contributed_view_release = Some(cx.on_release(|this, cx| {
                let empty_center = this.empty_center.take().map(|(_, instance)| instance);
                for instance in std::mem::take(&mut this.contributed_views)
                    .into_values()
                    .chain(empty_center)
                {
                    super::extensions::host::detach_view_instance(instance.instance_id(cx), cx);
                }
            }));
            // Host notifications reconcile definitions while it lives; release
            // removes every remaining frame without waiting for another event.
            self._extension_host_release = Some(cx.observe_release(&host, |this, _, cx| {
                // The host is leased and losing ownership, so drop the frames
                // without calling back into it.
                this.empty_center = None;
                let frames = std::mem::take(&mut this.contributed_views)
                    .into_keys()
                    .chain(std::mem::take(&mut this.contributed_containers).into_keys());
                for id in frames {
                    if let Some(frame) = this.workbench.read(cx).tool_by_stable_id(&id) {
                        this.workbench
                            .update(cx, |workbench, cx| workbench.unregister_tool(frame, cx));
                    }
                }
            }));
            self.sync_contributed_views(cx);
        }
    }

    /// Make this window the active one while no native window is active, as
    /// focusing its native window would.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn activate(&mut self, cx: &mut Context<Self>) {
        cx.global::<ApplicationWindows>().activate(cx.entity_id());
        super::extensions::host::application_changed(cx);
    }

    fn observe_application_focus(&mut self, native_window: &mut Window, cx: &mut Context<Self>) {
        let handles = self
            .workbench
            .read(cx)
            .panes()
            .iter()
            .flat_map(|pane| pane.tabs())
            .filter_map(|tab| {
                self.workbench
                    .read(cx)
                    .command_view(tab)
                    .map(|view| view.focus_handle(cx))
            })
            .chain(
                self.empty_center_command_view(cx)
                    .map(|view| view.focus_handle(cx)),
            )
            .collect::<Vec<_>>();
        self.application_focus
            .retain(|(handle, _, _)| handles.contains(handle));
        for handle in handles {
            if self
                .application_focus
                .iter()
                .any(|(current, _, _)| current == &handle)
            {
                continue;
            }
            // A view focused before its subscription exists sends no event.
            if handle.contains_focused(native_window, cx) {
                self.focus_view(&handle, cx);
            }
            self.application_focus.push((
                handle.clone(),
                cx.on_focus_in(&handle, native_window, {
                    let handle = handle.clone();
                    move |this, _, cx| {
                        this.focus_view(&handle, cx);
                        super::extensions::host::application_changed(cx);
                        this.schedule_view_state(cx);
                    }
                }),
                cx.on_blur(&handle, native_window, |_, _, cx| {
                    super::extensions::host::application_changed(cx)
                }),
            ));
        }
        self.observe_editor_view_state(cx);
    }

    /// Focus the surface whose view owns `handle`. The window reports focus
    /// a click gives a view the same way.
    pub(crate) fn focus_view(&mut self, handle: &FocusHandle, cx: &mut Context<Self>) {
        let workbench = self.workbench.read(cx);
        let Some((pane, tab, document, leaf_is_editor)) =
            workbench.panes().iter().find_map(|pane| {
                pane.tabs()
                    .iter()
                    .find(|tab| {
                        workbench
                            .command_view(tab)
                            .is_some_and(|view| &view.focus_handle(cx) == handle)
                            || workbench.view_node(tab, cx).is_some_and(|root| {
                                root.descendants()
                                    .iter()
                                    .filter_map(|node| node.editor.as_ref())
                                    .any(|view| {
                                        view.read(cx)
                                            .editor()
                                            .read(cx)
                                            .hosted_focus_handles(cx)
                                            .contains(handle)
                                    })
                            })
                    })
                    .map(|tab| {
                        (
                            pane.id(),
                            tab.id(),
                            tab.document_id(),
                            self.leaf_is_editor(tab, cx),
                        )
                    })
            })
        else {
            if self.empty_center_holds(handle, cx) {
                self.focus_empty_center(cx);
            }
            return;
        };
        // A menu inside the view holds focus there, so the layer stays.
        if self.focus != Focus::Popup {
            self.focus = self.workbench_layer();
        }
        self.workbench.update(cx, |workbench, _| {
            workbench.focus_pane(pane);
        });
        if document.is_some() {
            self.last_focused_document = document;
        }
        if leaf_is_editor {
            self.last_focused_editor_tab = Some(tab);
        }
        self.focus_moved(cx);
        self.follow_focus(cx);
    }

    /// Give Knot-side focus to the empty center, leaving the tool windows
    /// shown.
    pub(super) fn focus_empty_center(&mut self, cx: &mut Context<Self>) {
        if self.focus != Focus::Popup {
            self.focus = self.workbench_layer();
        }
        self.workbench
            .update(cx, |workbench, _| workbench.focus_center());
        self.focus_moved(cx);
        self.follow_focus(cx);
    }

    fn terminal_session(id: TerminalSessionId, cx: &App) -> Option<Entity<TerminalSession>> {
        let sessions = cx.global::<ApplicationTerminalSessions>().0.borrow();
        sessions.sessions.get(&id).cloned()
    }

    /// The name a terminal session has without a title, which default labels
    /// are made unique against.
    fn terminal_session_name(id: TerminalSessionId, cx: &App) -> Option<String> {
        let sessions = cx.global::<ApplicationTerminalSessions>().0.borrow();
        sessions
            .sessions
            .get(&id)
            .map(|session| session.read(cx).name().to_owned())
    }

    /// The label of a terminal session's tab.
    fn terminal_session_label(id: TerminalSessionId, cx: &App) -> Option<String> {
        let sessions = cx.global::<ApplicationTerminalSessions>().0.borrow();
        sessions
            .sessions
            .get(&id)
            .map(|session| session.read(cx).label().to_owned())
    }

    /// The icon of a terminal's tab, and the percentage beside it: how the
    /// last run of a command terminal ended, else what the program reports,
    /// else that a command runs.
    fn terminal_tab_icon(id: TerminalSessionId, cx: &App) -> Option<(TerminalTabIcon, Option<u8>)> {
        use crate::app::theme::color;
        use knot_model::program_status::State;

        const SUCCEEDED: TerminalTabIcon = TerminalTabIcon::Glyph("check", Some(color::SUCCESS));
        const FAILED: TerminalTabIcon = TerminalTabIcon::Glyph("circle-x", Some(color::ERROR));

        let sessions = cx.global::<ApplicationTerminalSessions>().0.borrow();
        let session = sessions.sessions.get(&id)?.read(cx);
        if session.runs_command()
            && let Some(succeeded) = session.succeeded()
        {
            return Some((if succeeded { SUCCEEDED } else { FAILED }, None));
        }
        let Some(record) = session.program_status().summary() else {
            return session
                .runs_command()
                .then_some((TerminalTabIcon::Glyph("play", None), None));
        };
        Some(match record.state {
            State::Idle => return None,
            State::Working => (TerminalTabIcon::Spinner, record.percent),
            State::Paused => (TerminalTabIcon::Glyph("pause", None), record.percent),
            State::Blocked => (
                TerminalTabIcon::Glyph("circle-alert", Some(color::NOTIFICATION_WARNING)),
                None,
            ),
            State::Done => (SUCCEEDED, None),
            State::Error => (FAILED, None),
        })
    }

    /// The state a terminal's program reports, leaving out results the user
    /// has seen.
    fn terminal_program_state(
        id: TerminalSessionId,
        cx: &App,
    ) -> Option<knot_model::program_status::State> {
        let sessions = cx.global::<ApplicationTerminalSessions>().0.borrow();
        let session = sessions.sessions.get(&id)?.read(cx);
        session
            .program_status()
            .summary()
            .map(|record| record.state)
    }

    /// The terminals whose tabs are shown.
    fn shown_terminals(&self, cx: &App) -> Vec<TerminalSessionId> {
        let workbench = self.workbench.read(cx);
        workbench
            .tabs()
            .filter_map(|tab| match tab.surface_id() {
                TabSurfaceId::Terminal(id) if workbench.terminal_shown(id) => Some(id),
                _ => None,
            })
            .collect()
    }

    /// Mark read the notices of the terminals whose tabs are shown.
    fn read_shown_terminal_notices(&self, cx: &mut App) {
        let commands = self
            .shown_terminals(cx)
            .into_iter()
            .map(Self::show_terminal_command)
            .collect::<Vec<_>>();
        crate::app::notifications::mark_opening_read(&commands, cx);
    }

    /// The command that shows terminal `id`.
    fn show_terminal_command(id: TerminalSessionId) -> knot_model::status_bar::StatusCommand {
        knot_model::status_bar::StatusCommand {
            name: crate::app::commands::dispatch::SHOW_TERMINAL_COMMAND.into(),
            arguments: commands::TerminalArgument::argument(id),
        }
    }

    /// Mark the results of the terminals whose tabs are shown as seen.
    fn see_terminal_results(&self, cx: &mut App) {
        for id in self.shown_terminals(cx) {
            let session = cx
                .global::<ApplicationTerminalSessions>()
                .0
                .borrow()
                .sessions
                .get(&id)
                .cloned();
            if let Some(session) = session {
                session.update(cx, |session, cx| session.mark_results_seen(cx));
            }
        }
    }

    /// The tooltip of a terminal's tab: its whole label, then what its
    /// program reports, a line per record.
    fn terminal_tab_tooltip(id: TerminalSessionId, cx: &App) -> Option<String> {
        let sessions = cx.global::<ApplicationTerminalSessions>().0.borrow();
        let session = sessions.sessions.get(&id)?.read(cx);
        let lines = std::iter::once(session.label().to_owned())
            .chain(session.program_status().descriptions())
            .collect::<Vec<_>>();
        Some(lines.join("\n"))
    }

    /// Name a terminal session's tab, winning over its program's title.
    fn set_terminal_name(id: TerminalSessionId, name: String, cx: &mut App) {
        let session = cx
            .global::<ApplicationTerminalSessions>()
            .0
            .borrow()
            .sessions
            .get(&id)
            .cloned();
        if let Some(session) = session {
            session.update(cx, |session, _| session.rename(name));
        }
    }

    fn terminal_session_explicit_name(id: TerminalSessionId, cx: &App) -> Option<String> {
        let sessions = cx.global::<ApplicationTerminalSessions>().0.borrow();
        sessions
            .sessions
            .get(&id)
            .and_then(|session| session.read(cx).explicit_name().map(str::to_owned))
    }

    fn terminal_session_directory(id: TerminalSessionId, cx: &App) -> Option<std::path::PathBuf> {
        let sessions = cx.global::<ApplicationTerminalSessions>().0.borrow();
        sessions
            .sessions
            .get(&id)
            .and_then(|session| session.read(cx).current_directory())
    }

    /// The directory a terminal starts in, or a save dialog opens in, when the
    /// caller names none: the first local workspace root, else the home
    /// directory.
    fn default_directory(&self) -> Option<std::path::PathBuf> {
        self.root_uris()
            .iter()
            .find_map(|root| root.as_url().to_file_path().ok())
            .filter(|directory| directory.is_dir())
            .or_else(|| directories::BaseDirs::new().map(|base| base.home_dir().to_owned()))
    }

    pub(crate) fn application_window(
        &self,
        window: EntityId,
        buffers: &HashMap<EntityId, knot_protocol::BufferHandle>,
        cx: &App,
    ) -> knot_protocol::WindowInfo {
        use knot_protocol::{
            PaneInfo, PaneTarget, PresentationInfo, PresentationTarget, SurfaceKind, WindowInfo,
            WindowTarget,
        };
        let target = WindowTarget {
            window: window_id(window),
        };
        let workbench = self.workbench.read(cx);
        let documents = cx.global::<ApplicationDocuments>().0.read(cx);
        let focused = workbench
            .focused_pane()
            .filter(|_| self.focus == Focus::Workbench)
            .map(|pane| (pane.id(), pane.active_tab_id()));
        let mut current_target = None;
        let mut current_kind = None;
        let mut last_editor_target = None;
        let mut focused_view = None;
        let mut last_editor_view = None;
        let mut focused_leaf_is_editor = false;
        let panes = workbench
            .panes()
            .iter()
            .map(|pane| {
                let pane_target = PaneTarget {
                    window: target.clone(),
                    workbench: self.workbench.entity_id().as_u64().to_string(),
                    pane: pane.id().value().to_string(),
                };
                let tabs = pane
                    .tabs()
                    .iter()
                    .map(|tab| {
                        let presentation = tab.presentation().value().to_string();
                        let view_target = PresentationTarget {
                            window: target.clone(),
                            workbench: pane_target.workbench.clone(),
                            tab: tab.id().value().to_string(),
                            presentation,
                        };
                        let root = workbench
                            .view_node(tab, cx)
                            .expect("every tab presents a view");
                        let leaf = root.focused_leaf();
                        let leaf_target = knot_protocol::ViewNodeTarget {
                            window: target.clone(),
                            view: leaf.id.as_u64().to_string(),
                        };
                        if focused == Some((pane.id(), tab.id())) {
                            current_target = Some(view_target.clone());
                            current_kind = Some(tab.surface_id());
                            focused_view = Some(leaf_target.clone());
                            focused_leaf_is_editor = leaf.editor.is_some();
                        }
                        if self.last_focused_editor_tab == Some(tab.id())
                            && tab.id() == pane.active_tab_id()
                            && leaf.editor.is_some()
                        {
                            last_editor_view = Some(leaf_target);
                            if tab.document_id().is_some() {
                                last_editor_target = Some(view_target.clone());
                            }
                        }
                        let document = tab.document_id();
                        PresentationInfo {
                            root: Self::view_node_info(&root, &target, buffers, cx),
                            target: view_target,
                            kind: match tab.surface_id() {
                                TabSurfaceId::Document(_) => SurfaceKind::Document,
                                TabSurfaceId::Terminal(_) => SurfaceKind::Terminal,
                                TabSurfaceId::Composite(_) => SurfaceKind::Composite,
                                TabSurfaceId::Tool(_) => SurfaceKind::Tool,
                            },
                            document: document
                                .and_then(|id| documents.get(id))
                                .map(|document| document.identity().to_string()),
                            buffer: document
                                .and_then(|id| documents.get(id))
                                .and_then(|document| buffers.get(&document.model().entity_id()))
                                .copied(),
                            tool: match tab.surface_id() {
                                TabSurfaceId::Tool(id) => {
                                    workbench.tool(id).map(|tool| tool.stable_id.clone())
                                }
                                TabSurfaceId::Document(_)
                                | TabSurfaceId::Terminal(_)
                                | TabSurfaceId::Composite(_) => None,
                            },
                            directory: match tab.surface_id() {
                                TabSurfaceId::Terminal(id) => {
                                    Self::terminal_session_directory(id, cx).and_then(|path| {
                                        url::Url::from_directory_path(path)
                                            .ok()
                                            .map(|url| url.to_string())
                                    })
                                }
                                TabSurfaceId::Document(_)
                                | TabSurfaceId::Composite(_)
                                | TabSurfaceId::Tool(_) => None,
                            },
                        }
                    })
                    .collect::<Vec<_>>();
                let selected = tabs
                    .iter()
                    .find(|tab| tab.target.tab == pane.active_tab_id().value().to_string())
                    .unwrap()
                    .target
                    .clone();
                PaneInfo {
                    target: pane_target,
                    tabs,
                    selected,
                }
            })
            .collect();
        // The focused editor, else the last focused editor while its tab is
        // shown; a focused terminal describes no editor.
        let status_target = match current_kind {
            Some(TabSurfaceId::Document(_)) => current_target.clone(),
            Some(TabSurfaceId::Terminal(_) | TabSurfaceId::Composite(_)) => None,
            _ => last_editor_target,
        };
        // The same rule by view, which also covers editors inside a composite view.
        let status_view = match current_kind {
            Some(TabSurfaceId::Terminal(_)) => None,
            Some(TabSurfaceId::Document(_) | TabSurfaceId::Composite(_)) => {
                focused_view.clone().filter(|_| focused_leaf_is_editor)
            }
            _ => last_editor_view,
        };
        use crate::app::view_tree::ViewTree as _;
        let modal = self.modal_view().map(|layout| layout.view_node(cx));
        if self.focus == Focus::Modal
            && let Some(root) = &modal
        {
            focused_view = Some(knot_protocol::ViewNodeTarget {
                window: target.clone(),
                view: root.focused_leaf().id.as_u64().to_string(),
            });
        }
        let modal = modal.map(|root| Self::view_node_info(&root, &target, buffers, cx));
        let workspace = self.workspace.snapshot();
        WindowInfo {
            target: target.clone(),
            panes,
            current_target,
            status_target,
            focused_view,
            status_view,
            last_focused_document: self
                .last_focused_document
                .and_then(|id| documents.get(id))
                .map(|document| document.identity().to_string()),
            modal,
            workspace: operations::workspace_info(target, &workspace),
        }
    }

    /// The buffers of every editor the window shows, for the host to track.
    pub(crate) fn editor_models(&self, cx: &App) -> Vec<Entity<Buffer>> {
        use crate::app::view_tree::ViewTree as _;
        let workbench = self.workbench.read(cx);
        workbench
            .panes()
            .iter()
            .flat_map(|pane| pane.tabs())
            .filter_map(|tab| workbench.view_node(tab, cx))
            .chain(self.modal_view().map(|layout| layout.view_node(cx)))
            .flat_map(|root| {
                root.descendants()
                    .into_iter()
                    .filter_map(|node| node.editor.clone())
                    .map(|editor| editor.read(cx).model().clone())
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    fn view_node_info(
        node: &ViewNode,
        window: &knot_protocol::WindowTarget,
        buffers: &HashMap<EntityId, knot_protocol::BufferHandle>,
        cx: &App,
    ) -> knot_protocol::ViewNodeInfo {
        let editor = node.editor.as_ref().map(|editor| {
            let editor = editor.read(cx);
            (editor, editor.model().read(cx))
        });
        let documents = cx.global::<ApplicationDocuments>().0.read(cx);
        knot_protocol::ViewNodeInfo {
            target: knot_protocol::ViewNodeTarget {
                window: window.clone(),
                view: node.id.as_u64().to_string(),
            },
            kind: node.kind.name().to_owned(),
            children: node
                .children
                .iter()
                .map(|child| Self::view_node_info(child, window, buffers, cx))
                .collect(),
            document: node.editor.as_ref().and_then(|editor| {
                let model = editor.read(cx).model();
                documents
                    .documents()
                    .find(|document| document.model() == model)
                    .map(|document| document.identity().to_string())
            }),
            buffer: node
                .editor
                .as_ref()
                .and_then(|editor| buffers.get(&editor.read(cx).model().entity_id()))
                .copied(),
            language: editor
                .as_ref()
                .map(|(_, model)| super::languages::effective_language(model)),
            read_only: editor.as_ref().map(|(_, model)| !model.is_editable()),
        }
    }

    fn command_dispatcher(cx: &App) -> Entity<ProductCommandDispatcher> {
        cx.global::<ApplicationProductCommands>().0.clone()
    }

    fn create_terminal(
        &mut self,
        cx: &mut Context<Self>,
    ) -> (TerminalSessionId, Entity<TerminalView>) {
        self.create_terminal_in(self.default_directory(), cx)
    }

    fn create_terminal_in(
        &mut self,
        directory: Option<std::path::PathBuf>,
        cx: &mut Context<Self>,
    ) -> (TerminalSessionId, Entity<TerminalView>) {
        self.create_terminal_running(directory, None, cx)
    }

    /// Creates a terminal session that runs `command`, or the login shell.
    fn create_terminal_running(
        &mut self,
        directory: Option<std::path::PathBuf>,
        command: Option<CommandSpec>,
        cx: &mut Context<Self>,
    ) -> (TerminalSessionId, Entity<TerminalView>) {
        let id = cx
            .global::<ApplicationTerminalSessions>()
            .0
            .borrow_mut()
            .allocate_id();
        let session = cx.new(|cx| match command {
            Some(command) => TerminalSession::new_command(directory, command, cx),
            None => TerminalSession::new(directory, cx),
        });
        let taken = self
            .workbench
            .read(cx)
            .tabs()
            .filter_map(|tab| match tab.surface_id() {
                TabSurfaceId::Terminal(id) => Self::terminal_session_name(id, cx),
                _ => None,
            })
            .collect::<Vec<_>>();
        if session.read(cx).explicit_name().is_none() {
            let name = knot_model::workbench::free_label(session.read(cx).name(), &taken);
            session.update(cx, |session, _| session.set_default_name(name));
        }
        let view = cx.new(|cx| TerminalView::new(session.clone(), cx));
        // The subscription lives as long as the session, whichever window
        // holds its tab.
        App::subscribe(cx, &session, move |_, event, cx| match event {
            TerminalSessionEvent::Bell => Self::ring_terminal_bell(id, cx),
            TerminalSessionEvent::Notification { title, body } => {
                let title = Some(title.clone()).filter(|title| !title.is_empty());
                Self::raise_terminal_notice(id, Severity::Info, title, body.clone(), cx)
            }
            TerminalSessionEvent::Attention { state, message } => {
                Self::raise_terminal_attention(id, *state, message, cx)
            }
            TerminalSessionEvent::StatusReported => {
                for window in windows_by_activation(cx) {
                    window.update(cx, |window, cx| window.see_terminal_results(cx));
                }
            }
            TerminalSessionEvent::DirectoryChanged => Self::terminal_directory_changed(id, cx),
        })
        .detach();
        cx.global::<ApplicationTerminalSessions>()
            .0
            .borrow_mut()
            .sessions
            .insert(id, session);
        (id, view)
    }

    /// Mark the tab of terminal `id` in the window that holds it.
    fn ring_terminal_bell(id: TerminalSessionId, cx: &mut App) {
        for window in windows_by_activation(cx) {
            let workbench = window.read(cx).workbench.clone();
            if workbench.update(cx, |workbench, _| workbench.mark_bell(id)) {
                window.update(cx, |_, cx| cx.notify());
            }
        }
    }

    /// The window that holds terminal `id`.
    fn terminal_window(id: TerminalSessionId, cx: &App) -> Option<Entity<Self>> {
        windows_by_activation(cx).into_iter().find(|window| {
            window
                .read(cx)
                .workbench
                .read(cx)
                .terminal_tab(id)
                .is_some()
        })
    }

    /// Record the layout of the window that holds terminal `id`, which
    /// includes the terminal's directory.
    fn terminal_directory_changed(id: TerminalSessionId, cx: &mut App) {
        if let Some(window) = Self::terminal_window(id, cx) {
            window.update(cx, |window, cx| window.schedule_view_state(cx));
        }
    }

    /// Raise a notice that a terminal's program is blocked or has a result,
    /// unless its tab is shown while Knot is active, where the user sees it.
    fn raise_terminal_attention(
        id: TerminalSessionId,
        state: knot_model::program_status::State,
        message: &str,
        cx: &mut App,
    ) {
        use knot_model::program_status::State;

        let (severity, default) = match state {
            State::Done => (Severity::Info, "Finished"),
            State::Blocked => (Severity::Warning, "Needs your input"),
            State::Error => (Severity::Error, "Failed"),
            State::Idle | State::Working | State::Paused => return,
        };
        let unseen = cx.active_window().is_none()
            || Self::terminal_window(id, cx)
                .is_some_and(|window| !window.read(cx).workbench.read(cx).terminal_shown(id));
        if unseen {
            let message = if message.is_empty() { default } else { message };
            Self::raise_terminal_notice(id, severity, None, message.to_owned(), cx);
        }
    }

    /// Raise a notice about a terminal's program in the window that holds it.
    /// Without a title, the notice carries the tab's label. It times out
    /// whatever its severity.
    fn raise_terminal_notice(
        id: TerminalSessionId,
        severity: Severity,
        title: Option<String>,
        message: String,
        cx: &mut App,
    ) {
        let Some(window) = Self::terminal_window(id, cx) else {
            return;
        };
        let title = title.or_else(|| Self::terminal_session_label(id, cx));
        let action = NoticeAction {
            title: "Show Terminal".into(),
            command: Self::show_terminal_command(id),
        };
        crate::app::notifications::raise(
            NoticeSpec {
                message,
                title,
                severity,
                auto_dismiss: Some(true),
                target: Some(window_id(window.entity_id())),
                source: "Knot".into(),
                system: Some(SystemDelivery {
                    command: Some(action.command.clone()),
                }),
                actions: vec![action],
            },
            cx,
        );
    }

    /// Show a terminal's tab, revealing its tool window, and focus it.
    pub(super) fn reveal_terminal(
        &mut self,
        id: TerminalSessionId,
        cx: &mut Context<Self>,
    ) -> Result<(), knot_protocol::CommandOutcome> {
        let (pane, tab) = self
            .workbench
            .read(cx)
            .terminal_tab(id)
            .ok_or(knot_protocol::CommandOutcome::InvalidTarget)?;
        self.activate_tab(pane, tab, cx);
        self.publish_tool_layout(cx);
        Ok(())
    }

    fn close_terminal(&mut self, id: TerminalSessionId, cx: &mut Context<Self>) {
        let session = cx
            .global::<ApplicationTerminalSessions>()
            .0
            .borrow_mut()
            .remove(id);
        if let Some(session) = session {
            session.update(cx, |session, cx| session.close(cx));
        }
    }

    fn close_terminal_ids(ids: impl IntoIterator<Item = TerminalSessionId>, cx: &mut App) {
        for id in ids {
            let session = cx
                .global::<ApplicationTerminalSessions>()
                .0
                .borrow_mut()
                .remove(id);
            if let Some(session) = session {
                session.update(cx, |session, cx| session.close(cx));
            }
        }
    }

    /// Stop every terminal session. Quit records the window layouts first,
    /// since they read each session's directory and name.
    pub(crate) fn close_all_terminals(cx: &mut App) {
        let ids: Vec<_> = cx
            .try_global::<ApplicationTerminalSessions>()
            .map(|sessions| sessions.0.borrow().sessions.keys().copied().collect())
            .unwrap_or_default();
        Self::close_terminal_ids(ids, cx);
    }

    /// Give Knot-side focus to `focus` and have the window follow. The
    /// workbench's focus lands on the modal while one is open.
    fn set_focus(&mut self, focus: Focus, cx: &mut Context<Self>) {
        self.focus = match focus {
            Focus::Workbench | Focus::Modal => self.workbench_layer(),
            other => other,
        };
        self.focus_moved(cx);
        self.follow_focus(cx);
        // After the window follows, so released keys reach what took focus.
        self.release_keys_for_focus(cx);
    }

    /// Return focus to the focused pane's active surface when a context menu
    /// closes, unless focus has moved on to another layer.
    pub(super) fn close_popup_focus(&mut self, cx: &mut Context<Self>) {
        if self.focus == Focus::Popup {
            self.focus_active_surface(cx);
        }
    }

    /// Focus the focused pane's active surface.
    pub(super) fn focus_active_surface(&mut self, cx: &mut Context<Self>) {
        self.set_focus(Focus::Workbench, cx);
    }

    /// Follow a change of Knot-side focus.
    fn focus_moved(&mut self, cx: &mut Context<Self>) {
        self.save_unfocused_document(cx);
        self.follow_center_editor(cx);
    }

    /// Save the document of the editor that had Knot-side focus when focus has
    /// moved to something else. Overlays and menus are not a move: the
    /// editor keeps its place until focus returns to the workbench.
    fn save_unfocused_document(&mut self, cx: &mut Context<Self>) {
        if self.focus != Focus::Workbench {
            return;
        }
        let workbench = self.workbench.read(cx);
        let current = workbench
            .focused_pane()
            .and_then(|pane| workbench.view_node(pane.active_tab(), cx))
            .and_then(|root| root.focused_leaf().editor.clone())
            .and_then(|view| {
                let model = view.read(cx).editor().read(cx).model().clone();
                let documents = cx.try_global::<ApplicationDocuments>()?.0.clone();
                let documents = documents.read(cx);
                let id = documents.document_for_model(&model)?;
                Some(documents.get(id)?.identity())
            });
        let previous = std::mem::replace(&mut self.focus_document, current);
        if let Some(previous) = previous.filter(|previous| Some(*previous) != current) {
            super::autosave::focus_lost(previous, cx);
        }
    }

    /// Focus `pane`'s active surface.
    fn focus_pane_surface(&mut self, pane: PaneId, cx: &mut Context<Self>) {
        self.workbench.update(cx, |workbench, _| {
            workbench.focus_pane(pane);
        });
        self.focus_active_surface(cx);
    }

    /// What has Knot-side focus, by identity. Reading it never reads a view,
    /// so a view handling input may ask.
    fn focus_target(&self, cx: &App) -> FocusTarget {
        let pane = self.workbench.read(cx).focused_pane();
        FocusTarget {
            layer: self.focus,
            pane: pane.map(|pane| pane.id()),
            tab: pane.map(|pane| pane.active_tab_id()),
        }
    }

    /// The focus handle of what has Knot-side focus.
    fn focused_handle(&self, cx: &App) -> Option<FocusHandle> {
        match self.focus {
            Focus::Workbench => {
                let workbench = self.workbench.read(cx);
                match workbench.focused_pane_id() {
                    Some(_) => workbench
                        .focused_command_view()
                        .map(|view| view.focus_handle(cx)),
                    None => Some(self.empty_center_focus(cx)),
                }
            }
            Focus::Modal => self.modal_view().map(|view| view.read(cx).focus_handle(cx)),
            Focus::Palette => self
                .command_palette
                .as_ref()
                .map(|palette| palette.picker().read(cx).focus_handle(cx)),
            Focus::Transient => self
                .transient
                .as_ref()
                .and_then(|active| active.focus.clone()),
            // The menu holds native focus itself.
            Focus::Popup => None,
        }
    }

    /// Have the attached native window focus what has Knot-side focus once the
    /// current update ends, so a caller may hold the window.
    fn follow_focus(&mut self, cx: &mut Context<Self>) {
        let Some(native_window) = self.input_window() else {
            // Without a native window nothing reports the focus change back.
            #[cfg(any(test, feature = "test-support"))]
            self.record_focused_tab(cx);
            return;
        };
        let window = cx.weak_entity();
        cx.defer(move |cx| {
            let Some(handle) = window
                .upgrade()
                .and_then(|window| window.read(cx).focused_handle(cx))
            else {
                return;
            };
            let _ = native_window.update(cx, |_, window, cx| {
                // Focus inside the view, such as in its menu, stays there.
                if !handle.contains_focused(window, cx) {
                    window.focus(&handle, cx);
                }
            });
        });
    }

    /// Whether the focused view inside `tab` is an editor.
    fn leaf_is_editor(&self, tab: &super::workbench::WorkbenchTab, cx: &App) -> bool {
        self.workbench
            .read(cx)
            .view_node(tab, cx)
            .is_some_and(|root| root.focused_leaf().editor.is_some())
    }

    /// Remember the focused editor tab, as a native window's focus event does.
    #[cfg(any(test, feature = "test-support"))]
    fn record_focused_tab(&mut self, cx: &App) {
        if self.focus != Focus::Workbench {
            return;
        }
        let Some(pane) = self.workbench.read(cx).focused_pane() else {
            return;
        };
        if let Some(document) = pane.active_tab().document_id() {
            self.last_focused_document = Some(document);
        }
        if self.leaf_is_editor(pane.active_tab(), cx) {
            self.last_focused_editor_tab = Some(pane.active_tab_id());
        }
    }

    pub(crate) fn key_contexts(&self) -> &knot_model::commands::condition::KeyContexts {
        &self.key_contexts
    }

    /// Set or clear `owner`'s key context `name` in this window, with `None`
    /// Knot's own, which commands' conditions and bindings see.
    pub(crate) fn set_window_key(
        &mut self,
        owner: Option<knot_protocol::ExtensionKey>,
        name: &str,
        active: bool,
        cx: &mut Context<Self>,
    ) {
        if self.key_contexts.set(owner, name, active) {
            cx.notify();
        }
    }

    /// Clear every window key context `owner` set.
    pub(crate) fn remove_window_keys_of(
        &mut self,
        owner: knot_protocol::ExtensionKey,
        cx: &mut Context<Self>,
    ) {
        if self.key_contexts.remove_owner(Some(owner)) {
            cx.notify();
        }
    }

    /// The URIs of the window's workspace roots.
    pub(crate) fn workspace_roots(&self) -> Vec<knot_model::resource::ResourceUri> {
        self.workspace
            .snapshot()
            .roots()
            .iter()
            .map(|root| root.uri.clone())
            .collect()
    }

    /// The resource a command captured on `target` acts on: `row`, the tree
    /// row it was invoked on, else the selected row of the focused tree,
    /// else the document of the target's editor.
    pub(crate) fn target_resource(
        &self,
        target: &ProductCommandTarget,
        row: Option<knot_protocol::TreeResource>,
        cx: &App,
    ) -> Option<knot_protocol::CommandResource> {
        use super::workbench::CommandView;
        let resource = match row {
            Some(row) => row,
            None => match target.command_view(cx)? {
                CommandView::Extension(view) if target.view.is_some() => {
                    view.selected_tree_resource(cx)?
                }
                CommandView::Editor(_) => knot_protocol::TreeResource {
                    uri: cx
                        .global::<ApplicationDocuments>()
                        .0
                        .read(cx)
                        .get(target.document_id(cx).ok()?)?
                        .resource_uri()?
                        .to_string(),
                    kind: knot_protocol::TreeResourceKind::File,
                },
                _ => return None,
            },
        };
        knot_model::commands::resource::command_resource(
            &resource.uri,
            resource.kind,
            &self.workspace_roots(),
        )
    }

    /// `target` with the resource it acts on.
    pub(crate) fn with_resource(
        &self,
        mut target: ProductCommandTarget,
        cx: &App,
    ) -> ProductCommandTarget {
        target.resource = self.target_resource(&target, None, cx);
        target
    }

    /// The target of a command invoked on a tree row that stands for `row`,
    /// in the focused tree.
    pub(crate) fn capture_row_target(
        &mut self,
        row: Option<knot_protocol::TreeResource>,
        cx: &mut Context<Self>,
    ) -> ProductCommandTarget {
        let mut target = self.capture_command_target(cx);
        if row.is_some() {
            target.resource = self.target_resource(&target, row, cx);
        }
        target
    }

    /// The focused pane's active tab, with whether its view has focus, or
    /// the modal's focused view while the modal, or a menu over it, has
    /// focus.
    pub(crate) fn capture_command_target(
        &mut self,
        cx: &mut Context<Self>,
    ) -> ProductCommandTarget {
        if (self.focus == Focus::Modal || self.focus == Focus::Popup)
            && let Some(target) = self.modal_target(cx)
        {
            return target;
        }
        let workbench = self.workbench.read(cx);
        let focused = matches!(self.focus, Focus::Workbench | Focus::Popup);
        let pane = workbench.focused_pane();
        if pane.is_none()
            && focused
            && let Some(target) = self.empty_center_target(cx)
        {
            return target;
        }
        let view = pane
            .and_then(|pane| workbench.command_view(pane.active_tab()))
            .and_then(|view| match view {
                super::workbench::CommandView::Extension(extension) if focused => {
                    Some(extension.instance_id(cx))
                }
                _ => None,
            });
        let target = ProductCommandTarget {
            window: cx.entity().downgrade(),
            workbench: self.workbench.downgrade(),
            tab: pane.map(|pane| {
                let tab = pane.active_tab();
                TargetTab {
                    pane: pane.id(),
                    tab: tab.id(),
                    surface: tab.surface_id(),
                    presentation: tab.presentation(),
                }
            }),
            focused,
            view,
            leaf: pane.and_then(|pane| workbench.focused_leaf(pane.active_tab(), cx)),
            layout: None,
            active_editor: self.active_center_editor(cx),
            resource: None,
        };
        self.with_resource(target, cx)
    }

    /// The editor of the center's active tab, at the view that has or last
    /// had focus in it; none when that tab shows no editor there.
    pub(crate) fn active_center_editor(
        &self,
        cx: &App,
    ) -> Option<WeakEntity<super::editor::EditorView>> {
        let workbench = self.workbench.read(cx);
        let pane = workbench.pane(workbench.center_pane()?)?;
        let root = workbench.view_node(pane.active_tab(), cx)?;
        root.focused_leaf().editor.as_ref().map(Entity::downgrade)
    }

    /// The empty center's layout view while the center is empty and a
    /// package registered one.
    pub(super) fn shown_empty_center(
        &self,
        cx: &App,
    ) -> Option<&Entity<super::layout_view::LayoutView>> {
        if self.workbench.read(cx).center().is_some() {
            return None;
        }
        self.empty_center.as_ref().map(|(_, view)| view.layout())
    }

    /// The handle the empty center focuses: its layout's focused view, else
    /// the blank surface's.
    fn empty_center_focus(&self, cx: &App) -> FocusHandle {
        match self.shown_empty_center(cx) {
            Some(layout) => layout.focus_handle(cx),
            None => self.empty_focus.clone(),
        }
    }

    /// Whether `handle` is the focus handle of a view in the shown empty
    /// center's layout.
    fn empty_center_holds(&self, handle: &FocusHandle, cx: &App) -> bool {
        self.shown_empty_center(cx).is_some_and(|layout| {
            let layout = layout.read(cx);
            layout.focus_handle(cx) == *handle
                || layout
                    .target()
                    .command_view()
                    .is_some_and(|view| view.focus_handle(cx) == *handle)
        })
    }

    /// The view commands act on in the shown empty center's layout.
    pub(super) fn empty_center_command_view(
        &self,
        cx: &App,
    ) -> Option<super::workbench::CommandView> {
        self.shown_empty_center(cx)?
            .read(cx)
            .target()
            .command_view()
    }

    /// The target of a command run in the shown empty center's layout, at its
    /// focused view; none before the layout has views.
    fn empty_center_target(&self, cx: &Context<Self>) -> Option<ProductCommandTarget> {
        use super::view_tree::ViewTree as _;
        let layout = self.shown_empty_center(cx)?;
        let view = self.empty_center_command_view(cx)?;
        Some(self.with_resource(
            ProductCommandTarget {
                window: cx.entity().downgrade(),
                workbench: self.workbench.downgrade(),
                tab: None,
                focused: true,
                view: match view {
                    super::workbench::CommandView::Extension(extension) => {
                        Some(extension.instance_id(cx))
                    }
                    _ => None,
                },
                leaf: Some(layout.view_node(cx).focused_leaf().id),
                layout: Some(WindowLayout::Center(layout.downgrade())),
                active_editor: None,
                resource: None,
            },
            cx,
        ))
    }

    /// Run the command of a clicked contribution against the view that was
    /// clicked, with the contribution's current `range` added to its
    /// arguments.
    fn run_contribution_action(
        &mut self,
        action: &super::editor::EditorContributionAction,
        cx: &mut Context<Self>,
    ) {
        let Some(target) = self.clicked_view_target(&action.focus, cx) else {
            return;
        };
        let mut arguments = action.command.arguments.clone();
        arguments.insert(
            "range".to_owned(),
            knot_protocol::CommandArgumentValue::Object(
                [
                    (
                        "startByteOffset".to_owned(),
                        knot_protocol::CommandArgumentValue::Number(
                            action.range.start_byte_offset as f64,
                        ),
                    ),
                    (
                        "endByteOffset".to_owned(),
                        knot_protocol::CommandArgumentValue::Number(
                            action.range.end_byte_offset as f64,
                        ),
                    ),
                ]
                .into(),
            ),
        );
        let command = knot_protocol::Command {
            name: action.command.name.as_str().into(),
            arguments: knot_protocol::CommandArgumentValue::Object(arguments),
        };
        self.dispatch_command(command, target, cx);
    }

    /// The target of a command a click runs in the view holding `focus`: its
    /// tab, and that view as the focused one.
    fn clicked_view_target(
        &self,
        focus: &WeakFocusHandle,
        cx: &Context<Self>,
    ) -> Option<ProductCommandTarget> {
        let focus = focus.upgrade()?;
        let workbench = self.workbench.read(cx);
        let found = workbench.panes().iter().find_map(|pane| {
            pane.tabs().iter().find_map(|tab| {
                let view = workbench.command_view(tab)?;
                (view.focus_handle(cx) == focus).then(|| (pane.id(), tab, view))
            })
        });
        let Some((pane, tab, view)) = found else {
            return self
                .empty_center_holds(&focus, cx)
                .then(|| self.empty_center_target(cx))
                .flatten();
        };
        Some(self.with_resource(
            ProductCommandTarget {
                window: cx.entity().downgrade(),
                workbench: self.workbench.downgrade(),
                tab: Some(TargetTab {
                    pane,
                    tab: tab.id(),
                    surface: tab.surface_id(),
                    presentation: tab.presentation(),
                }),
                focused: true,
                view: match &view {
                    super::workbench::CommandView::Extension(extension) => {
                        Some(extension.instance_id(cx))
                    }
                    _ => None,
                },
                leaf: workbench.focused_leaf(tab, cx),
                layout: None,
                active_editor: None,
                resource: None,
            },
            cx,
        ))
    }

    /// The target of a command run from the toolbar of `composite`: its tab
    /// and the view focused there, wherever focus is.
    fn toolbar_target(
        &self,
        composite: &Entity<super::composite_view::CompositeView>,
        cx: &Context<Self>,
    ) -> Option<ProductCommandTarget> {
        let workbench = self.workbench.read(cx);
        let found = workbench.panes().iter().find_map(|pane| {
            let tab = pane
                .tabs()
                .iter()
                .find(|tab| workbench.composite_view(tab) == Some(composite))?;
            Some((pane.id(), tab, workbench.focused_leaf(tab, cx)))
        });
        let (pane, tab, leaf) = found?;
        Some(self.tab_command_target(pane, tab, leaf, cx))
    }

    /// The target of a command run from the controls or toolbar of the layout
    /// tool window `layout`.
    fn layout_target(
        &self,
        layout: &Entity<super::layout_view::LayoutView>,
        cx: &Context<Self>,
    ) -> Option<ProductCommandTarget> {
        if self.shown_empty_center(cx) == Some(layout) {
            return self.empty_center_target(cx);
        }
        if self.modal_view() == Some(layout) {
            return self.modal_target(cx);
        }
        let workbench = self.workbench.read(cx);
        let found = workbench
            .tool_presenting(layout.entity_id())
            .and_then(|tool| workbench.tool_tab(tool))
            .and_then(|(pane, tab)| {
                let tab = workbench.tab(pane, tab)?;
                Some((pane, tab, workbench.focused_leaf(tab, cx)))
            });
        let (pane, tab, leaf) = found?;
        Some(self.tab_command_target(pane, tab, leaf, cx))
    }

    /// The target of a command run from the toolbar of the editor popover
    /// `popover`: the tab of the editor it floats over, and that editor.
    fn popover_target(
        &self,
        popover: EntityId,
        cx: &Context<Self>,
    ) -> Option<ProductCommandTarget> {
        let workbench = self.workbench.read(cx);
        let found = workbench.panes().iter().find_map(|pane| {
            pane.tabs().iter().find_map(|tab| {
                let root = workbench.view_node(tab, cx)?;
                let path = root.path_to(popover)?;
                let editor = path.len().checked_sub(2).map(|index| path[index].id)?;
                Some((pane.id(), tab, Some(editor)))
            })
        });
        let (pane, tab, leaf) = found?;
        Some(self.tab_command_target(pane, tab, leaf, cx))
    }

    fn run_toolbar_command(
        &mut self,
        composite: &Entity<super::composite_view::CompositeView>,
        command: knot_protocol::Command,
        cx: &mut Context<Self>,
    ) -> Option<crate::app::running::Completion> {
        let target = self.toolbar_target(composite, cx)?;
        Some(self.dispatch_command(command, target, cx))
    }

    fn run_layout_command(
        &mut self,
        layout: &Entity<super::layout_view::LayoutView>,
        command: knot_protocol::Command,
        cx: &mut Context<Self>,
    ) -> Option<crate::app::running::Completion> {
        let target = self.layout_target(layout, cx)?;
        Some(self.dispatch_command(command, target, cx))
    }

    fn run_popover_command(
        &mut self,
        popover: EntityId,
        command: knot_protocol::Command,
        cx: &mut Context<Self>,
    ) -> Option<crate::app::running::Completion> {
        let target = self.popover_target(popover, cx)?;
        Some(self.dispatch_command(command, target, cx))
    }

    /// The commands whose condition is false for what a button's target
    /// shows; none when the target is gone.
    pub(crate) fn target_unavailable(
        &self,
        target: Option<ProductCommandTarget>,
        cx: &App,
    ) -> std::collections::BTreeSet<String> {
        target.map_or_else(Default::default, |target| {
            Self::unavailable_commands(&self.context_scope(&target, cx), cx)
        })
    }

    /// The commands whose condition is false for a view of `kind` that is
    /// not necessarily focused, as a tree's action buttons see it.
    pub(crate) fn view_unavailable(
        &self,
        kind: &str,
        cx: &App,
    ) -> std::collections::BTreeSet<String> {
        Self::unavailable_commands(&self.view_scope(kind, None, cx), cx)
    }

    /// What conditions are evaluated against for a view of `kind` that is not
    /// necessarily focused, acting on a resource of kind `resource`.
    pub(crate) fn view_scope(
        &self,
        kind: &str,
        resource: Option<knot_protocol::CommandResourceKind>,
        cx: &App,
    ) -> knot_model::commands::condition::ContextScope {
        knot_model::commands::condition::ContextScope {
            view: Some(kind.to_owned()),
            resource,
            window: self.key_contexts.clone(),
            roots: self.workspace_roots(),
            ..Self::application_scope(cx)
        }
    }

    pub(crate) fn layout_unavailable(
        &self,
        layout: &Entity<super::layout_view::LayoutView>,
        cx: &Context<Self>,
    ) -> std::collections::BTreeSet<String> {
        self.target_unavailable(self.layout_target(layout, cx), cx)
    }

    /// The target of a command run in `tab`, which holds the view `leaf`.
    fn tab_command_target(
        &self,
        pane: PaneId,
        tab: &knot_model::workbench::WorkbenchTab,
        leaf: Option<EntityId>,
        cx: &Context<Self>,
    ) -> ProductCommandTarget {
        let workbench = self.workbench.read(cx);
        self.with_resource(
            ProductCommandTarget {
                window: cx.entity().downgrade(),
                workbench: self.workbench.downgrade(),
                tab: Some(TargetTab {
                    pane,
                    tab: tab.id(),
                    surface: tab.surface_id(),
                    presentation: tab.presentation(),
                }),
                focused: true,
                view: match workbench.command_view(tab) {
                    Some(super::workbench::CommandView::Extension(extension)) => {
                        Some(extension.instance_id(cx))
                    }
                    _ => None,
                },
                leaf,
                layout: None,
                active_editor: None,
                resource: None,
            },
            cx,
        )
    }

    pub(crate) fn dispatch_command(
        &mut self,
        command: knot_protocol::Command,
        target: ProductCommandTarget,
        cx: &mut Context<Self>,
    ) -> crate::app::running::Completion {
        Self::command_dispatcher(cx)
            .update(cx, |dispatcher, cx| {
                dispatcher.dispatch(command, target, cx)
            })
            .completion
    }

    pub(crate) fn dispatch_source(
        &mut self,
        command: knot_protocol::Command,
        cx: &mut Context<Self>,
    ) {
        let target = self.capture_command_target(cx);
        self.dispatch_command(command, target, cx);
    }

    #[cfg(test)]
    fn open_command_palette(&mut self, cx: &mut Context<Self>) {
        let origin = self.capture_command_target(cx);
        self.open_command_palette_from(origin, cx);
    }

    /// The keymap view kind of a captured target's focused tab; contributed
    /// frames and native tools share this path instead of a window-level
    /// special case.
    fn target_view_kind(target: &ProductCommandTarget, cx: &App) -> Option<String> {
        target
            .command_view(cx)
            .filter(|_| target.focused)
            .map(|view| Self::command_view_kind(&view, cx))
    }

    fn command_view_kind(view: &super::workbench::CommandView, cx: &App) -> String {
        match view {
            super::workbench::CommandView::Editor(view) => {
                if view.read(cx).editor().read(cx).bars().focused().is_some() {
                    "bar".to_owned()
                } else {
                    "editor".to_owned()
                }
            }
            super::workbench::CommandView::Terminal(_) => "terminal".to_owned(),
            super::workbench::CommandView::Web(_) => "web".to_owned(),
            super::workbench::CommandView::Extension(view) => view.kind(cx),
            super::workbench::CommandView::Controls(_) => "controls".to_owned(),
        }
    }

    /// Runs Search Everywhere on its Actions tab when that command is
    /// registered, else opens the fallback palette.
    pub(crate) fn show_command_palette_from(
        &mut self,
        origin: ProductCommandTarget,
        cx: &mut Context<Self>,
    ) {
        let search = Self::command_dispatcher(cx)
            .read(cx)
            .catalog()
            .borrow()
            .resolve(SEARCH_EVERYWHERE_COMMAND)
            .is_ok();
        if !search {
            self.open_command_palette_from(origin, cx);
            return;
        }
        let command = knot_protocol::Command {
            name: SEARCH_EVERYWHERE_COMMAND.into(),
            arguments: knot_protocol::CommandArgumentValue::Object(
                [(
                    "tab".to_owned(),
                    knot_protocol::CommandArgumentValue::String("actions".to_owned()),
                )]
                .into(),
            ),
        };
        self.dispatch_command(command, origin, cx);
    }

    fn open_command_palette_from(&mut self, origin: ProductCommandTarget, cx: &mut Context<Self>) {
        // Nothing opens over a modal.
        if self.modal.is_some() {
            return;
        }
        let scope = self.context_scope(&origin, cx);
        let definitions = Self::command_dispatcher(cx)
            .read(cx)
            .definitions()
            .filter(|definition| definition.available(&scope))
            .collect::<Vec<_>>();
        let palette = CommandPalette::new(definitions, origin, cx);
        let picker = palette.picker().clone();
        let subscription = cx.subscribe(&picker, |this, _picker, event: &PickerEvent, cx| {
            if matches!(event, PickerEvent::Highlighted(_)) {
                return;
            }
            let Some(palette) = this.command_palette.take() else {
                return;
            };
            this.command_palette_subscription = None;
            // Give focus back before dispatch, so a command that moves focus
            // or opens a transient takes it from the origin.
            this.restore_palette_origin_focus(&palette.origin(), cx);
            if let PickerEvent::Confirmed(entry) = event {
                let command = palette.command(*entry);
                this.dispatch_holding_keys(command, palette.origin(), cx);
            }
            this.refocus_active_transient(cx);
            cx.notify();
        });
        self.command_palette = Some(palette);
        self.command_palette_subscription = Some(subscription);
        self.set_focus(Focus::Palette, cx);
        cx.notify();
    }

    /// Free unless a transient interaction is open, or a modal, which
    /// nothing opens over.
    fn transient_slot_free(&self) -> Result<(), TransientError> {
        if self.transient.is_some() || self.modal.is_some() {
            Err(TransientError::OperationInProgress)
        } else {
            Ok(())
        }
    }

    /// Settle the interaction shown. A picker shown for a row of the picker
    /// below brings that one back when it is cancelled, and otherwise settles
    /// it as dismissed.
    fn finish_transient(&mut self, outcome: TransientOutcome, cx: &mut Context<Self>) {
        let Some(mut active) = self.transient.take() else {
            return;
        };
        if let Some(mut below) = active.below.take() {
            if outcome == TransientOutcome::Cancelled {
                active.settle(outcome);
                self.show_below(*below, cx);
                return;
            }
            below.settle(TransientOutcome::Dismissed);
        }
        let accepted = matches!(
            outcome,
            TransientOutcome::Picker(..)
                | TransientOutcome::PickerAlternate(..)
                | TransientOutcome::PickerQuery { .. }
                | TransientOutcome::PickerAction(..)
                | TransientOutcome::Input(..)
        );
        active.settle(outcome);
        if active.focus.is_some() {
            if accepted && let Some(invocation) = active.owner.and_then(|owner| owner.invocation) {
                self.hold_keys_after_accepting(invocation, active.restore_focus, cx);
            }
            self.set_focus(active.restore_focus, cx);
        }
        cx.notify();
    }

    /// Hold later input until the command whose interaction was accepted
    /// settles, so keys typed after Enter reach what it opens. The held view
    /// is the one focus returns to.
    fn hold_keys_after_accepting(
        &mut self,
        invocation: knot_protocol::CommandInvocationId,
        restore_focus: Focus,
        cx: &mut Context<Self>,
    ) {
        let focus = FocusTarget {
            layer: restore_focus,
            ..self.focus_target(cx)
        };
        let editor = match (restore_focus, self.focused_command_view(cx)) {
            (
                Focus::Workbench | Focus::Modal,
                Some(super::workbench::CommandView::Editor(view)),
            ) => Some(view.read(cx).editor().clone()),
            _ => None,
        };
        if !self.retarget_picker_hold(focus, editor.clone(), cx) {
            self.hold_keys_for_command(invocation, focus, editor, cx);
        }
    }

    /// Focus the pane the palette opened from, or the focused pane when that
    /// pane is gone.
    fn restore_palette_origin_focus(
        &mut self,
        origin: &ProductCommandTarget,
        cx: &mut Context<Self>,
    ) {
        if let Some(origin) = origin.tab
            && self.workbench.read(cx).pane(origin.pane).is_some()
        {
            self.focus_pane_surface(origin.pane, cx);
        } else {
            self.focus_active_surface(cx);
        }
    }

    /// Step back from a picker shown for a row of the picker below: it
    /// settles as dismissed and the picker below shows again, waiting for no
    /// list.
    fn step_back_transient(&mut self, cx: &mut Context<Self>) {
        let Some(mut active) = self.transient.take() else {
            return;
        };
        let Some(below) = active.below.take() else {
            self.transient = Some(active);
            return;
        };
        active.settle(TransientOutcome::Dismissed);
        self.show_below(*below, cx);
    }

    fn show_below(&mut self, below: ActiveTransient, cx: &mut Context<Self>) {
        if let Some(picker) = below.picker() {
            picker.update(cx, |picker, cx| picker.cancel_open(cx));
        }
        self.transient = Some(below);
        self.set_focus(Focus::Transient, cx);
        cx.notify();
    }

    /// The picker shown, taken out of the slot, when a picker of `owner`
    /// should show in its place: it waits for the list of a row, and the
    /// two belong to one command, as when a row runs a command.
    fn take_picker_to_stack_on(
        &mut self,
        owner: Option<TransientOwner>,
        cx: &App,
    ) -> Option<Box<ActiveTransient>> {
        let root = owner?.root?;
        let active = self.transient.as_ref()?;
        let picker = active.picker()?;
        if self.modal.is_some() || active.owner?.root != Some(root) || !picker.read(cx).is_opening()
        {
            return None;
        }
        self.transient.take().map(Box::new)
    }

    fn refocus_active_transient(&mut self, cx: &mut Context<Self>) {
        if self
            .transient
            .as_ref()
            .is_some_and(|active| active.focus.is_some())
        {
            self.set_focus(Focus::Transient, cx);
        }
    }

    /// Cancel the live interaction when it belongs to the requested owner.
    /// A `None` invocation cancels any interaction of that extension lifetime.
    /// A hidden picker below the one shown is cancelled the same way.
    pub(crate) fn cancel_transient(&mut self, owner: TransientOwner, cx: &mut Context<Self>) {
        let owned = |active: &ActiveTransient| {
            active.owner.is_some_and(|active| {
                active.extension == owner.extension
                    && active.lifecycle == owner.lifecycle
                    && (owner.invocation.is_none() || active.invocation == owner.invocation)
            })
        };
        if let Some(active) = self.transient.as_mut()
            && active.below.as_deref().is_some_and(owned)
            && let Some(mut below) = active.below.take()
        {
            below.settle(TransientOutcome::Cancelled);
            active.restore_focus = below.restore_focus;
            if let Some(picker) = active.picker() {
                picker.update(cx, |picker, _| picker.set_under(Vec::new()));
            }
        }
        if self.transient.as_ref().is_some_and(owned) {
            self.finish_transient(TransientOutcome::Cancelled, cx);
        }
    }

    /// Present a lifecycle-authorized picker, or reject when another extension
    /// interaction already owns this window.
    #[cfg(test)]
    pub(crate) fn begin_picker(
        &mut self,
        owner: TransientOwner,
        title: String,
        items: Vec<knot_protocol::PickerItem>,
        highlights: Option<tokio::sync::watch::Sender<PickerHighlight>>,
        cx: &mut Context<Self>,
    ) -> Result<tokio::sync::oneshot::Receiver<TransientOutcome>, TransientError> {
        self.begin_owned_picker(Some(owner), title, items, highlights, cx)
    }

    /// As [`Self::begin_picker`], with scope tabs.
    pub(crate) fn begin_tabbed_picker(
        &mut self,
        owner: TransientOwner,
        title: String,
        items: Vec<knot_protocol::PickerItem>,
        scope: PickerScope,
        channels: (
            Option<tokio::sync::watch::Sender<PickerHighlight>>,
            Option<tokio::sync::watch::Sender<Option<PickerRequest>>>,
        ),
        cx: &mut Context<Self>,
    ) -> Result<
        (
            tokio::sync::oneshot::Receiver<TransientOutcome>,
            WeakEntity<Picker>,
        ),
        TransientError,
    > {
        self.present_entries(Some(owner), title, items, scope, channels, cx)
    }

    /// Present a picker in the transient slot. With `highlights`, the ID of
    /// the highlighted item is published as it changes, starting with the
    /// initial one.
    fn begin_owned_picker(
        &mut self,
        owner: Option<TransientOwner>,
        title: String,
        items: Vec<knot_protocol::PickerItem>,
        highlights: Option<tokio::sync::watch::Sender<PickerHighlight>>,
        cx: &mut Context<Self>,
    ) -> Result<tokio::sync::oneshot::Receiver<TransientOutcome>, TransientError> {
        self.present_entries(
            owner,
            title,
            items,
            PickerScope::default(),
            (highlights, None),
            cx,
        )
        .map(|(receiver, _)| receiver)
    }

    fn present_entries(
        &mut self,
        owner: Option<TransientOwner>,
        title: String,
        items: Vec<knot_protocol::PickerItem>,
        scope: PickerScope,
        (highlights, queries): (
            Option<tokio::sync::watch::Sender<PickerHighlight>>,
            Option<tokio::sync::watch::Sender<Option<PickerRequest>>>,
        ),
        cx: &mut Context<Self>,
    ) -> Result<
        (
            tokio::sync::oneshot::Receiver<TransientOutcome>,
            WeakEntity<Picker>,
        ),
        TransientError,
    > {
        let entries = items.into_iter().map(PickerEntry::from).collect();
        self.present_picker(
            owner,
            title,
            (Some(entries), scope),
            highlights,
            queries,
            cx,
        )
    }

    /// Present a lifecycle-authorized picker whose rows the owner supplies:
    /// each query with the active tab's ID, starting with the empty query,
    /// is published on `queries` and answered through the returned view.
    pub(crate) fn begin_queried_picker(
        &mut self,
        owner: TransientOwner,
        title: String,
        scope: PickerScope,
        highlights: tokio::sync::watch::Sender<PickerHighlight>,
        queries: tokio::sync::watch::Sender<Option<PickerRequest>>,
        cx: &mut Context<Self>,
    ) -> Result<
        (
            tokio::sync::oneshot::Receiver<TransientOutcome>,
            WeakEntity<Picker>,
        ),
        TransientError,
    > {
        self.present_picker(
            Some(owner),
            title,
            (None, scope),
            Some(highlights),
            Some(queries),
            cx,
        )
    }

    /// Present a picker over `entries`, or with supplied rows when there are
    /// none, with scope `tabs`. Entries carry the IDs that outcomes and highlights name.
    fn present_picker(
        &mut self,
        owner: Option<TransientOwner>,
        title: String,
        (entries, scope): (Option<Vec<PickerEntry>>, PickerScope),
        highlights: Option<tokio::sync::watch::Sender<PickerHighlight>>,
        queries: Option<tokio::sync::watch::Sender<Option<PickerRequest>>>,
        cx: &mut Context<Self>,
    ) -> Result<
        (
            tokio::sync::oneshot::Receiver<TransientOutcome>,
            WeakEntity<Picker>,
        ),
        TransientError,
    > {
        let below = self.take_picker_to_stack_on(owner, cx);
        if below.is_none() {
            self.transient_slot_free()?;
        }
        let restore_focus = below
            .as_ref()
            .map_or(self.focus, |below| below.restore_focus);
        let view = cx.new(|cx| match entries {
            Some(entries) => Picker::new(Some(title), entries, super::TRANSIENT_KEY_CONTEXT, cx),
            None => Picker::supplied(Some(title), super::TRANSIENT_KEY_CONTEXT, cx),
        });
        if let Some(picker) = below.as_ref().and_then(|below| below.picker()) {
            let titles = picker.read(cx).titles();
            view.update(cx, |picker, _| picker.set_under(titles));
        }
        let PickerScope {
            tabs,
            initial_tab,
            sections,
            actions,
            toggles,
            query,
            path,
            levels,
            accepts_query,
            badges_at_end,
            restore_query,
        } = scope;
        view.update(cx, |picker, _| {
            picker.set_accepts_query(accepts_query);
            picker.set_badges_at_end(badges_at_end);
        });
        if !toggles.is_empty() {
            view.update(cx, |picker, cx| {
                picker.set_toggles(
                    toggles
                        .into_iter()
                        .map(|toggle| crate::app::picker::PickerToggle {
                            id: toggle.id,
                            icon: toggle.icon,
                            tooltip: toggle.tooltip,
                            on: toggle.toggled,
                        })
                        .collect(),
                    cx,
                )
            });
        }
        if !tabs.is_empty() {
            view.update(cx, |picker, cx| {
                picker.set_tabs(
                    tabs.into_iter()
                        .map(|tab| PickerTab {
                            id: tab.id,
                            label: tab.label,
                            placeholder: tab.placeholder,
                        })
                        .collect(),
                    initial_tab,
                    cx,
                )
            });
        }
        if !sections.is_empty() {
            view.update(cx, |picker, cx| {
                picker.set_sections(
                    sections
                        .into_iter()
                        .map(|section| PickerSection {
                            id: section.id,
                            label: section.label,
                        })
                        .collect(),
                    cx,
                )
            });
        }
        if !actions.is_empty() {
            view.update(cx, |picker, cx| {
                picker.set_actions(
                    actions
                        .into_iter()
                        .map(|action| PickerAction {
                            id: action.id,
                            label: action.label,
                            icon: action.icon,
                        })
                        .collect(),
                    cx,
                )
            });
        }
        // A picker that opens with a query of its own keeps it; otherwise it
        // reopens with the last one it held in this workspace, selected.
        let workspace_key = knot_model::picker_queries::workspace_key(&self.workspace.snapshot());
        let picker_title = view.read(cx).title().map(str::to_owned);
        let remembered = if restore_query && query.is_empty() && path.is_empty() {
            workspace_key
                .as_deref()
                .zip(picker_title.as_deref())
                .and_then(|(workspace, title)| super::picker_queries::recall(workspace, title, cx))
        } else {
            None
        };
        if path.is_empty() && !query.is_empty() {
            view.update(cx, |picker, cx| picker.set_query(&query, cx));
        } else if let Some(remembered) = remembered {
            view.update(cx, |picker, cx| {
                picker.set_query(&remembered, cx);
                picker.select_query(cx);
            });
        }
        for (item, level) in path.iter().zip(levels) {
            view.update(cx, |picker, cx| {
                picker.open_level(item.clone(), level.into(), cx)
            });
        }
        if !path.is_empty() && !query.is_empty() {
            view.update(cx, |picker, cx| picker.set_query(&query, cx));
        }
        let weak = view.downgrade();
        let focus = view.read(cx).focus_handle(cx);
        fn id_of(picker: &Picker, entry: Option<usize>) -> Option<String> {
            entry.and_then(|entry| picker.entry(entry).id.clone())
        }
        fn highlight_of(picker: &Picker, entry: Option<usize>) -> PickerHighlight {
            PickerHighlight {
                id: id_of(picker, entry),
                path: picker.path(),
            }
        }
        if let Some(highlights) = &highlights {
            let picker = view.read(cx);
            highlights.send_replace(highlight_of(picker, picker.selected_entry()));
        }
        if let Some(queries) = queries.as_ref().filter(|_| view.read(cx).is_supplied()) {
            let picker = view.read(cx);
            queries.send_replace(Some(PickerRequest::Rows {
                ask: picker.ask(),
                path: picker.path(),
            }));
        }
        let subscription = cx.subscribe(
            &view,
            move |this: &mut Self, view, event: &PickerEvent, cx| {
                let outcome = match event {
                    PickerEvent::Highlighted(entry) => {
                        if let Some(highlights) = &highlights {
                            highlights.send_replace(highlight_of(view.read(cx), *entry));
                        }
                        return;
                    }
                    PickerEvent::Queried(ask) => {
                        if let Some(queries) = &queries {
                            queries.send_replace(Some(PickerRequest::Rows {
                                ask: ask.clone(),
                                path: view.read(cx).path(),
                            }));
                        }
                        return;
                    }
                    PickerEvent::Open(open) => {
                        if let Some(queries) = &queries {
                            queries.send_replace(Some(PickerRequest::Open(open.clone())));
                        }
                        return;
                    }
                    PickerEvent::Pending => {
                        if let Some(invocation) = owner.and_then(|owner| owner.invocation) {
                            let focus = this.focus_target(cx);
                            this.hold_keys_for_command(invocation, focus, None, cx);
                        }
                        return;
                    }
                    PickerEvent::Confirmed(entry) => TransientOutcome::Picker(
                        id_of(view.read(cx), Some(*entry)).expect("confirmed entry"),
                        view.read(cx).path(),
                    ),
                    // Only extension pickers tell the alternate accept key
                    // from Enter.
                    PickerEvent::Alternate(entry) => {
                        let id = id_of(view.read(cx), Some(*entry)).expect("confirmed entry");
                        let path = view.read(cx).path();
                        if owner.is_some() {
                            TransientOutcome::PickerAlternate(id, path)
                        } else {
                            TransientOutcome::Picker(id, path)
                        }
                    }
                    PickerEvent::QueryAccepted(ask, entry) => TransientOutcome::PickerQuery {
                        query: ask.query.clone(),
                        toggled: ask.toggled.clone(),
                        highlighted: id_of(view.read(cx), *entry),
                        path: view.read(cx).path(),
                    },
                    PickerEvent::Action(item, action, query) => TransientOutcome::PickerAction(
                        item.clone(),
                        action.clone(),
                        query.clone(),
                        view.read(cx).path(),
                    ),
                    PickerEvent::Dismissed => TransientOutcome::Dismissed,
                    PickerEvent::Back => {
                        this.step_back_transient(cx);
                        return;
                    }
                };
                if let Some((workspace, title)) = workspace_key
                    .as_deref()
                    .zip(picker_title.as_deref())
                    .filter(|_| restore_query)
                {
                    let held = view.read(cx).rows_query().to_owned();
                    super::picker_queries::remember(workspace, title, &held, cx);
                }
                this.finish_transient(outcome, cx);
            },
        );
        let (completion, receiver) = tokio::sync::oneshot::channel();
        self.transient = Some(ActiveTransient {
            owner,
            surface: Some(TransientSurface::Picker(view)),
            focus: Some(focus),
            completion: Some(completion),
            restore_focus,
            _subscription: Some(subscription),
            below,
        });
        self.set_focus(Focus::Transient, cx);
        cx.notify();
        Ok((receiver, weak))
    }

    /// Present a lifecycle-authorized single-line input, or reject when another
    /// extension interaction already owns this window. With `changes`, the
    /// value is published as it changes, starting with the initial one; the
    /// returned view takes the owner's messages.
    pub(crate) fn begin_input(
        &mut self,
        owner: TransientOwner,
        spec: InputSpec,
        changes: Option<tokio::sync::watch::Sender<Option<String>>>,
        cx: &mut Context<Self>,
    ) -> Result<
        (
            tokio::sync::oneshot::Receiver<TransientOutcome>,
            WeakEntity<InputView>,
        ),
        TransientError,
    > {
        self.begin_owned_input(Some(owner), spec, changes, cx)
    }

    /// Present an input, owned by an extension or by the application.
    pub(crate) fn begin_owned_input(
        &mut self,
        owner: Option<TransientOwner>,
        spec: InputSpec,
        changes: Option<tokio::sync::watch::Sender<Option<String>>>,
        cx: &mut Context<Self>,
    ) -> Result<
        (
            tokio::sync::oneshot::Receiver<TransientOutcome>,
            WeakEntity<InputView>,
        ),
        TransientError,
    > {
        self.transient_slot_free()?;
        let restore_focus = self.focus;
        let view = cx.new(|cx| InputView::new(spec, changes, cx));
        let weak = view.downgrade();
        let focus = view.read(cx).focus_handle(cx);
        let subscription = cx.subscribe(&view, |this: &mut Self, _view, event: &InputEvent, cx| {
            this.finish_transient(
                match event {
                    InputEvent::Accepted { value, highlighted } => {
                        TransientOutcome::Input(value.clone(), *highlighted)
                    }
                    InputEvent::Dismissed => TransientOutcome::Dismissed,
                },
                cx,
            );
        });
        let (completion, receiver) = tokio::sync::oneshot::channel();
        self.transient = Some(ActiveTransient {
            owner,
            surface: Some(TransientSurface::Input(view)),
            focus: Some(focus),
            completion: Some(completion),
            restore_focus,
            _subscription: Some(subscription),
            below: None,
        });
        self.set_focus(Focus::Transient, cx);
        cx.notify();
        Ok((receiver, weak))
    }

    /// Present the native confirmation prompt, settling the shared slot when it
    /// is answered.
    pub(crate) fn begin_confirmation(
        &mut self,
        owner: Option<TransientOwner>,
        text: PromptText,
        confirm_label: String,
        cancel_label: String,
        cx: &mut Context<Self>,
    ) -> Result<tokio::sync::oneshot::Receiver<TransientOutcome>, TransientError> {
        self.transient_slot_free()?;
        let restore_focus = self.focus;
        let prompt = self.prompt(
            PromptLevel::Warning,
            text.title,
            text.message,
            vec![
                PromptButton::new(confirm_label),
                PromptButton::cancel(cancel_label),
            ],
            cx,
        );
        let (completion, receiver) = tokio::sync::oneshot::channel();
        self.transient = Some(ActiveTransient {
            owner,
            surface: None,
            focus: None,
            completion: Some(completion),
            restore_focus,
            _subscription: None,
            below: None,
        });
        cx.spawn(async move |this, cx| {
            let outcome = match prompt.await {
                Ok(0) => TransientOutcome::Confirmed,
                _ => TransientOutcome::Dismissed,
            };
            let _ = this.update(cx, |this, cx| this.finish_transient(outcome, cx));
        })
        .detach();
        cx.notify();
        Ok(receiver)
    }

    /// Present the native directory prompt, settling the shared slot when it is
    /// answered. Path validation and normalization belong to the caller.
    pub(crate) fn begin_folder_picker(
        &mut self,
        owner: Option<TransientOwner>,
        cx: &mut Context<Self>,
    ) -> Result<tokio::sync::oneshot::Receiver<TransientOutcome>, TransientError> {
        self.transient_slot_free()?;
        let restore_focus = self.focus;
        let selection: OpenDialogFuture =
            if let Some(dialog) = cx.try_global::<ApplicationOpenDialog>() {
                dialog.0.select()
            } else {
                let selection = cx.prompt_for_paths(PathPromptOptions {
                    files: false,
                    directories: true,
                    multiple: false,
                    prompt: Some("Choose Folder".into()),
                });
                Box::pin(async move {
                    match selection.await {
                        Ok(Ok(Some(paths))) => paths
                            .into_iter()
                            .next()
                            .map(OpenDialogOutcome::Selected)
                            .unwrap_or(OpenDialogOutcome::Cancelled),
                        Ok(Ok(None)) => OpenDialogOutcome::Cancelled,
                        Ok(Err(error)) => OpenDialogOutcome::Failed(error.to_string()),
                        Err(error) => OpenDialogOutcome::Failed(error.to_string()),
                    }
                })
            };
        let (completion, receiver) = tokio::sync::oneshot::channel();
        self.transient = Some(ActiveTransient {
            owner,
            surface: None,
            focus: None,
            completion: Some(completion),
            restore_focus,
            _subscription: None,
            below: None,
        });
        cx.spawn(async move |this, cx| {
            let outcome = match selection.await {
                OpenDialogOutcome::Selected(path) => TransientOutcome::Folder(path),
                OpenDialogOutcome::Cancelled => TransientOutcome::Dismissed,
                OpenDialogOutcome::Failed(message) => TransientOutcome::Failed(message),
            };
            let _ = this.update(cx, |this, cx| this.finish_transient(outcome, cx));
        })
        .detach();
        cx.notify();
        Ok(receiver)
    }

    fn render_transient(&self) -> Option<AnyElement> {
        self.transient.as_ref().and_then(|active| active.render())
    }

    fn documents(cx: &App) -> Entity<DocumentCollection> {
        cx.global::<ApplicationDocuments>().0.clone()
    }

    pub(crate) fn filesystems(cx: &App) -> Arc<FileSystemProviderRegistry> {
        cx.global::<ApplicationFileSystems>().0.clone()
    }

    #[cfg(any(test, feature = "test-support"))]
    fn new_tab(&mut self, cx: &mut Context<Self>) {
        let pane = self.workbench.read(cx).focused_pane_id();
        self.new_document_in_pane(pane, cx);
    }

    fn new_document_in_pane(
        &mut self,
        pane: Option<PaneId>,
        cx: &mut Context<Self>,
    ) -> Option<(DocumentId, OpenTarget)> {
        self.new_untitled_in_pane(pane, "Untitled", "", cx)
    }

    /// The center pane a new tab beside `pane` opens in: `pane` itself when
    /// it is in the center, else the center pane, or `None` when the center
    /// is empty. A pane that no longer exists yields `Err`.
    fn center_destination(&self, pane: Option<PaneId>, cx: &App) -> Result<Option<PaneId>, ()> {
        let workbench = self.workbench.read(cx);
        match pane {
            Some(pane) => match workbench.pane_area(pane).ok_or(())? {
                Area::Center => Ok(Some(pane)),
                Area::Tool(_) => Ok(workbench.center_pane()),
            },
            None => Ok(workbench.center_pane()),
        }
    }

    /// Open an untitled document holding `text` beside `pane`, in the center,
    /// and focus it. The text is its clean state, so closing it unedited
    /// never prompts.
    fn new_untitled_in_pane(
        &mut self,
        pane: Option<PaneId>,
        title: &str,
        text: &str,
        cx: &mut Context<Self>,
    ) -> Option<(DocumentId, OpenTarget)> {
        let destination = self.center_destination(pane, cx).ok()?;
        self.next_open_generation();
        let documents = Self::documents(cx);
        let model = cx.new(|_| Buffer::new(BufferModel::from_text(text)));
        let document = documents.update(cx, |documents, cx| {
            documents.create_untitled(title.to_owned(), model, cx)
        });
        let model = documents.read(cx).get(document).unwrap().model().clone();
        let (pane, tab) = self
            .workbench
            .update(cx, |workbench, cx| match destination {
                Some(pane) => {
                    let tab = workbench
                        .open_tab_for_document(pane, document, model, cx)
                        .unwrap();
                    (pane, tab)
                }
                None => workbench.open_document_in_center(document, model, cx),
            });
        self.focus_active_surface(cx);
        cx.notify();
        Some((
            document,
            OpenTarget::at(cx.weak_entity(), &self.workbench, pane, tab, cx),
        ))
    }

    /// Opens a focused terminal starting in `directory`, or the home
    /// directory. In a container tool window it opens beside the terminal in
    /// `pane` when that is in the container, else in its last focused pane; in
    /// the center, beside `pane` or in the center pane.
    #[cfg(test)]
    fn new_terminal_in_pane(
        &mut self,
        pane: Option<PaneId>,
        location: &operations::TerminalLocation,
        directory: Option<std::path::PathBuf>,
        cx: &mut Context<Self>,
    ) -> Option<OpenTarget> {
        self.new_terminal_running_in_pane(pane, location, directory, None, cx)
    }

    /// Opens a terminal that runs `command`, or the login shell, where
    /// `location` says.
    fn new_terminal_running_in_pane(
        &mut self,
        pane: Option<PaneId>,
        location: &operations::TerminalLocation,
        directory: Option<std::path::PathBuf>,
        command: Option<CommandSpec>,
        cx: &mut Context<Self>,
    ) -> Option<OpenTarget> {
        enum Destination {
            Pane(PaneId),
            Tool(ToolFrameId),
            Center,
        }
        let destination = match location {
            operations::TerminalLocation::Container(stable_id) => {
                let workbench = self.workbench.read(cx);
                let tool = workbench.tool_by_stable_id(stable_id)?;
                let beside = pane.filter(|pane| {
                    workbench.pane_tool(*pane) == Some(tool)
                        && workbench.pane(*pane).is_some_and(|pane| {
                            matches!(pane.active_tab().surface_id(), TabSurfaceId::Terminal(_))
                        })
                });
                match beside {
                    Some(pane) => Destination::Pane(pane),
                    None => Destination::Tool(tool),
                }
            }
            operations::TerminalLocation::Center => match self.center_destination(pane, cx).ok()? {
                Some(pane) => Destination::Pane(pane),
                None => Destination::Center,
            },
        };
        let directory = directory.or_else(|| self.default_directory());
        let command = match command {
            Some(command) if command.key.is_some() => {
                match self.reuse_keyed_terminal(directory.clone(), command, cx) {
                    Ok(target) => return Some(target),
                    Err(command) => Some(*command),
                }
            }
            command => command,
        };
        let (id, view) = self.create_terminal_running(directory, command, cx);
        let Some((pane, tab)) = self.workbench.update(cx, |workbench, _| match destination {
            Destination::Pane(pane) => workbench
                .open_terminal_tab(pane, id, view)
                .map(|tab| (pane, tab)),
            Destination::Tool(tool) => workbench.open_terminal_in_tool(tool, id, view),
            Destination::Center => workbench.open_terminal_in_center(id, view),
        }) else {
            self.close_terminal(id, cx);
            return None;
        };
        self.focus_active_surface(cx);
        cx.notify();
        Some(OpenTarget::at(
            cx.weak_entity(),
            &self.workbench,
            pane,
            tab,
            cx,
        ))
    }

    /// Runs `command` in this window's command terminal with the same key,
    /// showing and focusing its tab. Gives the command back when none matches.
    fn reuse_keyed_terminal(
        &mut self,
        directory: Option<std::path::PathBuf>,
        command: CommandSpec,
        cx: &mut Context<Self>,
    ) -> Result<OpenTarget, Box<CommandSpec>> {
        let found = self.workbench.read(cx).tabs().find_map(|tab| {
            let TabSurfaceId::Terminal(id) = tab.surface_id() else {
                return None;
            };
            let session = Self::terminal_session(id, cx)?;
            (session.read(cx).key() == command.key.as_deref()).then_some((id, session))
        });
        let located = found.and_then(|(id, session)| {
            let (pane, tab) = self.workbench.read(cx).terminal_tab(id)?;
            Some((session, pane, tab))
        });
        let Some((session, pane, tab)) = located else {
            return Err(Box::new(command));
        };
        session.update(cx, |session, cx| session.rerun(directory, command, cx));
        self.activate_tab(pane, tab, cx);
        Ok(OpenTarget::at(
            cx.weak_entity(),
            &self.workbench,
            pane,
            tab,
            cx,
        ))
    }

    /// Open a composite view in the center, focusing it when `focus`.
    fn open_composite(
        &mut self,
        tab: crate::app::composite_view::CompositeTab,
        layout: crate::app::view_layout::GroupSpec,
        preview: bool,
        beside: Option<PaneId>,
        focus: bool,
        cx: &mut Context<Self>,
    ) -> (OpenTarget, Vec<super::workbench::ExtensionView>) {
        let window = window_id(cx.entity_id());
        let previous_focus = self.workbench.read(cx).focused_pane_id();
        let preview = preview
            && crate::app::settings::boolean(crate::app::settings::WORKBENCH_PREVIEW_TABS, cx);
        let (pane, tab, replaced) = self.workbench.update(cx, |workbench, cx| {
            workbench.open_composite_in_center(tab, layout, preview, beside, &window, cx)
        });
        self.release_replaced_preview(replaced, None, cx);
        let hosted = {
            let workbench = self.workbench.read(cx);
            workbench
                .tab(pane, tab)
                .and_then(|tab| workbench.composite_view(tab))
                .map(|view| view.read(cx).hosted_views())
                .unwrap_or_default()
        };
        for view in &hosted {
            self.observe_hosted_view(view, cx);
        }
        if focus {
            self.focus_active_surface(cx);
        } else if let Some(pane) = previous_focus {
            self.workbench
                .update(cx, |workbench, _| workbench.focus_pane(pane));
        }
        cx.notify();
        (
            OpenTarget::at(cx.weak_entity(), &self.workbench, pane, tab, cx),
            hosted,
        )
    }

    /// Replace the layout of the composite view in `pane`'s tab `tab` and
    /// return the contributed views it added.
    fn update_composite_layout(
        &mut self,
        pane: PaneId,
        tab: TabId,
        layout: crate::app::view_layout::GroupSpec,
        cx: &mut Context<Self>,
    ) -> Vec<super::workbench::ExtensionView> {
        let window = window_id(cx.entity_id());
        let change = self.workbench.update(cx, |workbench, cx| {
            workbench.update_composite_layout(pane, tab, layout, &window, cx)
        });
        let Some(change) = change else {
            return Vec::new();
        };
        for view in &change.attached {
            self.observe_hosted_view(view, cx);
        }
        if change.focus_moved && self.focus == Focus::Workbench {
            self.focus_active_surface(cx);
        }
        cx.notify();
        change.attached
    }

    #[cfg(test)]
    fn split(&mut self, direction: SplitDirection, cx: &mut Context<Self>) {
        let Some(pane) = self.workbench.read(cx).focused_pane_id() else {
            return;
        };
        let _ = self.split_pane(pane, direction, SplitPlacement::After, cx);
    }

    /// Open a new tab beside `pane`: a view of its document, or a plain shell
    /// for a terminal. A command terminal in a tool window has no split, which
    /// would open a shell among the commands.
    fn split_pane(
        &mut self,
        pane: PaneId,
        direction: SplitDirection,
        placement: SplitPlacement,
        cx: &mut Context<Self>,
    ) -> Result<(), knot_protocol::CommandOutcome> {
        let active = self
            .workbench
            .read(cx)
            .pane(pane)
            .map(|pane| pane.active_tab().surface_id());
        let terminal = match active {
            Some(TabSurfaceId::Terminal(id)) => Some(id),
            _ => None,
        };
        let in_tool_window = matches!(self.workbench.read(cx).pane_area(pane), Some(Area::Tool(_)));
        if in_tool_window
            && terminal
                .and_then(|id| Self::terminal_session(id, cx))
                .is_some_and(|session| session.read(cx).runs_command())
        {
            return Err(knot_protocol::CommandOutcome::Unavailable);
        }
        let new_session = terminal.map(|id| {
            let directory =
                Self::terminal_session_directory(id, cx).or_else(|| self.default_directory());
            self.create_terminal_in(directory, cx)
        });
        let split = self
            .workbench
            .update(cx, |workbench, cx| match new_session.clone() {
                Some((id, view)) => {
                    workbench.split_pane_with_terminal(pane, direction, placement, id, view, cx)
                }
                None => workbench.split_pane(pane, direction, placement, cx),
            });
        if split.is_some() {
            self.focus_active_surface(cx);
            cx.notify();
            Ok(())
        } else {
            if let Some((id, _)) = new_session {
                self.close_terminal(id, cx);
            }
            Err(knot_protocol::CommandOutcome::InvalidTarget)
        }
    }

    /// Make `tab` its pane's active tab and leave the focus where it is.
    fn show_tab(&mut self, pane: PaneId, tab: TabId, cx: &mut Context<Self>) {
        self.workbench.update(cx, |workbench, _| {
            let previous_focus = workbench.focused_pane_id();
            workbench.activate_tab(pane, tab);
            if let Some(previous) = previous_focus {
                workbench.focus_pane(previous);
            }
        });
        cx.notify();
    }

    fn activate_tab(&mut self, pane: PaneId, tab: TabId, cx: &mut Context<Self>) {
        let activated = self.workbench.update(cx, |workbench, _| {
            workbench.activate_tab(pane, tab);
            workbench
                .pane(pane)
                .is_some_and(|pane| pane.active_tab_id() == tab)
        });
        if activated {
            self.focus_active_surface(cx);
        }
        cx.notify();
    }

    /// Focus `editor`: its tab becomes its pane's active tab, and within a
    /// composite it becomes the focused member. Whether a tab shows it.
    pub(crate) fn focus_editor(
        &mut self,
        editor: &Entity<crate::app::editor::Editor>,
        cx: &mut Context<Self>,
    ) -> bool {
        let workbench = self.workbench.read(cx);
        let Some((pane, tab, composite)) = workbench.panes().iter().find_map(|pane| {
            pane.tabs().iter().find_map(|tab| {
                let shown = workbench
                    .view_node(tab, cx)?
                    .descendants()
                    .iter()
                    .any(|node| {
                        node.editor
                            .as_ref()
                            .is_some_and(|view| view.read(cx).editor() == editor)
                    });
                shown.then(|| (pane.id(), tab.id(), workbench.composite_view(tab).cloned()))
            })
        }) else {
            return false;
        };
        if let Some(composite) = composite {
            composite.update(cx, |composite, cx| {
                let index = composite.leaves().iter().position(|leaf| {
                    leaf.editor()
                        .is_some_and(|view| view.read(cx).editor() == editor)
                });
                if let Some(index) = index {
                    composite.set_focused_leaf(index, cx);
                }
            });
        }
        self.activate_tab(pane, tab, cx);
        true
    }

    #[cfg(any(test, feature = "test-support"))]
    fn focus_active_editor(&mut self, cx: &mut Context<Self>) {
        self.focus_active_surface(cx);
    }

    /// Raise a notice in this window for an outcome nothing else on screen
    /// shows.
    pub(super) fn raise_notice(
        &self,
        severity: Severity,
        title: impl Into<String>,
        detail: Option<String>,
        actions: Vec<NoticeAction>,
        cx: &mut Context<Self>,
    ) {
        raise_notice(
            window_id(cx.entity_id()),
            severity,
            title.into(),
            detail,
            actions,
            cx,
        );
    }
}

/// The index of the button a prompt was answered with; an error when the
/// window has no native window or it closed first.
type PromptAnswer = tokio::sync::oneshot::Receiver<usize>;

/// Ask with a native prompt in the window's native window once the current
/// update ends, so a caller may hold the window or its native window.
fn prompt(
    native_window: Option<AnyWindowHandle>,
    level: PromptLevel,
    title: String,
    detail: Option<String>,
    buttons: Vec<PromptButton>,
    cx: &mut App,
) -> PromptAnswer {
    let (sender, receiver) = tokio::sync::oneshot::channel();
    if let Some(native_window) = native_window {
        cx.defer(move |cx| {
            let Ok(answer) = native_window.update(cx, |_, window, cx| {
                window.prompt(level, &title, detail.as_deref(), &buttons, cx)
            }) else {
                return;
            };
            cx.foreground_executor()
                .spawn(async move {
                    if let Ok(answer) = answer.await {
                        let _ = sender.send(answer);
                    }
                })
                .detach();
        });
    }
    receiver
}

/// Raise a notice from Knot in the window with public ID `window`. The detail
/// becomes the message under the title; without one the title is the message.
pub(super) fn raise_notice(
    window: String,
    severity: Severity,
    title: String,
    detail: Option<String>,
    actions: Vec<NoticeAction>,
    cx: &mut App,
) {
    let (title, message) = match detail {
        Some(detail) => (Some(title), detail),
        None => (None, title),
    };
    crate::app::notifications::raise(
        NoticeSpec {
            message,
            title,
            severity,
            auto_dismiss: None,
            actions,
            target: Some(window),
            source: "Knot".into(),
            system: None,
        },
        cx,
    );
}

#[cfg(any(test, feature = "test-support"))]
fn create_untitled_document(documents: &Entity<DocumentCollection>, cx: &mut App) -> DocumentId {
    let model = cx.new(|_| Buffer::new(BufferModel::from_text("")));
    documents.update(cx, |documents, cx| {
        documents.create_untitled("Untitled", model, cx)
    })
}

fn resource_title(uri: &super::resource::ResourceUri) -> String {
    uri.as_url()
        .path_segments()
        .and_then(|mut segments| segments.rfind(|segment| !segment.is_empty()))
        .map(percent_encoding::percent_decode_str)
        .and_then(|title| title.decode_utf8().ok())
        .filter(|title| !title.is_empty())
        .map(|title| title.into_owned())
        .unwrap_or_else(|| uri.to_string())
}

#[cfg(any(test, feature = "test-support"))]
pub(crate) mod driver;
#[cfg(test)]
mod tests;
