//! Application launch, windows, the launch gate, menus, and default keys.

use super::surface_menu::command_label;
use super::*;
use crate::app::app_directories::ApplicationDirectories;
use crate::app::extensions::storage::ExtensionStorage;
use crate::app::menus::{ApplicationMenus, CommandLabel, MenuEntry, MenuLocation, MenuScope};
use crate::app::terminal::session::ApplicationShell;

pub(super) fn product_filesystems() -> Arc<FileSystemProviderRegistry> {
    static FILESYSTEMS: OnceLock<Arc<FileSystemProviderRegistry>> = OnceLock::new();
    FILESYSTEMS
        .get_or_init(|| {
            let mut providers = FileSystemProviderRegistry::default();
            providers
                .register("file", Arc::new(LocalFileSystemProvider::unrestricted()))
                .expect("the product file provider is unique");
            Arc::new(providers)
        })
        .clone()
}

pub(crate) fn open_product_window(request: Option<OpenRequest>, cx: &mut App) {
    open_product_window_with(request, None, cx);
}

/// Open a window, presenting documents restored at startup in its
/// center, which is otherwise empty.
pub(super) fn open_product_window_with(
    request: Option<OpenRequest>,
    recovery: Option<crate::app::recovery::StartupRecovery>,
    cx: &mut App,
) -> Entity<KnotWindow> {
    let documents = cx.global::<ApplicationDocuments>().0.clone();
    let restored = recovery
        .as_ref()
        .map(|recovery| recovery.restored.clone())
        .unwrap_or_default()
        .into_iter()
        .filter_map(|document| {
            documents
                .read(cx)
                .get(document)
                .map(|entry| (document, entry.model().clone()))
        })
        .collect::<Vec<_>>();
    let notice = recovery.as_ref().and_then(recovery_listing::startup_notice);
    let workbench = cx.new(|_| Workbench::empty());
    let window = cx.new(|cx| KnotWindow::new(workbench, cx));
    window.update(cx, |window, cx| {
        window.workbench.update(cx, |workbench, cx| {
            let first = restored
                .into_iter()
                .map(|(document, model)| workbench.open_document_in_center(document, model, cx))
                .collect::<Vec<_>>()
                .first()
                .copied();
            if let Some((pane, tab)) = first {
                workbench.activate_tab(pane, tab);
            }
        });
        window.focus_active_surface(cx);
        if let Some(request) = request {
            let target = OpenTarget::from_command(&window.capture_command_target(cx));
            drop(window.start_open_operation(request, target, false, cx));
        }
    });
    let bounds = Bounds::centered(None, size(px(1000.), px(720.)), cx);
    show_window(
        window.clone(),
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(480.), px(320.))),
            titlebar: window_titlebar(),
            ..Default::default()
        },
        cx,
    );
    if let Some(notice) = notice {
        window.update(cx, |window, cx| notice.raise(window, cx));
    }
    window
}

/// Show `window`: in a native window, or, under [`HeadlessWindows`], in none,
/// which still reports it to extensions and activates it as a focused native
/// window would be. This is the single place startup and the window commands
/// open a window.
pub(super) fn show_window(window: Entity<KnotWindow>, options: WindowOptions, cx: &mut App) {
    #[cfg(any(test, feature = "test-support"))]
    if let Some(headless) = cx.try_global::<HeadlessWindows>() {
        headless.0.borrow_mut().push(window.clone());
        window.update(cx, |window, cx| {
            window.observe_application(cx);
            if options.focus {
                window.activate(cx);
            }
        });
        return;
    }
    show_native_window(window, options, cx).detach_and_log_err(cx);
}

/// Open a native window that shows `window` on the next foreground turn;
/// closing it ends the window, and one that fails to open ends it.
pub(super) fn show_native_window(
    window: Entity<KnotWindow>,
    options: WindowOptions,
    cx: &mut App,
) -> Task<Result<WindowHandle<KnotWindow>>> {
    window.update(cx, |window, cx| window.observe_application(cx));
    let opening = cx.open_window(options, {
        let window = window.clone();
        move |native_window, cx| {
            window.update(cx, |window, cx| {
                window.observe_extension_host(native_window, cx)
            });
            install_protected_window_close(&window, native_window, cx);
            window
        }
    });
    cx.spawn(async move |cx| {
        let native_window = opening.await;
        if native_window.is_err() {
            cx.update(|cx| window.update(cx, |window, cx| window.end(cx)));
        }
        native_window
    })
}

#[cfg(test)]
pub(super) fn open_tab_transfer_window(cx: &mut App) -> Task<Result<WindowHandle<KnotWindow>>> {
    let bounds = Bounds::centered(None, size(px(1000.), px(720.)), cx);
    open_tab_transfer_window_with_bounds(bounds, cx)
}

