//! The application globals and windows tests start from, shared by the
//! driver and the library's own tests.

use super::headless::HeadlessWindows;
use super::settle;
use std::{cell::RefCell, path::Path, rc::Rc, sync::Arc};

use knot_model::filesystem::{FileSystemProviderRegistry, LocalFileSystemProvider};
use knot_terminal::Shell;

use gpui::{App, AppContext, Entity, TestAppContext, WindowOptions};

use crate::app::extensions::{
    host::{ProductExtensionHost, StartupReportSnapshot, StartupState, startup_report},
    storage::ExtensionStorage,
};
use crate::app::terminal::session::ApplicationShell;

use super::super::window_host::{ApplicationWindowHost, NativeWindows, window_host};
use super::super::{
    ApplicationDocuments, ApplicationFileSystems, ApplicationLaunchGate,
    ApplicationProductCommands, ApplicationProtectedClosure, ApplicationTerminalSessions,
    ApplicationWindows, Buffer, DocumentCollection, DocumentId, KnotWindow, LaunchGate,
    ProductCommandDispatcher, TerminalSessions, Workbench, install_protected_window_close,
};

/// Install the globals a window needs, each test with its own
/// in-memory recovery and state databases. The processes extensions start
/// run git isolated from the machine's config.
pub(crate) fn install_globals(cx: &mut TestAppContext) -> Entity<DocumentCollection> {
    let documents = cx.new(|_| DocumentCollection::new());
    cx.set_global(ApplicationDocuments(documents.clone()));
    cx.set_global(crate::app::recovery::ApplicationRecovery(
        crate::app::recovery::RecoveryService::new(crate::app::recovery::RecoveryStore::in_memory(
            cx.background_executor.clone(),
        )),
    ));
    cx.set_global(ApplicationWindows::default());
    cx.set_global(ApplicationWindowHost(Rc::new(NativeWindows)));
    cx.update(super::super::key_routing::intercept_keys);
    cx.set_global(ApplicationProtectedClosure(RefCell::new(false)));
    cx.set_global(ApplicationTerminalSessions(RefCell::new(
        TerminalSessions::default(),
    )));
    cx.update(install_test_shell);
    cx.update(|cx| {
        crate::app::extensions::process::install_test_environment(
            crate::test_support::git::ENVIRONMENT,
            cx,
        )
    });
    let mut filesystems = FileSystemProviderRegistry::default();
    filesystems
        .register(
            "file",
            Arc::new(LocalFileSystemProvider::unrestricted_with_scratch_trash()),
        )
        .expect("the test file provider is unique");
    cx.set_global(ApplicationFileSystems(Arc::new(filesystems)));
    let commands = cx.new(ProductCommandDispatcher::new);
    cx.set_global(ApplicationProductCommands(commands));
    cx.set_global(crate::app::tool_layout::ApplicationToolLayout(
        crate::app::tool_layout::ToolLayoutStore::open(
            &crate::app::record_store::StateDatabase::in_memory(cx.background_executor.clone()),
        ),
    ));
    cx.set_global(crate::app::picker_queries::ApplicationPickerQueries::open(
        &crate::app::record_store::StateDatabase::in_memory(cx.background_executor.clone()),
    ));
    cx.set_global(
        crate::app::view_state_memory::ApplicationViewStateMemory::open(
            &crate::app::record_store::StateDatabase::in_memory(cx.background_executor.clone()),
        ),
    );
    cx.set_global(
        crate::app::workspace_trust::ApplicationWorkspaceTrust::open(
            &crate::app::record_store::StateDatabase::in_memory(cx.background_executor.clone()),
        ),
    );
    trust_test_folders(&["file:///", "mem://product/"], cx);
    documents
}

/// Run a plain shell in new terminal sessions. Tests may exit without dropping
/// a session: a plain shell hangs up with its PTY, whereas the platform login
/// wrapper survives and is orphaned.
///
/// Every test that starts a session calls this, so it also lets the PTY's
/// threads wake foreground tasks.
pub(crate) fn install_test_shell(cx: &mut App) {
    allow_thread_wakeups(cx);
    let (program, name) = if cfg!(windows) {
        ("cmd.exe", "cmd")
    } else {
        ("/bin/sh", "sh")
    };
    cx.set_global(ApplicationShell {
        shell: Some(Shell::new(program, Vec::new())),
        name: name.to_owned(),
    });
}

/// The test user trusts `roots`, unless a test forgets them.
pub(crate) fn trust_test_folders(roots: &[&str], cx: &mut TestAppContext) {
    cx.update(|cx| {
        for root in roots {
            crate::app::workspace_trust::decide(
                &crate::app::resource::ResourceUri::parse(root).unwrap(),
                knot_model::workspace_trust::TrustDecision::Trusted,
                cx,
            );
        }
    });
}

