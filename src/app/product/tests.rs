//! Product window integration tests and their shared fixtures.

mod about;
mod autosave;
mod breadcrumbs;
mod chrome;
mod closure;
mod command_resource;
mod commands;
mod composite;
mod config_error;
mod context_menus;
mod contracts;
mod contribution_clicks;
mod dock_header;
mod document_watch;
mod editing;
mod editor_api;
mod editor_bars;
mod editor_popovers;
mod editor_tabs;
mod editor_zones;
mod empty_center;
mod entitlements;
mod extension_api;
mod extension_restart;
mod file_links;
mod files;
mod folder_config;
mod headless;
mod icons;
mod interleaving;
mod jumps;
mod key_hold;
mod keybindings;
mod languages;
mod layout_controls;
mod layout_resize;
mod layout_scroll;
mod layout_tool;
mod line_actions;
mod menu_bar;
mod messages;
mod modal;
mod modal_api;
mod navigation;
mod notifications;
mod observation;
mod operations;
mod persistence;
mod previews;
mod processes;
mod providers;
mod recovery;
mod reopen;
mod resource_decorations;
mod resource_drop;
mod save_hygiene;
mod sessions;
mod settings;
mod startup;
mod status_bar;
mod stripes;
mod symbols_api;
mod terminal;
mod textobjects_api;
mod themes;
mod tool_layout;
mod tools;
mod transient;
mod tree_context_menu;
mod tree_drag;
mod tree_running;
mod tree_selection;
mod view_shown;
mod view_state;
mod web_view;
mod window_host;
mod window_restore;
mod workbench;
mod workspace_trust;
mod workspaces;
mod zoom;
use crate::test_support::settle;
use std::path::Path;
use std::sync::{Arc, Mutex};

use gpui::{
    AppContext, Focusable, Modifiers, MouseButton, TestAppContext, VisualTestContext, point, px,
};

use super::super::commands::keymaps::{ApplicationKeymaps, BindingOwner, BindingResolution};
use knot_protocol::{
    Command, CommandArgumentValue, CommandOutcome, ExtensionId, ExtensionKey, ExtensionLifecycleId,
};

use super::commands::SHOW_EXTENSION_REPORT_COMMAND;
pub(super) use super::driver::host_events::{
    held_request_count, hold_requests, release_held_requests, take_application_events,
};
pub(super) use super::driver::setup::{
    headless_window, install_globals, install_host, install_host_with_storage, install_launch_gate,
    product_window, wait_for_product_startup,
};
pub(super) use super::driver::test_tool::{TEST_TOOL_ID, install_test_tool_windows};
use super::launch::{open_tab_transfer_window, product_filesystems};
use super::operations::TerminalLocation;
use super::{
    ApplicationDocuments, ApplicationFileSystems, ApplicationOpenDialog,
    ApplicationProductCommands, ApplicationProtectedClosure, ApplicationSaveDialog,
    ApplicationTerminalSessions, ApplicationWindows, Buffer, BufferModel, CLOSE_TAB_COMMAND,
    CLOSE_WINDOW_COMMAND, DocumentCollection, Entity, KnotWindow, LaunchBatch, LaunchGate,
    NEW_COMMAND, OpenDialogFuture, OpenDialogOutcome, OpenRequest, OpenTarget,
    ProductCommandSource, ProductOpenDialog, ProductSaveDialog, QUIT_COMMAND, REDO_COMMAND,
    RefCell, SAVE_AS_COMMAND, SAVE_COMMAND, SPLIT_HORIZONTAL_COMMAND, SaveDialogFuture,
    SaveDialogOutcome, SplitDirection, UNDO_COMMAND, Workbench, WorkbenchLayout,
    create_untitled_document, install_protected_window_close,
};
use crate::app::{
    documents::DocumentState,
    filesystem::{
        FileSystemProvider, FileSystemProviderRegistry, MemoryFileSystemProvider, ProviderFuture,
        ResourceEntry, ResourceFile, ResourceStat, ResourceVersion,
    },
    resource::ResourceUri,
    workbench::TabSurfaceId,
};