pub(super) fn open_tab_tear_out_window(
    pointer: Point<Pixels>,
    cx: &mut App,
) -> Task<Result<WindowHandle<KnotWindow>>> {
    let mut bounds = Bounds::new(
        pointer - point(px(140.), px(40.)),
        size(px(1000.), px(720.)),
    );
    if let Some(display) = cx
        .displays()
        .into_iter()
        .find(|display| display.bounds().contains(&pointer))
    {
        let display = display.bounds();
        bounds.size.width = bounds.size.width.min(display.size.width).max(px(480.));
        bounds.size.height = bounds.size.height.min(display.size.height).max(px(320.));
        bounds.origin.x = bounds
            .origin
            .x
            .max(display.left())
            .min((display.right() - bounds.size.width).max(display.left()));
        bounds.origin.y = bounds
            .origin
            .y
            .max(display.top())
            .min((display.bottom() - bounds.size.height).max(display.top()));
    }
    open_tab_transfer_window_with_bounds(bounds, cx)
}

pub(super) fn open_tab_transfer_window_with_bounds(
    bounds: Bounds<Pixels>,
    cx: &mut App,
) -> Task<Result<WindowHandle<KnotWindow>>> {
    let workbench = cx.new(|_| Workbench::empty());
    let window = cx.new(|cx| KnotWindow::new(workbench, cx));
    show_native_window(
        window,
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(480.), px(320.))),
            titlebar: window_titlebar(),
            focus: !cfg!(target_os = "macos"),
            show: !cfg!(target_os = "macos"),
            ..Default::default()
        },
        cx,
    )
}

/// Open an empty window that inherits the fresh-window tool layout;
/// session replacement presents its documents in the same turn. Saved
/// geometry is fitted to the connected displays.
pub(super) fn open_blank_window(
    geometry: Option<&knot_model::window_layout::WindowGeometry>,
    cx: &mut App,
) -> Entity<KnotWindow> {
    let (window_bounds, display_id) = match geometry {
        Some(geometry) => restored_bounds(geometry, cx),
        None => (
            WindowBounds::Windowed(Bounds::centered(None, size(px(1000.), px(720.)), cx)),
            None,
        ),
    };
    let workbench = cx.new(|_| Workbench::empty());
    let window = cx.new(|cx| KnotWindow::new(workbench, cx));
    show_window(
        window.clone(),
        WindowOptions {
            window_bounds: Some(window_bounds),
            window_min_size: Some(size(px(480.), px(320.))),
            titlebar: window_titlebar(),
            display_id,
            focus: false,
            ..Default::default()
        },
        cx,
    );
    window
}

/// Saved geometry fitted to the connected displays, as window options.
fn restored_bounds(
    geometry: &knot_model::window_layout::WindowGeometry,
    cx: &App,
) -> (WindowBounds, Option<DisplayId>) {
    use knot_model::window_layout::{DisplayArea, WindowState, fit_to_displays};
    use knot_model::workbench::Rect;
    let displays = cx.displays();
    let primary = cx.primary_display().map(|display| display.id());
    let areas = displays
        .iter()
        .map(|display| {
            let bounds = display.bounds();
            DisplayArea {
                uuid: display.uuid().ok().map(|uuid| uuid.to_string()),
                bounds: Rect {
                    x: f32::from(bounds.origin.x),
                    y: f32::from(bounds.origin.y),
                    width: f32::from(bounds.size.width),
                    height: f32::from(bounds.size.height),
                },
            }
        })
        .collect::<Vec<_>>();
    let primary = displays
        .iter()
        .position(|display| Some(display.id()) == primary);
    let (rect, display) = fit_to_displays(geometry, &areas, primary);
    let bounds = Bounds::new(
        point(px(rect.x), px(rect.y)),
        size(px(rect.width), px(rect.height)),
    );
    let bounds = match geometry.state {
        WindowState::Windowed => WindowBounds::Windowed(bounds),
        WindowState::Maximized => WindowBounds::Maximized(bounds),
        WindowState::Fullscreen => WindowBounds::Fullscreen(bounds),
    };
    (bounds, display.map(|index| displays[index].id()))
}

