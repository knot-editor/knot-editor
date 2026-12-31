//! Product ownership and foreground routing for the pooled extension host.

mod commands;
pub(crate) mod composites;
mod config;
mod contracts;
#[cfg(test)]
mod declaration_tests;
mod documents;
mod editor_handles;
mod entitlement_toggles;
pub(crate) mod extension_buffers;
mod file_watches;
mod folder_configs;
pub(crate) mod handlers;
mod memory_report;
mod modals;
mod observation;
mod startup;
mod storage;
#[cfg(any(test, feature = "test-support"))]
mod testing;
mod transient;
mod views;
pub(crate) use modals::modal_closed;
mod web_views;
use crate::app::documents::DocumentDirty;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use gpui::{App, AppContext, Context, Entity, Global, Subscription, Task};

use knot_host::{
    lifecycle::{Failure, FailureCause},
    module_graph::{ConfigPhase as HostConfigPhase, ModuleGraph},
    pool::{
        ExtensionConfig, ExtensionEvent, ExtensionEventInbox, ExtensionExecution, ExtensionExit,
        ExtensionPool, validate_requested_operations,
    },
    scheduler::PoolConfig,
    timers::{TimerDriver, TimerGuard},
};
use knot_model::extensions::entitlements as entitlement_policy;
use knot_protocol::ExtensionKey;
use knot_protocol::{
    Command, CommandInvocationId, ExtensionId, ExtensionLifecycleId, HostRequest, ViewId,
};

use crate::app::{
    commands::catalog::{CommandTarget, CommandTargetKind},
    commands::dispatch::{
        ApplicationProductCommands, CommandClaim, ProductCommandTarget, dispatch_to_captured_target,
    },
    commands::extension::{ExtensionCommandBridge, ExtensionCommandEvent, RoutedCommandTarget},
    extensions::buffers::ExtensionBufferBridge,
    extensions::consent,
    extensions::entitlements,
    extensions::load::{DependencyPlan, LoadEntry, LoadReport, LoadResult, StartupAttempt},
    extensions::package::InstalledPackage,
    extensions::semantics::ExtensionSemanticBridge,
    notifications,
    personal_config::{self, ConfigDiagnostic, ConfigPhase},
    product::{self, KnotWindow},
    transient::TransientOwner,
    tree_view::TreeViewEvent,
    workbench::ExtensionView,
};

use commands::route_nested_command;
pub(crate) use commands::{start_global_command, start_view_command};
#[cfg(test)]
pub(crate) use contracts::completion_provider_count;
pub(crate) use contracts::{
    call_paste_provider, completion_providers, send_completion_requests, start_completion,
};
use editor_handles::{EditorHandle, InputRecording, UndoGroup};
#[cfg(test)]
pub(crate) use entitlement_toggles::{EntitlementCandidate, EntitlementCandidateState};
use file_watches::FileWatch;
#[cfg(test)]
pub(crate) use file_watches::file_watch_count;
pub(crate) use memory_report::memory_report;
#[cfg(any(test, feature = "test-support"))]
pub(crate) use observation::reset_launched_for_test;
use observation::{SymbolsWatch, application_document_info};
pub(crate) use observation::{application_changed, launched, trust_changed, view_state_changed};
#[cfg(test)]
pub(crate) use observation::{setting_observer_count, symbol_watch_count};
#[cfg(test)]
pub(crate) use startup::setting_warnings;
pub(crate) use startup::{
    StartupReportSnapshot, StartupState, startup_report, startup_report_text,
};
#[cfg(test)]
use startup::{graph_for_package, render_startup_report};
pub(crate) use storage::quit_after_storage;
use storage::test_storage;
#[cfg(test)]
pub(crate) use testing::QUITS;
#[cfg(any(test, feature = "test-support"))]
pub(crate) use testing::pool;
pub(crate) use views::{
    apply_retained_layout, attach_view_instance, close_hidden_composites, detach_view_instance,
    empty_center_view, route_tree_event, view_definitions, view_definitions_in,
};

pub(crate) struct ApplicationExtensionHost {
    _host: Entity<ProductExtensionHost>,
}

impl Global for ApplicationExtensionHost {}