/// A temporary directory as Knot holds it once it has been through a file
/// URI: without the symbolic links of macOS temporary paths, or the verbatim
/// prefix that canonicalizing adds on Windows.
fn temp_directory(temp: &tempfile::TempDir) -> std::path::PathBuf {
    let canonical = std::fs::canonicalize(temp.path()).unwrap();
    url::Url::from_directory_path(canonical)
        .unwrap()
        .to_file_path()
        .unwrap()
}

struct GatedFileSystemProvider {
    inner: Arc<dyn FileSystemProvider>,
    read_release: Mutex<Option<tokio::sync::oneshot::Receiver<()>>>,
    replace_release: Mutex<Option<tokio::sync::oneshot::Receiver<()>>>,
    /// Holds a replace after it wrote, before it returns.
    written_release: Mutex<Option<tokio::sync::oneshot::Receiver<()>>>,
}

impl FileSystemProvider for GatedFileSystemProvider {
    fn normalize(&self, uri: ResourceUri) -> ProviderFuture<'_, ResourceUri> {
        self.inner.normalize(uri)
    }

    fn enumerate(&self, uri: ResourceUri) -> ProviderFuture<'_, Vec<ResourceEntry>> {
        self.inner.enumerate(uri)
    }

    fn read(&self, uri: ResourceUri) -> ProviderFuture<'_, ResourceFile> {
        let release = self.read_release.lock().unwrap().take();
        Box::pin(async move {
            if let Some(release) = release {
                let _ = release.await;
            }
            self.inner.read(uri).await
        })
    }

    fn create(&self, uri: ResourceUri, bytes: Vec<u8>) -> ProviderFuture<'_, ResourceVersion> {
        self.inner.create(uri, bytes)
    }

    fn replace(
        &self,
        uri: ResourceUri,
        expected: ResourceVersion,
        bytes: Vec<u8>,
    ) -> ProviderFuture<'_, ResourceVersion> {
        let release = self.replace_release.lock().unwrap().take();
        let written = self.written_release.lock().unwrap().take();
        Box::pin(async move {
            if let Some(release) = release {
                let _ = release.await;
            }
            let version = self.inner.replace(uri, expected, bytes).await;
            if let Some(written) = written {
                let _ = written.await;
            }
            version
        })
    }

    fn stat(&self, uri: ResourceUri) -> ProviderFuture<'_, ResourceStat> {
        self.inner.stat(uri)
    }

    fn create_directory(&self, uri: ResourceUri) -> ProviderFuture<'_, ()> {
        self.inner.create_directory(uri)
    }

    fn rename(&self, from: ResourceUri, to: ResourceUri) -> ProviderFuture<'_, ()> {
        self.inner.rename(from, to)
    }

    fn copy(&self, from: ResourceUri, to: ResourceUri) -> ProviderFuture<'_, ()> {
        self.inner.copy(from, to)
    }

    fn delete(&self, uri: ResourceUri, permanent: bool) -> ProviderFuture<'_, ()> {
        self.inner.delete(uri, permanent)
    }
}

/// Focus the surface owning `handle` in the window's session, as a click
/// in the view would.
fn focus_view(handle: &gpui::FocusHandle, window: &mut gpui::Window, cx: &mut gpui::App) {
    let window = window.root::<KnotWindow>().flatten().expect("a window");
    window.update(cx, |window, cx| window.focus_view(handle, cx));
}