/// Dispatch one launch batch, or a reopen request when `None`.
pub(super) fn dispatch_launch_request(batch: Option<LaunchBatch>, cx: &mut App) {
    let ready = cx
        .global::<ApplicationLaunchGate>()
        .0
        .borrow_mut()
        .request(batch);
    match ready {
        None => {}
        Some(None) => {
            open_product_window(None, cx);
            cx.activate(true);
        }
        Some(Some(batch)) => {
            let providers = KnotWindow::filesystems(cx);
            cx.spawn(async move |cx| {
                let items = resolve_batch(providers, batch).await;
                cx.update(|cx| {
                    place_batch(items, &mut None, cx);
                    cx.activate(true);
                });
            })
            .detach();
        }
    }
}

/// The kind of each resource of `batch`, with its URI normalized the way a
/// window's roots are. A resource that cannot be examined counts as a file,
/// whose open reports the failure.
pub(super) async fn resolve_batch(
    providers: Arc<FileSystemProviderRegistry>,
    batch: LaunchBatch,
) -> Vec<PlacedRequest> {
    let mut items = Vec::new();
    for request in batch.into_requests() {
        let uri = request.uri().clone();
        let item = match examine(&providers, uri).await {
            Some((uri, directory)) => PlacedRequest {
                request: OpenRequest::from_uri_for_product(uri),
                directory,
            },
            None => PlacedRequest {
                request,
                directory: false,
            },
        };
        items.push(item);
    }
    items
}

async fn examine(
    providers: &FileSystemProviderRegistry,
    uri: crate::app::resource::ResourceUri,
) -> Option<(crate::app::resource::ResourceUri, bool)> {
    let uri = providers.normalize(uri).await.ok()?;
    let stat = providers
        .provider(&uri)
        .ok()?
        .stat(uri.clone())
        .await
        .ok()?;
    Some((uri, matches!(stat, ResourceStat::Directory)))
}

/// Open the resources of one batch where [`knot_model::launch::place`] puts
/// them and focus the window it names, which it returns. A window the batch
/// creates presents the startup `recovery`, which the first one takes.
pub(super) fn place_batch(
    items: Vec<PlacedRequest>,
    recovery: &mut Option<crate::app::recovery::StartupRecovery>,
    cx: &mut App,
) -> Option<Entity<KnotWindow>> {
    let open = windows_by_activation(cx)
        .into_iter()
        .map(|window| PlacementWindow {
            roots: window
                .read(cx)
                .workspace
                .snapshot()
                .roots()
                .iter()
                .map(|root| root.uri.clone())
                .collect(),
            window,
        })
        .collect::<Vec<_>>();
    let placement = place(&open, &items);
    let created = placement
        .new_windows
        .iter()
        .map(|_| open_product_window_with(None, recovery.take(), cx))
        .collect::<Vec<_>>();
    let window_of = |destination: Destination<Entity<KnotWindow>>| match destination {
        Destination::Existing(window) => window,
        Destination::New(index) => created[index].clone(),
    };
    // A window opens its resources one after another, since a later open
    // supersedes an earlier one that is still loading. A folder comes first.
    let mut queues: Vec<(Entity<KnotWindow>, Vec<OpenRequest>)> = Vec::new();
    let opens = placement
        .new_windows
        .into_iter()
        .enumerate()
        .filter_map(|(index, folder)| Some((Destination::New(index), folder?)))
        .chain(placement.files);
    for (destination, request) in opens {
        let window = window_of(destination);
        match queues.iter_mut().find(|(queued, _)| *queued == window) {
            Some((_, requests)) => requests.push(request),
            None => queues.push((window, vec![request])),
        }
    }
    for (window, requests) in queues {
        cx.spawn(async move |cx| {
            let mut requests = requests.into_iter().peekable();
            while let Some(request) = requests.next() {
                let document = request.uri().as_url().to_string();
                let finished = window.update(cx, |window, cx| {
                    let target = OpenTarget::from_command(&window.capture_command_target(cx));
                    window.start_open_operation(request, target, false, cx)
                });
                let opened = matches!(finished.await, Ok(Ok(_)));
                if !opened || requests.peek().is_some() {
                    cx.update(|cx| crate::app::perf::document_skipped(&document, cx));
                }
            }
        })
        .detach();
    }
    let focus = placement.focus.map(window_of)?;
    activate_shown_window(&focus, cx);
    Some(focus)
}