impl ApplicationExtensionHost {
    /// The `Display (id)` label of the package that owns `handler`, if the
    /// application has an extension host.
    pub(crate) fn package_label(handler: CommandTarget, cx: &App) -> Option<String> {
        let host = cx.try_global::<Self>()?._host.read(cx);
        let key = ExtensionKey::new(handler.extension, handler.lifecycle);
        if host.personal_config_key == Some(key) {
            return Some("Personal configuration".to_owned());
        }
        if let Some(root) = host.folder_config_root(key) {
            return Some(folder_configs::folder_label(root));
        }
        let name = host
            .package_keys
            .iter()
            .find_map(|(name, live)| (*live == key).then_some(name.as_str()))?;
        Some(match host.package_display_names.get(&key) {
            Some(display) if display != name => format!("{display} ({name})"),
            _ => name.to_owned(),
        })
    }
}

pub(crate) fn entity(cx: &App) -> Option<Entity<ProductExtensionHost>> {
    cx.try_global::<ApplicationExtensionHost>()
        .map(|global| global._host.clone())
}

/// The package name of a live lifecycle, or "personal config".
pub(crate) fn lifecycle_label(
    extension: ExtensionId,
    lifecycle: ExtensionLifecycleId,
    cx: &App,
) -> Option<String> {
    entity(cx)?
        .read(cx)
        .lifecycle_label(ExtensionKey::new(extension, lifecycle))
}

/// Extension timers wait on gpui's background executor, whose clock
/// `test_support::advance` moves in tests.
struct ExecutorTimers(gpui::BackgroundExecutor);

impl TimerDriver for ExecutorTimers {
    fn start(&self, delay: std::time::Duration, expire: Box<dyn FnOnce() + Send>) -> TimerGuard {
        let timer = self.0.timer(delay);
        TimerGuard::new(self.0.spawn(async move {
            timer.await;
            expire();
        }))
    }
}

pub(crate) fn install(cx: &mut App) -> Entity<ProductExtensionHost> {
    knot_protocol::declarations::registry()
        .validate_context::<handlers::HostContext>()
        .expect("valid application handler contexts");
    validate_requested_operations().expect("operations requested by the extension host");
    crate::app::allow_thread_wakeups(cx);
    let timers = Arc::new(ExecutorTimers(cx.background_executor().clone()));
    let (pool, inbox) = ExtensionPool::new(PoolConfig::new(PoolConfig::default_workers(), timers));
    let host = cx.new(|cx| ProductExtensionHost::new(pool, inbox, cx));
    cx.set_global(ApplicationExtensionHost {
        _host: host.clone(),
    });
    application_changed(cx);
    host
}