/// Lets real threads wake foreground tasks under gpui's deterministic test
/// scheduler, which otherwise fails the test. Extension workers, PTY readers,
/// and storage threads finish work that foreground tasks await.
pub(crate) fn allow_thread_wakeups(cx: &App) {
    cx.background_executor().allow_parking();
}

/// Install the extension host with its storage in memory, so bundled packages
/// never read the developer's real records and every test starts empty.
pub(crate) fn install_host(cx: &mut App) -> Entity<ProductExtensionHost> {
    allow_thread_wakeups(cx);
    let storage = ExtensionStorage::in_memory(cx.background_executor().clone());
    super::host_events::install(storage, cx)
}

/// Install the extension host with its storage under `root`.
pub(crate) fn install_host_with_storage(root: &Path, cx: &mut App) -> Entity<ProductExtensionHost> {
    allow_thread_wakeups(cx);
    let storage = ExtensionStorage::new(root.to_owned(), cx.background_executor().clone());
    super::host_events::install(storage, cx)
}

/// Hold launch until product startup finishes, as the application does.
pub(crate) fn install_launch_gate(cx: &mut TestAppContext) {
    cx.set_global(ApplicationLaunchGate(RefCell::new(LaunchGate::Pending(
        Vec::new(),
    ))));
}

/// Wait until product startup finishes; whether it succeeded.
pub(crate) fn wait_for_product_startup(cx: &mut TestAppContext) -> bool {
    let mut outcome = None;
    crate::test_support::wait_until(cx, |cx| {
        outcome = cx.read(
            |cx| match &*cx.global::<ApplicationLaunchGate>().0.borrow() {
                LaunchGate::Pending(_) => None,
                LaunchGate::Ready => Some(true),
                LaunchGate::Failed => Some(false),
            },
        );
        outcome.is_some()
    });
    outcome.unwrap()
}

/// Wait until every installed package has started or failed to, and return
/// the startup report.
#[track_caller]
pub(crate) fn wait_for_extension_report(cx: &mut TestAppContext) -> StartupReportSnapshot {
    let mut complete = None;
    crate::test_support::wait_until(cx, |cx| {
        complete = cx
            .read(startup_report)
            .filter(|report| report.state == StartupState::Complete);
        complete.is_some()
    });
    complete.unwrap()
}

/// A window over `document`, whose text `model` holds, and its native window.
pub(crate) fn product_window(
    document: DocumentId,
    model: Entity<Buffer>,
    cx: &mut TestAppContext,
) -> (Entity<KnotWindow>, gpui::AnyWindowHandle) {
    // `add_window_view` would leak the whole application, and the threads and
    // processes it owns, for the rest of the test run.
    let handle = cx.add_window(|_, cx| {
        let workbench = cx.new(|cx| Workbench::new_for_document(document, model, cx));
        KnotWindow::new(workbench, cx)
    });
    let window = handle.root(cx).unwrap();
    let native_window = gpui::AnyWindowHandle::from(handle);
    settle(cx);
    cx.update_window(native_window, |_, native_window, cx| {
        window.update(cx, |window, cx| {
            window.observe_extension_host(native_window, cx);
            window.observe_application(cx);
        });
        install_protected_window_close(&window, native_window, cx);
    })
    .unwrap();
    (window, native_window)
}

/// A window showing the view `build` returns, and the context that drives it.
///
/// It stands in for gpui's `add_window_view`, which leaks its context, and so
/// the whole application with the threads and processes it owns, for the rest
/// of the test run.
#[cfg(test)]
pub(crate) fn window_view<V: gpui::Render + 'static>(
    build: impl FnOnce(&mut gpui::Window, &mut gpui::Context<V>) -> V,
    cx: &mut TestAppContext,
) -> (Entity<V>, gpui::VisualTestContext) {
    let handle = cx.add_window(build);
    let view = handle.root(cx).unwrap();
    let visual = gpui::VisualTestContext::from_window(handle.into(), cx);
    settle(cx);
    (view, visual)
}

/// A window over `document`, whose text `model` holds, without a native
/// window. Windows the application opens afterwards have none either.
pub(crate) fn headless_window(
    document: DocumentId,
    model: Entity<Buffer>,
    cx: &mut TestAppContext,
) -> Entity<KnotWindow> {
    cx.update(|cx| {
        HeadlessWindows::install(cx);
        let workbench = cx.new(|cx| Workbench::new_for_document(document, model, cx));
        let window = cx.new(|cx| KnotWindow::new(workbench, cx));
        window_host(cx).show(window.clone(), WindowOptions::default(), cx);
        window
    })
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use super::*;

    #[gpui::test]
    fn a_window_view_does_not_keep_the_application_alive(cx: &mut TestAppContext) {
        // An application of its own, which the test can drop.
        let mut own = cx.new_app();
        let application = Rc::downgrade(&own.app);
        let window = window_view(|_, _| gpui::Empty, &mut own);
        drop((window, own));
        assert!(application.upgrade().is_none());
    }
}