pub(in crate::app) fn finish_product_startup(
    result: Result<(), crate::app::personal_config::ConfigDiagnostic>,
    cx: &mut App,
) {
    knot_model::perf::milestone("config and extensions admitted");
    match result {
        Ok(()) => {
            // Every package and both config phases have registered their
            // themes and keymap presets, so the selected ones can resolve
            // before windows open.
            crate::app::themes::apply_at_startup(cx);
            crate::app::icons::apply_at_startup(cx);
            crate::app::commands::keymaps::apply_at_startup(cx);
            // Restore unsaved work, then the recorded windows, before the
            // launch gate opens, so restored windows present recovered
            // documents and queued requests deduplicate against both.
            let recovery =
                crate::app::recovery::restore_at_startup(KnotWindow::filesystems(cx), cx);
            cx.spawn(async move |cx| {
                let recovery = recovery.await;
                let record = cx
                    .update(|cx| crate::app::window_record::take_for_restore(cx))
                    .await;
                let active = record.as_ref().and_then(|record| record.active);
                let restored = match record {
                    Some(record) => {
                        let (sender, receiver) = tokio::sync::oneshot::channel();
                        let started = cx.update(|cx| {
                            sessions::restore_windows(
                                record,
                                move |result| {
                                    let _ = sender.send(result);
                                },
                                cx,
                            )
                        });
                        match started {
                            Ok(()) => receiver.await.ok().and_then(Result::ok),
                            Err(_) => None,
                        }
                    }
                    None => None,
                };
                // Resolve every batch queued during startup, and those that
                // arrive meanwhile, before the gate opens.
                let providers = cx.update(|cx| KnotWindow::filesystems(cx));
                let mut batches = Vec::new();
                loop {
                    let queued = cx.update(|cx| {
                        cx.global::<ApplicationLaunchGate>()
                            .0
                            .borrow_mut()
                            .take_queued()
                    });
                    if queued.is_empty() {
                        break;
                    }
                    for batch in queued {
                        batches.push(resolve_batch(providers.clone(), batch).await);
                    }
                }
                cx.update(|cx| {
                    open_launch_windows(restored, active, recovery, batches, cx);
                    crate::app::extensions::consent::close(cx);
                });
            })
            .detach();
        }
        Err(diagnostic) => {
            cx.global::<ApplicationLaunchGate>().0.borrow_mut().fail();
            tracing::error!(
                target: "knot::config",
                "{}",
                diagnostic.clipboard_text().replace('\n', ": ")
            );
            config_error::open(diagnostic, cx);
            crate::app::extensions::consent::close(cx);
        }
    }
}

/// Place each queued batch after restoration, so a restored window can take
/// its files. Recovered documents no window presents go to the first restored
/// window, else to the first opened one; with nothing restored or requested
/// one window opens. A batch focuses the window it names, else the previously
/// active restored window, at index `active`, stays. Then window recording
/// starts and extensions learn that launch finished.
fn open_launch_windows(
    restored: Option<sessions::ReplaceWindowsResult>,
    active: Option<usize>,
    recovery: crate::app::recovery::StartupRecovery,
    batches: Vec<Vec<PlacedRequest>>,
    cx: &mut App,
) {
    cx.global::<ApplicationLaunchGate>()
        .0
        .borrow_mut()
        .complete();
    let restored = restored
        .map(|result| result.windows)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|window| operations::capture_window(&window.window, cx).ok())
        .collect::<Vec<_>>();
    let mut recovery = Some(recovery);
    if let Some(window) = restored.first() {
        let recovery = recovery.take().expect("recovery is unclaimed");
        let workbenches = cx.global::<ApplicationWindows>();
        let unpresented = recovery
            .restored
            .iter()
            .copied()
            .filter(|document| workbenches.view_count(*document, cx) == 0)
            .collect::<Vec<_>>();
        let notice = recovery_listing::startup_notice(&recovery);
        window.update(cx, |window, cx| {
            for document in unpresented {
                if KnotWindow::documents(cx).read(cx).get(document).is_some() {
                    window.present_document(document, cx);
                }
            }
            if let Some(notice) = notice {
                notice.raise(window, cx);
            }
            cx.notify();
        });
    }
    let launch_documents = batches
        .iter()
        .flatten()
        .filter(|item| !item.directory)
        .map(|item| item.request.uri().as_url().to_string())
        .collect::<Vec<_>>();
    let mut focus = active.and_then(|active| restored.get(active).cloned());
    if restored.is_empty() && batches.iter().all(Vec::is_empty) {
        focus = Some(open_product_window_with(None, recovery.take(), cx));
    }
    for items in batches {
        focus = place_batch(items, &mut recovery, cx).or(focus);
    }
    open_report_after_failed_startup(focus.clone(), cx);
    crate::app::window_record::start_recording(cx);
    crate::app::extensions::host::launched(cx);
    cx.activate(true);
    knot_model::perf::milestone("startup windows committed");
    if let Some(focused) = focus.or_else(|| windows_by_activation(cx).into_iter().next()) {
        crate::app::perf::after_first_frame(focused.entity_id(), launch_documents, cx);
    }
}