/// Owns the one process-wide extension pool and all foreground protocol state.
pub(crate) struct ProductExtensionHost {
    pool: Arc<ExtensionPool>,
    /// The compiled-in packages product discovery admits beside installed ones.
    bundled: &'static [knot_bundled::BundledSource],
    lifecycles: HashSet<ExtensionKey>,
    /// The text searches extensions read, stopped with their lifecycle.
    text_searches: handlers::text_search::TextSearches,
    storage: Result<crate::app::extensions::storage::ExtensionStorage, String>,
    storage_owners: HashMap<ExtensionKey, crate::app::extensions::storage::StorageOwner>,
    storage_stopping: bool,
    storage_callers: Vec<(
        knot_protocol::RequestContext,
        std::sync::Weak<std::sync::atomic::AtomicBool>,
    )>,
    buffers: ExtensionBufferBridge,
    application_observation: crate::app::application_observation::ApplicationObservation,
    /// Lifecycle-owned observers of one setting key each.
    setting_observers: HashMap<knot_protocol::SettingsSubscriptionId, (String, ExtensionKey)>,
    next_setting_observer: u64,
    /// Lifecycle-owned file watches.
    file_watches: HashMap<knot_protocol::WatchSubscriptionId, FileWatch>,
    next_file_watch: u64,
    /// Lifecycle-owned watches of document symbols.
    symbol_watches: HashMap<knot_protocol::SymbolsSubscriptionId, SymbolsWatch>,
    next_symbols_watch: u64,
    /// Values dropped because a later definition gave their key another type.
    setting_warnings: Vec<String>,
    /// Editors each lifecycle set a key context or caret shape on or opened a
    /// bar on, cleared at teardown.
    owned_editors: HashMap<ExtensionKey, Vec<gpui::WeakEntity<crate::app::editor::Editor>>>,
    /// Long-lived editor handles, each bound to one exact tab presentation.
    editor_handles: HashMap<u64, EditorHandle>,
    next_editor_handle: u64,
    /// Open undo groups, ended by disposal, teardown, or their handle's tab.
    undo_groups: HashMap<u64, UndoGroup>,
    next_undo_group: u64,
    recordings: HashMap<u64, InputRecording>,
    next_recording: u64,
    /// The web views packages created, by identity.
    web_views: HashMap<u64, web_views::WebViewState>,
    next_web_view: u64,
    #[cfg(any(test, feature = "test-support"))]
    application_events: Vec<knot_protocol::ApplicationEvent>,
    _application_window_closed: Subscription,
    _application_signal: Subscription,
    buffer_observers: HashMap<knot_protocol::BufferHandle, Subscription>,
    /// The buffers packages created, by handle.
    extension_buffers:
        HashMap<knot_protocol::BufferHandle, extension_buffers::ExtensionBufferState>,
    /// The composite view kinds in use, with the lifecycle that registered each.
    composite_kinds: HashMap<String, ExtensionKey>,
    owned_composites: HashMap<ExtensionKey, Vec<composites::OwnedComposite>>,
    owned_modals: HashMap<u64, modals::OwnedModal>,
    next_modal: u64,
    commands: ExtensionCommandBridge,
    completion_editors: Vec<gpui::WeakEntity<crate::app::editor::Editor>>,
    command_targets: HashMap<CommandInvocationId, ProductCommandTarget>,
    view_command_handlers:
        HashMap<CommandInvocationId, (CommandTarget, knot_protocol::CommandName)>,
    /// The operation whose requests a test holds until it releases them.
    #[cfg(any(test, feature = "test-support"))]
    held_operation: Option<&'static str>,
    #[cfg(any(test, feature = "test-support"))]
    deferred_view_requests: Vec<HostRequest>,
    semantics: ExtensionSemanticBridge,
    _event_task: Task<()>,
    _release_subscription: Subscription,
    startup_report: Option<StartupReportSnapshot>,
    _startup_task: Option<Task<()>>,
    _personal_startup_task: Option<Task<()>>,
    personal_config_key: Option<ExtensionKey>,
    /// The discovered packages that publish a contract module, which personal
    /// config may import.
    contract_packages: BTreeMap<String, InstalledPackage>,
    /// The directory URL of the loaded personal config.
    personal_config_root: String,
    /// The configuration lifecycle of each configured root, by folder identity.
    folder_configs: HashMap<String, folder_configs::FolderConfig>,
    /// Whether product startup has admitted every package, so folder
    /// configurations may load.
    folder_configs_started: bool,
    /// The live lifecycle of each admitted package, by canonical name.
    package_keys: HashMap<String, ExtensionKey>,
    /// The display name of each live package.
    package_display_names: HashMap<ExtensionKey, String>,
    /// The entitlements each live package declared. Every loaded package
    /// holds them all: one the user denied or has not decided on never loads.
    declared_entitlements: HashMap<ExtensionKey, Vec<knot_model::extensions::package::Entitlement>>,
    /// The assets folder of each live package and of the personal configuration.
    package_assets: HashMap<ExtensionKey, knot_model::extensions::package::PackageAssets>,
    /// The processes extensions spawned, killed with their lifecycle.
    processes: crate::app::extensions::process::Processes,
    next_extension_id: Arc<AtomicU64>,
}