/// Settings under which a save does not touch the text.
pub(super) fn save_without_cleanup() -> crate::app::settings::ApplicationSettings {
    use crate::app::settings::{
        ApplicationSettings, FILES_INSERT_FINAL_NEWLINE, FILES_TRIM_TRAILING_WHITESPACE,
        SettingsScope,
    };
    let mut settings = ApplicationSettings::default();
    settings
        .0
        .set(
            FILES_TRIM_TRAILING_WHITESPACE.key(),
            "off".into(),
            SettingsScope::default(),
        )
        .unwrap();
    settings
        .0
        .set(
            FILES_INSERT_FINAL_NEWLINE.key(),
            false.into(),
            SettingsScope::default(),
        )
        .unwrap();
    settings
}

/// Replace recovery with a store that cannot write, so quit falls back to
/// asking about each dirty document.
pub(super) fn install_failing_recovery(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let blocker = dir.path().join("blocker");
    std::fs::write(&blocker, "not a directory").unwrap();
    cx.set_global(crate::app::recovery::ApplicationRecovery(
        crate::app::recovery::RecoveryService::new(crate::app::recovery::RecoveryStore::open(
            blocker.join("recovery.sqlite3"),
            cx.background_executor.clone(),
        )),
    ));
    cx.set_global(TestRecoveryDir(dir));
}

/// Replace recovery with a store in a file of its own, under
/// `TestRecoveryDir` as `recovery.sqlite3`, for a test that reopens it as a
/// restart would.
pub(super) fn install_file_recovery(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    cx.set_global(crate::app::recovery::ApplicationRecovery(
        crate::app::recovery::RecoveryService::new(crate::app::recovery::RecoveryStore::open(
            dir.path().join("recovery.sqlite3"),
            cx.background_executor.clone(),
        )),
    ));
    cx.set_global(TestRecoveryDir(dir));
}

#[allow(dead_code, reason = "ownership keeps the test database path alive")]
struct TestRecoveryDir(tempfile::TempDir);

impl gpui::Global for TestRecoveryDir {}