/// Activate a window the way the platform does one it opens: its native
/// window, or, without one, the window itself.
fn activate_shown_window(window: &Entity<KnotWindow>, cx: &mut App) {
    match native_window(window.entity_id(), cx) {
        Some(native_window) => {
            let _ = cx.update_window(native_window, |_, native_window, _| {
                native_window.activate_window()
            });
        }
        #[cfg(any(test, feature = "test-support"))]
        None => window.update(cx, |window, cx| window.activate(cx)),
        #[cfg(not(any(test, feature = "test-support")))]
        None => {}
    }
}

/// A package that failed at startup has no other passive sign, so launch
/// opens the startup report in the window it focuses, `focus`, else in the
/// most recently activated one.
pub(super) fn open_report_after_failed_startup(focus: Option<Entity<KnotWindow>>, cx: &mut App) {
    let failed = crate::app::extensions::host::startup_report(cx).is_some_and(|report| {
        report.report.entries.iter().any(|entry| {
            matches!(
                entry.result,
                crate::app::extensions::load::LoadResult::Failed(_)
            )
        })
    });
    if !failed {
        return;
    }
    if let Some(window) = focus.or_else(|| windows_by_activation(cx).into_iter().next()) {
        window.update(cx, |window, cx| {
            window.show_report(reports::Report::Startup, cx);
        });
    }
}

pub(crate) fn run(
    application: Application,
    initial_batch: LaunchBatch,
    listener: Option<knot_model::launch_socket::Listener>,
    packages: &'static [knot_bundled::BundledSource],
    directories: ApplicationDirectories,
) {
    let (open_requests, mut incoming_requests) = tokio::sync::mpsc::unbounded_channel();
    if let Some(listener) = listener {
        let open_requests = open_requests.clone();
        knot_model::launch_socket::serve(listener, move |batch| {
            let _ = open_requests.send(batch);
        });
    }
    application.on_open_urls(move |urls| {
        let requests = urls
            .iter()
            .filter_map(|url| match OpenRequest::from_url(url) {
                Ok(request) => Some(request),
                Err(error) => {
                    tracing::warn!(target: "knot::launch", "cannot open {url}: {error}");
                    None
                }
            })
            .collect::<Vec<_>>();
        if !requests.is_empty() {
            let _ = open_requests.send(LaunchBatch::new(requests));
        }
    });
    application.on_reopen(|cx| {
        dispatch_launch_request(None, cx);
    });
    application.run(move |cx| {
        cx.set_global(directories);
        cx.set_global(ApplicationShell::login());
        cx.set_global(crate::app::perf::ApplicationPerf::from_environment());
        notifications::install_system(cx);
        let documents = cx.new(|_| DocumentCollection::new());
        cx.set_global(ApplicationDocuments(documents));
        // Install durable recovery before any document exists so every created
        // document is observed and protected from its first edit.
        let recovery_path = crate::app::recovery::RecoveryStore::user_path()
            .unwrap_or_else(|_| std::env::temp_dir().join("knot-recovery.sqlite3"));
        cx.set_global(crate::app::recovery::ApplicationRecovery(
            crate::app::recovery::RecoveryService::new(crate::app::recovery::RecoveryStore::open(
                recovery_path,
                cx.background_executor().clone(),
            )),
        ));
        cx.set_global(crate::app::settings::ApplicationSettings::default());
        cx.set_global(ApplicationWindows(RefCell::new(Vec::new())));
        cx.set_global(ApplicationProtectedClosure(RefCell::new(false)));
        cx.set_global(ApplicationTerminalSessions(RefCell::new(
            TerminalSessions::default(),
        )));
        // Load the persisted tool arrangement and recorded windows before any
        // window opens so the first window restores them; a missing or
        // unreadable record keeps product defaults without delaying startup.
        // Startup restores the recorded windows once config and extensions
        // have started.
        let state_path = crate::app::record_store::StateDatabase::user_path()
            .unwrap_or_else(|_| std::env::temp_dir().join("knot-state.sqlite3"));
        let state = crate::app::record_store::StateDatabase::open(
            state_path,
            cx.background_executor().clone(),
        );
        cx.set_global(crate::app::tool_layout::ApplicationToolLayout(
            crate::app::tool_layout::ToolLayoutStore::open(&state),
        ));
        crate::app::window_record::install(&state, cx);
        cx.set_global(crate::app::zoom::ApplicationZoom::open(&state));
        cx.set_global(crate::app::layout_sizes::LayoutSizes::open(&state));
        cx.set_global(crate::app::picker_queries::ApplicationPickerQueries::open(
            &state,
        ));
        cx.set_global(crate::app::view_state_memory::ApplicationViewStateMemory::open(&state));
        cx.set_global(crate::app::extensions::entitlements::ApplicationEntitlements::open(&state));
        cx.set_global(crate::app::workspace_trust::ApplicationWorkspaceTrust::open(&state));
        cx.set_global(crate::app::record_store::ApplicationState(state));
        cx.set_global(ApplicationLaunchGate(RefCell::new(LaunchGate::Pending(
            Vec::new(),
        ))));
        crate::app::allow_thread_wakeups(cx);
        cx.set_global(ApplicationFileSystems(product_filesystems()));
        let commands = cx.new(ProductCommandDispatcher::new);
        cx.set_global(ApplicationProductCommands(commands));
        let storage = ExtensionStorage::user_root()
            .map(|root| ExtensionStorage::new(root, cx.background_executor().clone()));
        let extension_host = crate::app::extensions::host::install(storage, cx);
        extension_host.update(cx, |host, _| host.set_bundled_packages(packages));
        bind_product_keys(cx);
        install_menus(cx);
        if cfg!(not(target_os = "macos")) {
            quit_with_last_window(cx);
        }
        let first_batch = Some(initial_batch)
            .filter(|batch| !batch.is_empty())
            .or_else(|| incoming_requests.try_recv().ok());
        if let Some(batch) = first_batch {
            dispatch_launch_request(Some(batch), cx);
        }
        cx.spawn(async move |cx| {
            while let Some(batch) = incoming_requests.recv().await {
                cx.update(|cx| dispatch_launch_request(Some(batch), cx));
            }
        })
        .detach();
        let config_root = cx.global::<ApplicationDirectories>().config.clone();
        let extensions_root = crate::app::extensions::package::user_extensions_root();
        crate::app::extensions::process::start_environment_resolution(cx);
        extension_host.update(cx, |host, cx| {
            host.start_product_startup(config_root, extensions_root, cx)
        });
    });
}