impl ProductExtensionHost {
    fn new(
        pool: Arc<ExtensionPool>,
        mut inbox: ExtensionEventInbox,
        cx: &mut Context<Self>,
    ) -> Self {
        let application_signal = crate::app::application_observation::signal(cx);
        let product_commands = cx.global::<ApplicationProductCommands>().0.clone();
        let catalog = product_commands.read(cx).catalog();
        let commands = ExtensionCommandBridge::with_catalog(catalog);
        let semantics = ExtensionSemanticBridge::new();
        let release_subscription = cx.on_release(|host, cx| {
            if let Some(drain) = host.shutdown_storage() {
                drain.detach();
            }
            let keys = host
                .lifecycles
                .iter()
                .copied()
                .chain(host.package_keys.values().copied())
                .collect::<HashSet<_>>();
            for key in keys {
                if host.lifecycles.contains(&key) {
                    let _ = host.pool.unload(key);
                }
                host.remove_foreground_lifecycle(key, cx);
            }
        });
        let event_task = cx.spawn(async move |this, cx| {
            while let Some(event) = inbox.receive().await {
                if this
                    .update(cx, |this, cx| this.handle_event(event, cx))
                    .is_err()
                {
                    break;
                }
            }
        });
        Self {
            pool,
            bundled: &[],
            lifecycles: HashSet::new(),
            text_searches: Default::default(),
            owned_editors: HashMap::new(),
            editor_handles: HashMap::new(),
            undo_groups: HashMap::new(),
            next_undo_group: 0,
            recordings: HashMap::new(),
            next_recording: 0,
            next_editor_handle: 0,
            storage: test_storage(cx),
            storage_owners: HashMap::new(),
            storage_stopping: false,
            storage_callers: Vec::new(),
            buffers: ExtensionBufferBridge::new(),
            application_observation: Default::default(),
            setting_observers: HashMap::new(),
            file_watches: HashMap::new(),
            next_file_watch: 0,
            symbol_watches: HashMap::new(),
            next_symbols_watch: 0,
            next_setting_observer: 0,
            setting_warnings: Vec::new(),
            web_views: HashMap::new(),
            next_web_view: 0,
            #[cfg(any(test, feature = "test-support"))]
            application_events: Vec::new(),
            _application_window_closed: cx.on_window_closed(|cx, _| application_changed(cx)),
            _application_signal: cx.observe(&application_signal, |host, _, cx| {
                host.refresh_application_observation(cx)
            }),
            buffer_observers: HashMap::new(),
            extension_buffers: HashMap::new(),
            composite_kinds: HashMap::new(),
            owned_composites: HashMap::new(),
            owned_modals: HashMap::new(),
            next_modal: 0,
            commands,
            completion_editors: Vec::new(),
            command_targets: HashMap::new(),
            view_command_handlers: HashMap::new(),
            #[cfg(any(test, feature = "test-support"))]
            held_operation: None,
            #[cfg(any(test, feature = "test-support"))]
            deferred_view_requests: Vec::new(),
            semantics,
            _event_task: event_task,
            _release_subscription: release_subscription,
            startup_report: None,
            _startup_task: None,
            _personal_startup_task: None,
            personal_config_key: None,
            contract_packages: Default::default(),
            personal_config_root: String::new(),
            folder_configs: HashMap::new(),
            folder_configs_started: false,
            package_keys: HashMap::new(),
            package_display_names: HashMap::new(),
            declared_entitlements: HashMap::new(),
            package_assets: HashMap::new(),
            processes: Default::default(),
            next_extension_id: Arc::new(AtomicU64::new(1)),
        }
    }
}

impl ProductExtensionHost {
    fn unload_lifecycle(&mut self, key: ExtensionKey, cx: &mut Context<Self>) {
        if self.lifecycles.contains(&key) {
            let _ = self.pool.unload(key);
        }
        self.remove_lifecycle(key, cx);
    }

    /// Kills every process an extension started: each runs in its own group,
    /// which Knot's exit does not end.
    pub(crate) fn kill_processes_for_quit(&mut self) {
        self.processes.kill_all();
    }

    /// Whether the lifecycle may use `entitlement`: the personal config and
    /// folder configurations hold every one, and a package holds what it
    /// declared.
    pub(crate) fn holds_entitlement(
        &self,
        key: ExtensionKey,
        entitlement: knot_model::extensions::package::Entitlement,
    ) -> bool {
        self.personal_config_key == Some(key)
            || self.folder_config_root(key).is_some()
            || self
                .declared_entitlements
                .get(&key)
                .is_some_and(|declared| declared.contains(&entitlement))
    }

    fn load_package(
        &mut self,
        key: ExtensionKey,
        graph: ModuleGraph,
        owner: Option<crate::app::extensions::storage::StorageOwner>,
    ) -> Result<ExtensionExecution, String> {
        let config = owner
            .as_ref()
            .map_or_else(ExtensionConfig::default, |owner| {
                let name = owner.identity();
                let display_name = self.package_display_names.get(&key).unwrap_or(&name);
                ExtensionConfig::named(&name, display_name)
            });
        let execution = self
            .pool
            .load_package(key, config, graph)
            .map_err(|error| error.to_string())?;
        self.admit_lifecycle(key);
        if let Some(owner) = owner {
            self.storage_owners.insert(key, owner);
        }
        Ok(execution)
    }

    fn admit_lifecycle(&mut self, key: ExtensionKey) {
        if self.lifecycles.insert(key) {
            self.buffers.admit_lifecycle(key.extension, key.lifecycle);
            self.commands.admit_lifecycle(key.extension, key.lifecycle);
            self.semantics.admit_lifecycle(key.extension, key.lifecycle);
        }
    }