/// The notices raised so far, without the configuration warnings the test
/// platform's missing fonts raise.
fn notices(cx: &TestAppContext) -> Vec<crate::app::notifications::Notice> {
    cx.read(|cx| {
        cx.try_global::<crate::app::notifications::ApplicationNotifications>()
            .map(|global| {
                global
                    .0
                    .notices()
                    .iter()
                    .filter(|notice| notice.title.as_deref() != Some("Configuration warning"))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    })
}

/// The notice raised last, without configuration warnings.
fn latest_notice(cx: &TestAppContext) -> Option<crate::app::notifications::Notice> {
    notices(cx).pop()
}

/// The command each of `notice`'s actions runs.
fn notice_commands(notice: &crate::app::notifications::Notice) -> Vec<(&str, &str)> {
    notice
        .actions
        .iter()
        .map(|action| (action.title.as_str(), action.command.name.as_str()))
        .collect()
}

fn keymap_command(cx: &gpui::App, key: &str, view: Option<&str>) -> Option<String> {
    match cx.global::<ApplicationKeymaps>().0.resolve(
        &crate::app::keys::Keystroke::parse(key).unwrap().unparse(),
        view,
    ) {
        Some(BindingResolution::Command(command)) => Some(command.name.to_string()),
        Some(BindingResolution::Unbound) => Some("<unbound>".into()),
        None => None,
    }
}

fn two_dirty_untitled_documents_in_one_window(
    documents: &Entity<DocumentCollection>,
    cx: &mut TestAppContext,
) -> (
    super::DocumentId,
    super::DocumentId,
    Entity<KnotWindow>,
    gpui::AnyWindowHandle,
) {
    let first = cx.update(|cx| create_untitled_document(documents, cx));
    let first_model = cx.read(|cx| documents.read(cx).get(first).unwrap().model().clone());
    first_model.update(cx, |model, _| model.replace(0..0, "first").unwrap());
    let second_model = cx.new(|_| Buffer::new(BufferModel::from_text("second")));
    let second = documents.update(cx, |documents, cx| {
        documents.create_untitled("Second", second_model.clone(), cx)
    });
    second_model.update(cx, |model, _| model.replace(0..0, "changed ").unwrap());
    let (window, native_window) = product_window(first, first_model, cx);
    window.update(cx, |window, cx| {
        let pane = window.workbench.read(cx).focused_pane_id().unwrap();
        window.workbench.update(cx, |workbench, cx| {
            workbench
                .open_tab_for_document(pane, second, second_model, cx)
                .unwrap();
        });
    });
    (first, second, window, native_window)
}

fn memory_filesystems() -> Arc<FileSystemProviderRegistry> {
    memory_filesystems_with_provider().0
}

fn memory_filesystems_with_provider() -> (
    Arc<FileSystemProviderRegistry>,
    Arc<MemoryFileSystemProvider>,
) {
    let root = ResourceUri::parse("mem://product/").unwrap();
    let provider = Arc::new(MemoryFileSystemProvider::new(root).unwrap());
    provider
        .seed_file(
            ResourceUri::parse("mem://product/notes.txt").unwrap(),
            b"loaded text",
        )
        .unwrap();
    provider
        .seed_file(
            ResourceUri::parse("mem://product/invalid.txt").unwrap(),
            [0xff],
        )
        .unwrap();
    provider
        .seed_directory(ResourceUri::parse("mem://product/src").unwrap())
        .unwrap();
    let mut providers = FileSystemProviderRegistry::default();
    providers.register("mem", provider.clone()).unwrap();
    (Arc::new(providers), provider)
}

fn current_open_target(window: &Entity<KnotWindow>, cx: &gpui::App) -> OpenTarget {
    let session = window.downgrade();
    let window = window.read(cx);
    let workbench = window.workbench.read(cx);
    let pane = workbench.focused_pane().unwrap();
    let tab = pane.active_tab();
    OpenTarget {
        window: session,
        workbench: window.workbench.downgrade(),
        tab: Some(crate::app::commands::dispatch::TargetTab {
            pane: pane.id(),
            tab: tab.id(),
            surface: tab.surface_id(),
            presentation: tab.presentation(),
        }),
    }
}

fn place_explorer(
    window: &Entity<KnotWindow>,
    window_handle: impl WindowHandle,
    slot: crate::app::workbench::Slot,
    cx: &mut TestAppContext,
) {
    window_handle.run(cx, |cx| {
        window.update(cx, |window, cx| {
            window.ensure_test_tool(false, cx);
            let id = window.test_tool_frame(cx).unwrap();
            window.move_tool_to_slot(id, slot, cx);
            // The tool takes focus, as when it is used.
            window
                .workbench
                .update(cx, |workbench, _| workbench.show_tool(id));
            window.focus_active_surface(cx);
        })
    });
}

/// Register the Terminal container in `window`, where its stored layout puts
/// it, as the package contributing terminals would.
pub(super) fn register_terminal_container(
    window: &mut KnotWindow,
    cx: &mut gpui::Context<KnotWindow>,
) {
    let stored = KnotWindow::stored_tool_layout(cx);
    window.workbench.update(cx, |workbench, _| {
        if workbench
            .tool_by_stable_id(crate::app::terminal::TERMINAL_TOOL_ID)
            .is_some()
        {
            return;
        }
        let id = workbench.register_container(
            crate::app::terminal::TERMINAL_TOOL_ID,
            "Terminal",
            crate::app::terminal::TERMINAL_SLOT,
        );
        workbench.place_registered_tool(id, stored.as_ref(), false);
    });
    cx.notify();
}

/// Contribute the Terminal container from a package, with a new-tab command
/// that opens a terminal in it. Windows opened afterwards have it.
fn contribute_terminal_container(cx: &mut TestAppContext) {
    use knot_protocol::{ExtensionId, ExtensionKey, ExtensionLifecycleId};
    const SOURCE: &str = r#"
import { commands, terminals, workbench } from "knot";
await commands.register("test.new-terminal", () => terminals.open({ location: "builtin.terminal" }), {
  title: "New Test Terminal",
});
await workbench.registerView({
  id: "builtin.terminal",
  title: "Terminal",
  newTab: "test.new-terminal",
  placement: { location: "bottomLeft", visible: false },
});
"#;
    let host = cx.update(install_host);
    let loaded = host.update(cx, |host, cx| {
        let execution = host
            .load_test_source(
                ExtensionKey::new(ExtensionId::new(802), ExtensionLifecycleId::new(1)),
                SOURCE,
            )
            .unwrap();
        cx.spawn(async move |_, _| execution.await.unwrap())
    });
    crate::test_support::wait_until(cx, |_| loaded.is_ready());
}

/// Open a focused terminal in the Terminal window.
fn open_docked_terminal(
    window: &Entity<KnotWindow>,
    window_handle: impl WindowHandle,
    cx: &mut TestAppContext,
) {
    let location = TerminalLocation::Container(crate::app::terminal::TERMINAL_TOOL_ID.into());
    open_terminal_at(window, window_handle, location, cx);
}

/// Open a focused terminal in the editor.
fn open_center_terminal(
    window: &Entity<KnotWindow>,
    window_handle: impl WindowHandle,
    cx: &mut TestAppContext,
) {
    open_terminal_at(window, window_handle, TerminalLocation::Center, cx);
}

fn open_terminal_at(
    window: &Entity<KnotWindow>,
    window_handle: impl WindowHandle,
    location: TerminalLocation,
    cx: &mut TestAppContext,
) {
    window_handle.run(cx, |cx| {
        window.update(cx, |window, cx| {
            register_terminal_container(window, cx);
            window.focus_active_surface(cx);
            let pane = window.workbench.read(cx).focused_pane_id();
            window
                .new_terminal_running_in_pane(pane, &location, None, None, cx)
                .expect("the terminal opens");
        })
    });
    settle(cx);
}

/// Where a test reaches its window: through a native window's handle, or
/// directly when the window has none.
trait WindowHandle: Copy {
    fn run<R>(self, cx: &mut TestAppContext, f: impl FnOnce(&mut gpui::App) -> R) -> R;
}

impl WindowHandle for gpui::AnyWindowHandle {
    fn run<R>(self, cx: &mut TestAppContext, f: impl FnOnce(&mut gpui::App) -> R) -> R {
        cx.update_window(self, |_, _, cx| f(cx)).unwrap()
    }
}

impl WindowHandle for Option<gpui::AnyWindowHandle> {
    fn run<R>(self, cx: &mut TestAppContext, f: impl FnOnce(&mut gpui::App) -> R) -> R {
        match self {
            Some(handle) => handle.run(cx, f),
            None => cx.update(f),
        }
    }
}

/// The handle of a window with no native window.
#[derive(Clone, Copy)]
struct Headless;

impl WindowHandle for Headless {
    fn run<R>(self, cx: &mut TestAppContext, f: impl FnOnce(&mut gpui::App) -> R) -> R {
        cx.update(f)
    }
}

/// Stop editors saving their documents when focus leaves them, for tests
/// that switch tabs over unsaved text.
fn disable_focus_autosave(cx: &mut TestAppContext) {
    cx.update(|cx| {
        if !cx.has_global::<crate::app::settings::ApplicationSettings>() {
            cx.set_global(crate::app::settings::ApplicationSettings::default());
        }
        cx.global_mut::<crate::app::settings::ApplicationSettings>()
            .0
            .set(
                crate::app::settings::FILES_AUTO_SAVE_ON_FOCUS_CHANGE.key(),
                false.into(),
                crate::app::settings::SettingsScope::default(),
            )
            .unwrap()
    });
}

fn dispatch_product_command(
    window: &Entity<KnotWindow>,
    window_handle: impl WindowHandle,
    name: &'static str,
    cx: &mut TestAppContext,
) -> super::super::CommandExecution {
    dispatch_product_command_with(window, window_handle, name, CommandArgumentValue::Null, cx)
}

fn dispatch_product_command_with(
    window: &Entity<KnotWindow>,
    window_handle: impl WindowHandle,
    name: &'static str,
    arguments: CommandArgumentValue,
    cx: &mut TestAppContext,
) -> super::super::CommandExecution {
    let target = window_handle.run(cx, |cx| {
        window.update(cx, |window, cx| {
            window.focus_active_surface(cx);
            window.capture_command_target(cx)
        })
    });
    cx.update(|cx| {
        let dispatcher = cx.global::<ApplicationProductCommands>().0.clone();
        dispatcher.update(cx, |dispatcher, cx| {
            dispatcher.dispatch(
                Command {
                    name: name.into(),
                    arguments,
                },
                target,
                cx,
            )
        })
    })
}

/// Press each of the space-separated `keys` in a window with no native
/// window.
fn press_keys(window: &Entity<KnotWindow>, keys: &str, cx: &mut TestAppContext) {
    for key in keys.split_whitespace() {
        let keystroke = crate::app::keys::Keystroke::parse(key).unwrap();
        window.update(cx, |window, cx| window.press_key(keystroke, cx));
        settle(cx);
    }
}

fn type_text(window: &Entity<KnotWindow>, text: &str, cx: &mut TestAppContext) {
    window.update(cx, |window, cx| window.type_text(text, cx));
    settle(cx);
}

fn install_extension(root: &Path, name: &str, requires: &[&str], files: &[(&str, &str)]) {
    install_package(root, name, requires, None, files);
}

fn install_declarative_package(root: &Path, manifest: serde_json::Value, files: &[(&str, &str)]) {
    let name = manifest["name"].as_str().expect("package name");
    let directory = root.join(name);
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(directory.join("knot.jsonc"), manifest.to_string()).unwrap();
    for (path, source) in files {
        let destination = directory.join(path);
        std::fs::create_dir_all(destination.parent().unwrap()).unwrap();
        std::fs::write(destination, source).unwrap();
    }
}

/// Installs a package whose main module is the first of `files` and whose
/// contract module, when given, is another of them.
fn install_package(
    root: &Path,
    name: &str,
    requires: &[&str],
    contract: Option<&str>,
    files: &[(&str, &str)],
) {
    let directory = root.join(name);
    std::fs::create_dir_all(&directory).unwrap();
    let main = files[0].0;
    let mut manifest = serde_json::json!({
        "name": name,
        "apiVersion": 1, "version": "1.0.0",
        "main": main,
        "requires": requires,
    });
    if let Some(contract) = contract {
        manifest["contract"] = contract.into();
    }
    std::fs::write(directory.join("knot.jsonc"), manifest.to_string()).unwrap();
    for (path, source) in files {
        let destination = directory.join(path);
        std::fs::create_dir_all(destination.parent().unwrap()).unwrap();
        std::fs::write(destination, source).unwrap();
    }
}

fn wait_for_extension_report(
    _host: &Entity<super::super::extensions::host::ProductExtensionHost>,
    cx: &mut TestAppContext,
) -> super::super::extensions::host::StartupReportSnapshot {
    let mut complete = None;
    crate::test_support::wait_until(cx, |cx| {
        complete = cx
            .read(super::super::extensions::host::startup_report)
            .filter(|report| {
                report.state == super::super::extensions::host::StartupState::Complete
            });
        complete.is_some()
    });
    complete.unwrap()
}

/// The text of the startup report tab `window` shows, as at most one entry,
/// and whether it is the focused pane's active tab.
fn startup_reports(window: &Entity<KnotWindow>, cx: &TestAppContext) -> (Vec<String>, bool) {
    report_tab(window, super::reports::Report::Startup, cx)
}

/// The text of `report`'s tab in `window`, as at most one entry, and whether
/// it is the focused pane's active tab.
fn report_tab(
    window: &Entity<KnotWindow>,
    report: super::reports::Report,
    cx: &TestAppContext,
) -> (Vec<String>, bool) {
    cx.read(|cx| {
        let window = window.read(cx);
        let workbench = window.workbench.read(cx);
        let Some(open) = window.reports.get(&report) else {
            return (Vec::new(), false);
        };
        let Some(view) = open.view.upgrade() else {
            return (Vec::new(), false);
        };
        let shown = workbench
            .tabs()
            .any(|tab| workbench.composite_view(tab) == Some(&view));
        if !shown {
            return (Vec::new(), false);
        }
        let focused = workbench
            .focused_pane()
            .is_some_and(|pane| workbench.composite_view(pane.active_tab()) == Some(&view));
        (vec![open.buffer.read(cx).text()], focused)
    })
}

struct FixedOpenDialog(OpenDialogOutcome);

impl ProductOpenDialog for FixedOpenDialog {
    fn select(&self) -> OpenDialogFuture {
        let outcome = self.0.clone();
        Box::pin(async move { outcome })
    }
}

struct FixedSaveDialog(SaveDialogOutcome);

impl ProductSaveDialog for FixedSaveDialog {
    fn select(&self, _: String) -> SaveDialogFuture {
        let outcome = self.0.clone();
        Box::pin(async move { outcome })
    }
}

#[track_caller]
fn wait_for_command(
    mut execution: crate::app::CommandExecution,
    cx: &mut TestAppContext,
) -> CommandOutcome {
    let mut outcome = None;
    crate::test_support::wait_until(cx, |_| {
        match execution.completion.try_recv() {
            Ok(done) => outcome = Some(done),
            Err(tokio::sync::oneshot::error::TryRecvError::Empty) => {}
            Err(error) => panic!("command completion closed: {error}"),
        }
        outcome.is_some()
    });
    outcome.unwrap()
}

fn wait_for_contributed_view(
    window: &Entity<KnotWindow>,
    id: &str,
    cx: &mut TestAppContext,
) -> Entity<crate::app::tree_view::TreeView> {
    let mut attached = None;
    crate::test_support::wait_until(cx, |cx| {
        attached = cx.read(|cx| {
            window
                .read(cx)
                .contributed_views
                .get(id)
                .map(|view| view.tree().clone())
        });
        attached.is_some()
    });
    attached.unwrap()
}

fn dispatch_tree_command(
    window: &Entity<KnotWindow>,
    native_window: gpui::AnyWindowHandle,
    name: &'static str,
    cx: &mut TestAppContext,
) -> crate::app::CommandExecution {
    let target = cx
        .update_window(native_window, |_, _, cx| {
            window.update(cx, |window, cx| window.capture_command_target(cx))
        })
        .unwrap();
    let dispatcher = cx.read(|cx| cx.global::<ApplicationProductCommands>().0.clone());
    dispatcher.update(cx, |dispatcher, cx| {
        dispatcher.dispatch(
            Command {
                name: name.into(),
                arguments: CommandArgumentValue::Null,
            },
            target,
            cx,
        )
    })
}

fn dispatch_tree_copy(
    window: &Entity<KnotWindow>,
    native_window: gpui::AnyWindowHandle,
    cx: &mut TestAppContext,
) -> crate::app::CommandExecution {
    dispatch_tree_command(window, native_window, super::COPY_COMMAND, cx)
}

#[track_caller]
fn wait_for_api_condition(cx: &mut TestAppContext, mut ready: impl FnMut(&gpui::App) -> bool) {
    crate::test_support::wait_until(cx, |cx| cx.read(&mut ready));
}

/// Toggle the left test tool as the explorer's toggle command did, registering
/// it first.
fn toggle_test_tool(window: &Entity<KnotWindow>, cx: &mut TestAppContext) {
    window.update(cx, |window, cx| {
        window.ensure_test_tool(false, cx);
        window.toggle_tool(TEST_TOOL_ID, cx);
    });
    settle(cx);
}