/// Present when closing the last window quits the application.
pub(super) struct ApplicationQuitsWithLastWindow;

impl Global for ApplicationQuitsWithLastWindow {}

/// Quit once the last window closes, as other platforms than macOS expect.
///
/// gpui quits on its own only without flushing Knot's durable state, so it is
/// told to wait for an explicit quit and Knot quits through its storage drain.
pub(super) fn quit_with_last_window(cx: &mut App) {
    cx.set_global(ApplicationQuitsWithLastWindow);
    cx.set_quit_mode(QuitMode::Explicit);
    cx.on_window_closed(|cx, _| {
        // Deferred, so a window that replaces the closed one, such as a torn
        // out tab's, already counts.
        cx.defer(|cx| {
            if cx.windows().is_empty() {
                crate::app::extensions::host::quit_after_storage(cx);
            }
        })
    })
    .detach();
}

pub(super) fn install_menus(cx: &mut App) {
    cx.on_action(run_without_window);
    set_menus(cx);
    // Menu key equivalents are read when the menus are set, so set them
    // again whenever the keymap changes, and when a package adds or removes
    // a menu item.
    cx.observe_global::<ApplicationKeymaps>(set_menus).detach();
    cx.observe_global::<ApplicationMenus>(set_menus).detach();
}

fn set_menus(cx: &mut App) {
    let unavailable = unavailable_menu_commands(cx);
    let menus = product_menus(cx, &unavailable);
    cx.set_menus(menus);
    cx.set_global(MenuAvailability(unavailable));
}

/// The commands the menu bar shows disabled when last set.
struct MenuAvailability(std::collections::BTreeSet<String>);

impl Global for MenuAvailability {}

/// The commands unavailable for the active window's focused view, or, with
/// no window, for the application's keys alone.
pub(super) fn unavailable_menu_commands(cx: &mut App) -> std::collections::BTreeSet<String> {
    if !cx.has_global::<ApplicationProductCommands>() {
        return Default::default();
    }
    let floating = cx
        .active_window()
        .is_some_and(|window| window.downcast::<floating::FloatingWindow>().is_some());
    let (scope, modal) = match active_window(cx) {
        Some(window) => window.update(cx, |window, cx| {
            let target = window.capture_command_target(cx);
            let scope = window.context_scope(&target, cx);
            (scope, window.modal_view().is_some())
        }),
        None => (KnotWindow::application_scope(cx), false),
    };
    let mut unavailable = KnotWindow::unavailable_commands(&scope, cx);
    // A modal or a floating window leaves the menus the application's and the
    // editing commands.
    let runs: Option<fn(&str) -> bool> = if floating {
        Some(floating::runs_in_floating)
    } else if modal {
        Some(key_routing::runs_under_modal)
    } else {
        None
    };
    if let Some(runs) = runs {
        let commands = KnotWindow::command_dispatcher(cx).read(cx).catalog();
        unavailable.extend(
            commands
                .borrow()
                .definitions()
                .map(|definition| definition.name.to_string())
                .filter(|name| !runs(name)),
        );
    }
    unavailable
}