    fn handle_event(&mut self, event: ExtensionEvent, cx: &mut Context<Self>) {
        match event {
            ExtensionEvent::Request(request) => self.handle_request(request, cx),
            ExtensionEvent::LifecycleEnded { key, reason } => {
                if let ExtensionExit::Failed(failure) = &reason {
                    self.report_failure(key, failure, cx);
                }
                self.remove_lifecycle(key, cx);
            }
        }
    }

    /// Log that the live lifecycle `key` failed and tell the user what
    /// stopped. Startup failures are reported by the startup report instead.
    fn report_failure(&self, key: ExtensionKey, failure: &Failure, cx: &mut App) {
        if !self.lifecycles.contains(&key) {
            return;
        }
        let folder_label = self
            .folder_config_root(key)
            .map(folder_configs::folder_label);
        let (display_name, name) = if self.personal_config_key == Some(key) {
            ("Personal configuration", "personal configuration")
        } else if let Some(label) = &folder_label {
            (label.as_str(), "folder configuration")
        } else {
            let name = self
                .package_keys
                .iter()
                .find_map(|(name, live)| (*live == key).then_some(name.as_str()))
                .unwrap_or("<unknown package>");
            let display_name = self
                .package_display_names
                .get(&key)
                .map_or(name, String::as_str);
            (display_name, name)
        };
        let task = failure
            .task()
            .map(|task| format!(" while running {task}"))
            .unwrap_or_default();
        tracing::error!(
            target: "knot::extensions",
            "extension stopped: {display_name} ({name}){task}: {failure}"
        );
        let message = match failure.cause() {
            FailureCause::OutOfMemory => format!("{display_name} stopped: it ran out of memory"),
            FailureCause::Other => format!("{display_name} stopped unexpectedly"),
        };
        notifications::raise(
            notifications::NoticeSpec {
                message,
                title: None,
                severity: notifications::Severity::Error,
                auto_dismiss: Some(false),
                actions: vec![notifications::action("Open Log", "app.open-log")],
                target: None,
                source: "Knot".into(),
                system: None,
            },
            cx,
        );
    }

    fn handle_request(&mut self, request: HostRequest, cx: &mut Context<Self>) {
        #[cfg(any(test, feature = "test-support"))]
        if self.held_operation == Some(request.operation.descriptor.name) {
            self.deferred_view_requests.push(request);
            return;
        }
        #[cfg(any(test, feature = "test-support"))]
        crate::app::work_counts::request(request.operation.descriptor.name);
        let operation = request.operation.clone();
        let context = handlers::HostContext::new(request.context(), cx);
        let pool = self.pool.clone();
        cx.spawn(async move |_, _| {
            let result = operation.run(context).await;
            let _ = pool.respond(knot_protocol::HostResponse {
                extension: request.extension,
                lifecycle: request.lifecycle,
                id: request.id,
                result: Ok(result),
            });
        })
        .detach();
    }

    /// The package name of a live lifecycle, or "personal config".
    fn lifecycle_label(&self, key: ExtensionKey) -> Option<String> {
        if self.personal_config_key == Some(key) {
            return Some("personal config".into());
        }
        if let Some(root) = self.folder_config_root(key) {
            return Some(folder_configs::folder_label(root));
        }
        self.package_keys
            .iter()
            .find(|(_, package)| **package == key)
            .map(|(name, _)| name.clone())
    }

    pub(crate) fn operation_is_live(
        &self,
        key: ExtensionKey,
        invocation: Option<CommandInvocationId>,
    ) -> bool {
        self.lifecycles.contains(&key) && !self.commands.is_cancelled(invocation)
    }

    fn remove_lifecycle(&mut self, key: ExtensionKey, cx: &mut Context<Self>) {
        let unheld = self.remove_foreground_lifecycle(key, cx);
        self.dispose_unheld(unheld, cx);
        self.drain_command_events(cx);
        cx.notify();
    }

    /// Dispose, in the packages that sent them, disposables that no live
    /// lifecycle holds any more.
    fn dispose_unheld(
        &self,
        disposables: Vec<knot_model::providers::ProviderRegistration>,
        cx: &mut Context<Self>,
    ) {
        for disposable in disposables {
            let sender = ExtensionKey::new(disposable.extension, disposable.lifecycle);
            // A sender that stopped took what it would dispose with it.
            let Ok(execution) = self.pool.call_provider(
                sender,
                knot_protocol::ProviderCallRequest {
                    registration: disposable.id,
                    method: handlers::CALLBACK_METHOD.into(),
                    argument: "null".into(),
                    window: None,
                },
            ) else {
                continue;
            };
            let label = self.lifecycle_label(sender).unwrap_or_default();
            cx.spawn(async move |_, _| {
                if let Ok(Err(message)) = execution.await {
                    tracing::warn!(
                        target: "knot::extensions",
                        "{label} failed to dispose what a stopped package held: {message}"
                    );
                }
            })
            .detach();
        }
    }