/// Set the menus again when which items are disabled has changed, as after a
/// key context or the focused view changes.
pub(super) fn refresh_menu_availability(cx: &mut App) {
    let unavailable = unavailable_menu_commands(cx);
    let changed = cx
        .try_global::<MenuAvailability>()
        .is_none_or(|last| last.0 != unavailable);
    if changed {
        set_menus(cx);
    }
}

/// The items packages placed at `location`, in menu order with their groups,
/// of the owners that show in the active window.
fn contributions(
    location: MenuLocation,
    labels: &HashMap<String, CommandLabel>,
    cx: &App,
) -> Vec<(Option<String>, MenuEntry)> {
    let owners = knot_model::commands::condition::ContextScope {
        roots: active_window(cx)
            .map(|window| window.read(cx).workspace_roots())
            .unwrap_or_default(),
        ..KnotWindow::application_scope(cx)
    };
    let scope = MenuScope {
        condition: Some(&owners),
        ..MenuScope::default()
    };
    cx.try_global::<ApplicationMenus>()
        .map(|menus| {
            menus
                .0
                .entries(location, scope, |command| command_label(labels, command))
        })
        .unwrap_or_default()
}

/// A menu's native items in named groups, joined by `contributed` items of
/// the same group name or followed by their own groups. Groups sort by name,
/// ungrouped items last, with a separator between groups.
fn merge_groups(
    native: Vec<(&'static str, Vec<MenuItem>)>,
    contributed: Vec<(Option<String>, MenuEntry)>,
    unavailable: &std::collections::BTreeSet<String>,
) -> Vec<MenuItem> {
    let mut groups: Vec<(Option<String>, Vec<MenuItem>)> = native
        .into_iter()
        .map(|(name, items)| (Some(name.to_owned()), items))
        .collect();
    for (group, entry) in contributed {
        let item = MenuItem::Action {
            name: entry.title.into(),
            disabled: unavailable.contains(&entry.command),
            action: if unavailable.contains(&entry.command) {
                Box::new(crate::app::commands::dispatch::UnavailableMenuCommand)
            } else {
                Box::new(ContributedMenuCommand {
                    name: entry.command.into(),
                    arguments: entry.arguments,
                })
            },
            os_action: None,
            checked: false,
        };
        match groups.iter_mut().find(|(name, _)| *name == group) {
            Some((_, items)) => items.push(item),
            None => groups.push((group, vec![item])),
        }
    }
    groups.sort_by_key(|(name, _)| (name.is_none(), name.clone()));
    let mut items = Vec::new();
    for (_, group) in groups {
        if !items.is_empty() {
            items.push(MenuItem::separator());
        }
        items.extend(group);
    }
    items
}

pub(super) fn product_menus(
    cx: &App,
    unavailable: &std::collections::BTreeSet<String>,
) -> Vec<Menu> {
    let item = |title: &'static str, command: &str| MenuItem::Action {
        name: title.into(),
        action: if unavailable.contains(command) {
            Box::new(crate::app::commands::dispatch::UnavailableMenuCommand)
        } else {
            crate::app::commands::dispatch::menu_action(command)
        },
        os_action: None,
        checked: false,
        disabled: unavailable.contains(command),
    };
    let labels = if cx.has_global::<ApplicationProductCommands>() {
        KnotWindow::command_labels(cx)
    } else {
        Default::default()
    };
    let menu = |name: &'static str, native, location| Menu {
        name: name.into(),
        items: merge_groups(native, contributions(location, &labels, cx), unavailable),
        disabled: false,
    };
    let go = menu("Go", Vec::new(), MenuLocation::MenubarGo);
    let mut menus = vec![
        Menu {
            name: "Knot".into(),
            items: vec![
                item("About Knot", commands::ABOUT_COMMAND),
                MenuItem::separator(),
                item("Hide Knot", HIDE_COMMAND),
                item("Hide Others", HIDE_OTHERS_COMMAND),
                item("Show All", SHOW_ALL_COMMAND),
                MenuItem::separator(),
                item("Quit Knot", QUIT_COMMAND),
            ],
            disabled: false,
        },
        menu(
            "File",
            vec![
                (
                    "1_new",
                    vec![
                        item("New", NEW_COMMAND),
                        item("New Terminal", NEW_TERMINAL_COMMAND),
                        item("New Blank Window", NEW_WINDOW_COMMAND),
                    ],
                ),
                (
                    "2_open",
                    vec![
                        item("Open…", OPEN_COMMAND),
                        item("Add Folder to Workspace…", commands::ADD_FOLDER_COMMAND),
                        item(
                            "Remove Folder from Workspace…",
                            commands::REMOVE_FOLDER_COMMAND,
                        ),
                        item(
                            "Make Primary Folder…",
                            commands::MAKE_PRIMARY_FOLDER_COMMAND,
                        ),
                    ],
                ),
                (
                    "3_save",
                    vec![
                        item("Save", SAVE_COMMAND),
                        item("Save As…", SAVE_AS_COMMAND),
                        item("Save All", commands::SAVE_ALL_COMMAND),
                        item("Recover Unsaved Documents…", commands::RECOVER_COMMAND),
                    ],
                ),
                (
                    "4_close",
                    vec![
                        item("Close Tab", CLOSE_TAB_COMMAND),
                        item("Close Window", CLOSE_WINDOW_COMMAND),
                    ],
                ),
            ],
            MenuLocation::MenubarFile,
        ),
        menu(
            "Edit",
            vec![
                (
                    "1_history",
                    vec![item("Undo", UNDO_COMMAND), item("Redo", REDO_COMMAND)],
                ),
                (
                    "2_clipboard",
                    vec![
                        item("Cut", CUT_COMMAND),
                        item("Copy", COPY_COMMAND),
                        item("Paste", PASTE_COMMAND),
                    ],
                ),
                ("3_select", vec![item("Select All", SELECT_ALL_COMMAND)]),
            ],
            MenuLocation::MenubarEdit,
        ),
        menu(
            "View",
            vec![
                (
                    "1_split",
                    vec![
                        item("Split Right", SPLIT_HORIZONTAL_COMMAND),
                        item("Split Down", SPLIT_VERTICAL_COMMAND),
                    ],
                ),
                (
                    "2_zoom",
                    vec![
                        item("Zoom In", ZOOM_IN_COMMAND),
                        item("Zoom Out", ZOOM_OUT_COMMAND),
                        item("Reset Zoom", RESET_ZOOM_COMMAND),
                    ],
                ),
            ],
            MenuLocation::MenubarView,
        ),
    ];
    // Go has no native items, so it shows only once a package fills it.
    if !go.items.is_empty() {
        menus.push(go);
    }
    // AppKit adds the list of open windows to the menu named "Window".
    menus.push(Menu {
        name: "Window".into(),
        items: vec![
            item("Minimize", MINIMIZE_WINDOW_COMMAND),
            item("Zoom", ZOOM_WINDOW_COMMAND),
        ],
        disabled: false,
    });
    menus
}

/// Run a windowless menu command that no window handled: on macOS the
/// application outlives its last window, and its menu stays.
fn run_without_window(source: &ApplicationCommandSource, cx: &mut App) {
    let name = source.name.as_ref();
    if run_windowless(name, cx) {
        return;
    }
    let ready = cx
        .global::<ApplicationLaunchGate>()
        .0
        .borrow_mut()
        .request(None);
    // Before startup finishes the request waits with the others, and the
    // window it opens is enough.
    if ready.is_none() {
        return;
    }
    let window = open_product_window_with(None, None, cx);
    cx.activate(true);
    if name == NEW_WINDOW_COMMAND {
        return;
    }
    let command = source.command();
    window.update(cx, |window, cx| window.dispatch_source(command, cx));
}

/// Run Quit, Hide, Hide Others, or Show All, which need no window; false for
/// any other command.
pub(super) fn run_windowless(name: &str, cx: &mut App) -> bool {
    match name {
        QUIT_COMMAND => crate::app::extensions::host::quit_after_storage(cx),
        HIDE_COMMAND => cx.hide(),
        HIDE_OTHERS_COMMAND => cx.hide_other_apps(),
        SHOW_ALL_COMMAND => cx.unhide_other_apps(),
        _ => return false,
    }
    true
}

pub(in crate::app) fn bind_product_keys(cx: &mut App) {
    crate::app::commands::keymaps::install(cx);
    key_routing::intercept_keys(cx);
}

/// The title bar: transparent where the toolbar row takes its place (beside the
/// window buttons on macOS, with its own on Windows); the platform's own on
/// Linux.
fn window_titlebar() -> Option<TitlebarOptions> {
    let native_row = render::NATIVE_TOOLBAR_ROW;
    Some(TitlebarOptions {
        title: Some("Knot".into()),
        appears_transparent: render::TOOLBAR_ROW_IS_TITLE_BAR,
        traffic_light_position: native_row.then(|| point(px(14.), px(14.))),
    })
}