    /// Remove what `key` owns in the foreground, and return the disposables
    /// it was the last to hold.
    fn remove_foreground_lifecycle(
        &mut self,
        key: ExtensionKey,
        cx: &mut App,
    ) -> Vec<knot_model::providers::ProviderRegistration> {
        let had_runtime = self.lifecycles.remove(&key);
        let had_package = self.package_display_names.remove(&key).is_some();
        if !had_runtime && !had_package {
            return Vec::new();
        }
        self.release_extension_buffers_of(key, cx);
        self.release_web_views_of(key, cx);
        self.package_keys.retain(|_, live| *live != key);
        self.declared_entitlements.remove(&key);
        self.package_assets.remove(&key);
        self.processes.kill_owned_by(key);
        self.text_searches.remove_owned_by(key);
        self.cancel_transients(key.extension, key.lifecycle, None, cx);
        self.refresh_storage_callers();
        self.storage_owners.remove(&key);
        self.application_observation.remove_lifecycle(key);
        self.setting_observers.retain(|_, (_, owner)| *owner != key);
        self.file_watches.retain(|_, watch| watch.owner != key);
        self.symbol_watches.retain(|_, watch| watch.owner != key);
        if cx.has_global::<crate::app::commands::keymaps::ApplicationKeymaps>() {
            let owner = crate::app::commands::keymaps::BindingOwner::Extension(
                key.extension,
                key.lifecycle,
            );
            if cx
                .global_mut::<crate::app::commands::keymaps::ApplicationKeymaps>()
                .0
                .remove_owner(owner)
            {
                crate::app::commands::keymaps::rebuild(cx);
            }
        }
        product::operations::remove_key_contexts_of(key, cx);
        self.editor_handles.retain(|_, handle| handle.owner != key);
        self.release_composites_of(key, cx);
        self.release_modals_of(key, cx);
        self.end_undo_groups_where(cx, |group| group.owner == key);
        self.end_recordings_where(cx, |recording| recording.owner == key);
        for editor in self.owned_editors.remove(&key).unwrap_or_default() {
            if let Some(editor) = editor.upgrade() {
                editor.update(cx, |editor, cx| editor.remove_owner_state(key, cx));
            }
        }
        if self.personal_config_key == Some(key) {
            self.personal_config_key = None;
        }
        self.remove_folder_config_lifecycle(key, cx);
        self.commands.remove_lifecycle(key.extension, key.lifecycle);
        crate::app::languages::remove_lifecycle(key.extension, key.lifecycle, cx);
        crate::app::settings::remove_lifecycle(key.extension, key.lifecycle, cx);
        crate::app::themes::remove_lifecycle(key.extension, key.lifecycle, cx);
        crate::app::icons::remove_lifecycle(key.extension, key.lifecycle, cx);
        crate::app::status_bar::remove_lifecycle(key.extension, key.lifecycle, cx);
        crate::app::window_titles::remove_lifecycle(key.extension, key.lifecycle, cx);
        crate::app::resource_decorations::remove_lifecycle(key.extension, key.lifecycle, cx);
        crate::app::menus::remove_lifecycle(key.extension, key.lifecycle, cx);
        crate::app::commands::keymaps::remove_lifecycle(key.extension, key.lifecycle, cx);
        self.command_targets
            .retain(|root, _| self.commands.contains_invocation(*root));
        self.view_command_handlers
            .retain(|root, _| self.commands.contains_invocation(*root));
        self.buffers
            .remove_lifecycle(key.extension, key.lifecycle, cx);
        for provider in self.completion_providers() {
            if (provider.extension, provider.lifecycle) == (key.extension, key.lifecycle) {
                self.cancel_completion_provider(provider.id, cx);
            }
        }
        let removed = self
            .semantics
            .remove_lifecycle(key.extension, key.lifecycle, cx);
        for id in removed.view_kinds {
            self.remove_view_kind(&id, cx);
        }
        removed.unheld_disposables
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod extension_buffer_tests;
#[cfg(test)]
mod startup_report_tests;
#[cfg(test)]
mod storage_tests;
#[cfg(test)]
mod web_view_tests;
