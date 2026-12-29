//! Product ownership and foreground routing for the pooled extension host.

pub(crate) mod composites;
mod config;
#[cfg(test)]
mod declaration_tests;
mod editor_handles;
#[cfg(test)]
mod engine_tests;
mod entitlement_toggles;
pub(crate) mod extension_buffers;
mod file_watches;
mod folder_configs;
pub(crate) mod handlers;
mod modals;
mod observation;
mod startup;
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
        ExtensionPool,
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

use editor_handles::{EditorHandle, InputRecording, UndoGroup};
#[cfg(test)]
pub(crate) use entitlement_toggles::{EntitlementCandidate, EntitlementCandidateState};
use file_watches::FileWatch;
#[cfg(test)]
pub(crate) use file_watches::file_watch_count;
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

#[cfg(test)]
const PRIMARY_FIXTURE: &str = r#"
import * as knot from "knot"; const { commands, editor, workbench } = knot;

await commands.register("knot.fixture.primary", async ({ buffer }) => {
  const snapshot = await buffer.snapshot();
  await buffer.applyEdits([{
    range: { startByteOffset: 0, endByteOffset: 0 },
    text: "fixture ",
  }], { ifRevision: snapshot.revision });
});
await knot.completionContract.serve({
  provideCompletions(context) {
    return { items: [{ label: `${context.prefix}Primary`, insertText: `${context.prefix}Primary` }] };
  },
});
await workbench.registerView({
  id: "@fixture/primary.outline",
  title: "Outline",
  content: { kind: "tree", provider: { getChildren(parentId) {
    return parentId === null
      ? [{ id: "fixture", label: "Pooled fixture", collapsibleState: "none" }]
      : [];
  } } },
});
"#;

#[cfg(test)]
const SECONDARY_FIXTURE: &str = r#"
import * as knot from "knot"; const { commands, editor } = knot;

await commands.register("knot.fixture.secondary", async () => ({ status: "handled" }));
await knot.completionContract.serve({
  provideCompletions(context) {
    return { items: [{ label: `${context.prefix}Secondary`, insertText: `${context.prefix}Secondary` }] };
  },
});
"#;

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

/// The wire name of the view `view` in the window `window`.
fn node_target(window: gpui::EntityId, view: gpui::EntityId) -> knot_protocol::ViewNodeTarget {
    knot_protocol::ViewNodeTarget {
        window: knot_protocol::WindowTarget {
            window: product::window_id(window),
        },
        view: view.as_u64().to_string(),
    }
}

pub(crate) fn entity(cx: &App) -> Option<Entity<ProductExtensionHost>> {
    cx.try_global::<ApplicationExtensionHost>()
        .map(|global| global._host.clone())
}

/// The extension pool, for tests that wait until it goes quiet.
#[cfg(any(test, feature = "test-support"))]
pub(crate) fn pool(cx: &App) -> Option<Arc<ExtensionPool>> {
    Some(entity(cx)?.read(cx).pool.clone())
}

/// The process's resident size and each live lifecycle's heap, one list item
/// per lifecycle sorted by name, as Markdown for Show Extension Memory.
pub(crate) fn memory_report(cx: &App) -> String {
    fn mib(bytes: u64) -> String {
        format!("{:.1} MiB", bytes as f64 / (1024.0 * 1024.0))
    }
    let resident =
        knot_host::pool::process_resident_bytes().map_or_else(|| "unavailable".into(), mib);
    let mut report = format!("# Extension memory\n\nProcess resident size: {resident}\n");
    let Some(host) = entity(cx) else {
        return report;
    };
    let host = host.read(cx);
    let mut lines = host
        .pool
        .heap_usage()
        .into_iter()
        .map(|(key, usage)| {
            let label = lifecycle_label(key.extension, key.lifecycle, cx)
                .unwrap_or_else(|| format!("{:?}", key.extension));
            let usage = usage.map_or_else(
                || "running a turn".into(),
                |usage| {
                    format!(
                        "{} used of {}, {} external",
                        mib(usage.used as u64),
                        mib(usage.total as u64),
                        mib(usage.external as u64)
                    )
                },
            );
            format!("- {label}: {usage}")
        })
        .collect::<Vec<_>>();
    lines.sort();
    report.push('\n');
    for line in lines {
        report.push_str(&line);
        report.push('\n');
    }
    report
}

/// The package that defines the contracts Knot itself asks.
const KNOT_CONTRACTS: &str = "knot";

/// The name of the completion contract.
const COMPLETION_CONTRACT: &str = "completion";

/// The name of a language's paste contract.
fn paste_contract(language: &str) -> String {
    format!("paste.{language}")
}

/// A call to a provider of a Knot-defined contract. Knot is the consumer and
/// trusts its own descriptor, so `settle` checks the provider's result only.
pub(crate) struct NativeContractCall {
    execution: knot_host::pool::ExtensionProviderExecution<knot_protocol::ProviderCallResponse>,
    binding: knot_model::contracts::ContractBinding,
    label: String,
    method: &'static str,
}

impl NativeContractCall {
    /// The provider's JSON result, or why the call failed: it threw, stopped,
    /// or answered what the contract does not allow.
    pub(crate) async fn settle(self) -> Result<String, String> {
        let result = self
            .execution
            .await
            .unwrap_or_else(|error| Err(error.to_string()))?;
        self.binding
            .check_result_text(self.method, &result)
            .map_err(|message| format!("{}: {message}", self.label))?;
        Ok(result)
    }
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

#[cfg(test)]
pub(crate) fn completion_provider_count(cx: &App) -> usize {
    entity(cx)
        .map(|host| host.read(cx).completion_providers().len())
        .unwrap_or_default()
}

#[cfg(test)]
thread_local! {
    /// How many times this thread asked to quit.
    pub(crate) static QUITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

pub(crate) fn quit_after_storage(cx: &mut App) {
    #[cfg(test)]
    QUITS.with(|quits| quits.set(quits.get() + 1));
    let Some(host) = entity(cx) else {
        KnotWindow::close_all_terminals(cx);
        crate::app::logging::flush();
        cx.quit();
        return;
    };
    // Each process runs in its own group, so none ends with Knot unless killed.
    host.update(cx, |host, _| host.kill_processes_for_quit());
    let Some(drain) = host.update(cx, |host, cx| {
        host.flush_persisted_buffers(cx);
        host.shutdown_storage()
    }) else {
        return;
    };
    let window_flush = cx.spawn(async move |cx| {
        // Windows are recorded once the window that started quit is released,
        // and before quitting closes them and their terminals.
        let flush = cx.update(|cx| {
            let flush = crate::app::window_record::record_for_quit(cx);
            KnotWindow::close_all_terminals(cx);
            flush
        });
        match flush {
            Some(flush) => flush.await.is_ok(),
            None => true,
        }
    });
    // Debounced application-state writes may still be pending; force them
    // out before exiting so the last customization survives the restart.
    let state_flush = cx
        .try_global::<crate::app::record_store::ApplicationState>()
        .map(|state| state.0.flush());
    // A recovery capture inside its debounce window is drained so the last
    // edits reach the durable store before exit.
    let recovery_flush = cx
        .try_global::<crate::app::recovery::ApplicationRecovery>()
        .map(|recovery| recovery.0.store().flush());
    cx.spawn(async move |cx| {
        drain.await;
        if let Some(flush) = recovery_flush {
            let _ = flush.await;
        }
        window_flush.await;
        if let Some(flush) = state_flush {
            let _ = flush.await;
        }
        crate::app::logging::flush();
        cx.update(|cx| cx.quit());
    })
    .detach();
}

/// Extension timers wait on gpui's background executor, whose test clock
/// `advance_clock` drives.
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

/// The `completion` providers a completion of `resource` asks, oldest first;
/// none without an extension host.
pub(crate) fn completion_providers(
    resource: Option<&knot_model::resource::ResourceUri>,
    cx: &App,
) -> Vec<crate::app::completion::CompletionProviderRegistration> {
    cx.try_global::<ApplicationExtensionHost>()
        .map(|host| host._host.read(cx).completion_providers_for(resource, cx))
        .unwrap_or_default()
}

/// Open a completion in the editor `target` captured, asking `providers`, or
/// every completion provider when none are given.
pub(crate) fn start_completion(
    target: ProductCommandTarget,
    providers: Option<Vec<crate::app::completion::CompletionProviderRegistration>>,
    trigger: crate::app::completion::CompletionTrigger,
    cx: &mut App,
) -> knot_protocol::CommandOutcome {
    let host = cx.global::<ApplicationExtensionHost>()._host.clone();
    host.update(cx, |host, cx| {
        host.start_completion(target, providers, trigger, cx)
    })
}

/// Send the provider `requests` an open completion of `editor` owes, for the
/// document and window it opened in.
pub(crate) fn send_completion_requests(
    editor: Entity<crate::app::editor::Editor>,
    requests: Vec<(
        crate::app::completion::CompletionProviderRegistration,
        crate::app::completion::CompletionRequest,
    )>,
    document: String,
    window: String,
    cx: &mut App,
) {
    let host = cx.global::<ApplicationExtensionHost>()._host.clone();
    host.update(cx, |host, cx| {
        host.send_completion_requests(editor, requests, &document, &window, cx)
    });
}

/// Start the paste provider of `request`'s language, when one is served;
/// `None` when the paste needs no provider.
pub(crate) fn call_paste_provider(
    target: &ProductCommandTarget,
    request: &knot_model::editor::PasteRequest,
    cx: &mut App,
) -> Option<NativeContractCall> {
    let document = target.document_id(cx).ok()?;
    let window = product::window_id(target.window.entity_id());
    entity(cx)?.update(cx, |host, cx| {
        let document = cx
            .try_global::<crate::app::documents::ApplicationDocuments>()?
            .0
            .read(cx)
            .get(document)?;
        host.paste_provider_call(document, Some(window), request, cx)
    })
}

impl ProductExtensionHost {
    /// Start the latest paste provider registered for `request`'s language
    /// that applies to `document`.
    pub(super) fn paste_provider_call(
        &mut self,
        document: &crate::app::documents::Document,
        window: Option<String>,
        request: &knot_model::editor::PasteRequest,
        cx: &App,
    ) -> Option<NativeContractCall> {
        let name = paste_contract(&request.language);
        let owners = crate::app::folder_config::owner_scope(cx);
        let provider = self
            .semantics
            .providers()
            .contracts(KNOT_CONTRACTS, &name)
            .filter(|provider| {
                let owner = ExtensionKey::new(provider.extension, provider.lifecycle);
                owners.applies_to(owner, document.resource_uri())
            })
            .last()?;
        let contract = &provider.contract;
        let method = "providePaste";
        let execution = self
            .pool
            .call_provider(
                ExtensionKey::new(provider.extension, provider.lifecycle),
                knot_protocol::ProviderCallRequest {
                    registration: provider.id,
                    method: method.into(),
                    argument: request.argument(&document.identity().to_string()),
                    window,
                },
            )
            .ok()?;
        Some(NativeContractCall {
            execution,
            binding: knot_model::contracts::ContractBinding::new(contract.schema.clone(), None),
            label: contract.label(),
            method,
        })
    }
}

/// The definitions that get a tool window, which excludes embedded and
/// empty-center views.
pub(crate) fn view_definitions(cx: &App) -> Vec<crate::app::extensions::semantics::ViewDefinition> {
    entity(cx)
        .map(|host| {
            let mut definitions = host.read(cx).semantics.definitions();
            definitions.retain(|definition| !definition.embedded && !definition.empty_center);
            definitions
        })
        .unwrap_or_default()
}

/// The definitions that get a tool window in a window holding `roots`.
pub(crate) fn view_definitions_in(
    roots: &[knot_model::resource::ResourceUri],
    cx: &App,
) -> Vec<crate::app::extensions::semantics::ViewDefinition> {
    let owners = crate::app::folder_config::owner_scope(cx);
    let mut definitions = view_definitions(cx);
    definitions.retain(|definition| owners.visible_in(definition.owner, roots));
    definitions
}

/// Close the composite tabs of folder configurations that `window`, now
/// holding `roots`, no longer shows.
pub(crate) fn close_hidden_composites(
    window: &str,
    roots: &[knot_model::resource::ResourceUri],
    cx: &mut App,
) {
    let Some(host) = entity(cx) else { return };
    let owners = crate::app::folder_config::owner_scope(cx);
    host.update(cx, |host, cx| {
        host.close_composites_hidden_in(window, roots, &owners, cx)
    });
}

/// The ID of the view registered for the empty center, when there is one.
pub(crate) fn empty_center_view(cx: &App) -> Option<String> {
    let host = entity(cx)?;
    let definition = host.read(cx).semantics.empty_center_definition()?;
    Some(definition.id.clone())
}

/// Attach one native view instance to its definition and command catalog.
/// Returns false when the definition disappeared before attachment.
pub(crate) fn attach_view_instance(
    stable_id: String,
    window_id: String,
    view: ExtensionView,
    cx: &mut App,
) -> bool {
    let Some(host) = entity(cx) else { return false };
    host.update(cx, |host, cx| {
        host.attach_view(stable_id, window_id, view, cx)
    })
}

impl ProductExtensionHost {
    /// Replace the layout and toolbar of a layout view in the window the
    /// arguments name, or in every window, and remember them for windows
    /// created later when they name none.
    pub(crate) fn update_layout_view(
        &mut self,
        request: &knot_protocol::RequestContext,
        arguments: handlers::UpdateViewArguments,
        cx: &mut Context<Self>,
    ) -> Result<(), handlers::LayoutViewError> {
        let handlers::UpdateViewArguments {
            registration,
            layout,
            toolbar,
            window,
        } = arguments;
        let kind = self.semantics.owned_layout_kind(registration, request)?;
        let owner = ExtensionKey::new(request.extension, request.lifecycle);
        let views = self.semantics.live_layout_views(&kind, window.as_deref());
        if window.is_some() && views.is_empty() {
            return Err(crate::app::extensions::semantics::SemanticError::ViewNotFound.into());
        }
        // A layout that cannot be built changes nothing, whatever windows
        // are open.
        // A web view shows in one place, so a layout holding one names its
        // window.
        if let Some(layout) = &layout
            && self
                .composite_spec(owner, Some(&kind), layout.clone(), &*cx)?
                .has_web_views()
            && window.is_none()
        {
            return Err(handlers::AccessError::InvalidTarget.into());
        }
        for (window, view) in views {
            self.push_layout(
                owner,
                &kind,
                &window,
                &view,
                layout.as_ref(),
                toolbar.clone(),
                cx,
            )?;
        }
        if window.is_none() {
            self.semantics.retain_layout(registration, layout, toolbar);
        }
        Ok(())
    }

    /// Show a layout view in `window` what the package last set in every
    /// window.
    fn apply_retained_layout(&mut self, kind: &str, window: &str, cx: &mut Context<Self>) {
        let Some((owner, retained)) = self.semantics.retained_layout(kind) else {
            return;
        };
        if retained.layout.is_none() && retained.toolbar.is_none() {
            return;
        }
        for (window, view) in self.semantics.live_layout_views(kind, Some(window)) {
            let _ = self.push_layout(
                owner,
                kind,
                &window,
                &view,
                retained.layout.as_ref(),
                retained.toolbar.clone(),
                cx,
            );
        }
    }

    /// Replace what one layout view shows, and bind the contributed views its
    /// new layout added.
    #[allow(clippy::too_many_arguments)]
    fn push_layout(
        &mut self,
        owner: ExtensionKey,
        kind: &str,
        window: &str,
        view: &Entity<crate::app::layout_view::LayoutView>,
        layout: Option<&composites::LayoutWire>,
        toolbar: Option<Vec<crate::app::view_layout::ToolbarButton>>,
        cx: &mut Context<Self>,
    ) -> Result<(), handlers::LayoutViewError> {
        let spec = layout
            .map(|layout| self.composite_spec(owner, Some(kind), layout.clone(), &*cx))
            .transpose()?;
        if spec
            .as_ref()
            .is_some_and(|spec| !view.read(cx).places_web_views(spec, cx))
        {
            return Err(handlers::OpenError::WebViewInUse.into());
        }
        let attached = product::operations::update_layout_view(window, view, spec, toolbar, cx);
        for hosted in attached {
            let hosted_kind = hosted.kind(cx);
            self.attach_view(hosted_kind, window.to_owned(), hosted, cx);
        }
        Ok(())
    }

    /// Attach a native view instance to the definition `stable_id` names.
    pub(crate) fn attach_view(
        &mut self,
        stable_id: String,
        window_id: String,
        view: ExtensionView,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.semantics.has_definition(&stable_id) {
            return false;
        }
        let view_id = view.instance_id(cx);
        if self
            .commands
            .catalog()
            .borrow_mut()
            .bind_view(&stable_id, view_id)
            .is_err()
        {
            return false;
        }
        let attached = match &view {
            ExtensionView::Tree(tree) => self
                .semantics
                .add_tree_view(stable_id, window_id, tree.clone(), cx)
                .is_ok(),
            ExtensionView::Layout(layout, _) => {
                self.semantics
                    .add_layout_view(stable_id, window_id, layout.clone());
                true
            }
        };
        if !attached {
            self.commands.catalog().borrow_mut().remove_view(view_id);
            return false;
        }
        true
    }
}

/// Give a layout view attached to a window what the package last set in every
/// window.
pub(crate) fn apply_retained_layout(kind: String, window: String, cx: &mut App) {
    let Some(host) = entity(cx) else { return };
    host.update(cx, |host, cx| {
        host.apply_retained_layout(&kind, &window, cx)
    });
}

pub(crate) fn detach_view_instance(view: ViewId, cx: &mut App) {
    let Some(host) = entity(cx) else { return };
    host.update(cx, |host, cx| {
        host.semantics.remove_tree_view(view, cx);
        host.commands.catalog().borrow_mut().remove_view(view);
    });
}

pub(crate) fn route_tree_event(event: &TreeViewEvent, cx: &mut App) {
    let Some(host) = entity(cx) else { return };
    host.update(cx, |host, cx| host.handle_tree_event(event, cx));
}

pub(crate) fn start_view_command(
    command: Command,
    target: ProductCommandTarget,
    handler: CommandTarget,
    completion: crate::app::CommandCompletion,
    cx: &mut App,
) -> Result<(), knot_protocol::CommandOutcome> {
    target.validate(cx)?;
    let host = entity(cx).ok_or(knot_protocol::CommandOutcome::InvalidTarget)?;
    host.update(cx, |host, cx| {
        host.start_view_command(command, target, handler, completion, cx)
    })
}

pub(crate) fn start_global_command(
    command: Command,
    target: ProductCommandTarget,
    handler: CommandTarget,
    completion: crate::app::CommandCompletion,
    cx: &mut App,
) -> Result<(), knot_protocol::CommandOutcome> {
    let host = entity(cx).ok_or(knot_protocol::CommandOutcome::InvalidTarget)?;
    host.update(cx, |host, cx| {
        host.start_global_command(command, target, handler, completion, cx)
    })
}

fn complete_nested_command(
    host: &Entity<ProductExtensionHost>,
    child: CommandInvocationId,
    outcome: knot_protocol::CommandOutcome,
    cx: &mut App,
) {
    host.update(cx, |host, cx| {
        host.commands.complete(child, outcome);
        host.drain_command_events(cx);
    });
}

fn route_nested_command(
    request: knot_protocol::RequestContext,
    command: Command,
    sender: crate::app::commands::extension::CommandReply,
    cx: &mut App,
) {
    use knot_protocol::{CommandInvokeDispatch, CommandOutcome};
    let mut reply = Some(sender);

    let Some(host) = entity(cx) else { return };
    let parent = request.invocation.expect("nested invocation");
    if let Err(outcome) = host
        .read(cx)
        .commands
        .admit_child(parent, (request.extension, request.lifecycle))
    {
        let _ = reply
            .take()
            .unwrap()
            .send(Ok(CommandInvokeDispatch::Outcome { outcome }));
        return;
    }
    let target = host
        .read(cx)
        .commands
        .root_of(parent)
        .and_then(|root| host.read(cx).command_targets.get(&root).cloned());
    let Some(target) = target else {
        let _ = reply
            .take()
            .unwrap()
            .send(Ok(CommandInvokeDispatch::Outcome {
                outcome: CommandOutcome::Cancelled,
            }));
        return;
    };
    let (completion, receiver) = crate::app::CommandCompletion::new();
    let claim = dispatch_to_captured_target(&command, &target, completion, cx);
    let (response, child) = host.update(cx, |host, cx| {
        let routed = match &claim {
            CommandClaim::Extension { handler, .. } => RoutedCommandTarget::Extension(*handler),
            _ => RoutedCommandTarget::Window,
        };
        let (response, child) =
            host.commands
                .handle_routed_child(&request, command.clone(), routed, &mut reply);
        if let (
            CommandClaim::Extension {
                handler,
                view: Some(_),
            },
            Some(child),
        ) = (&claim, child)
        {
            host.view_command_handlers
                .insert(child, (*handler, command.name.clone()));
        }
        host.drain_command_events(cx);
        (response, child)
    });
    if let Some(response) = response {
        let _ = reply.take().unwrap().send(response);
    }
    let Some(child) = child else { return };
    match claim {
        CommandClaim::Declined => {
            complete_nested_command(&host, child, CommandOutcome::Unavailable, cx)
        }
        CommandClaim::Finished(outcome) => complete_nested_command(&host, child, outcome, cx),
        CommandClaim::Pending(start) => match start(cx) {
            Err(outcome) => complete_nested_command(&host, child, outcome, cx),
            Ok(()) => {
                cx.spawn(async move |cx| {
                    let outcome = receiver.await.unwrap_or(CommandOutcome::Cancelled);
                    host.update(cx, |host, cx| {
                        host.commands.complete(child, outcome);
                        host.drain_command_events(cx);
                    });
                })
                .detach();
            }
        },
        CommandClaim::Extension { .. } => {}
    }
}

/// Test hosts keep extension storage in memory, so bundled packages never
/// read the developer's real records and every test starts empty.
/// Production uses the platform application-data root.
#[cfg(any(test, feature = "test-support"))]
fn test_storage(
    cx: &mut Context<ProductExtensionHost>,
) -> Result<crate::app::extensions::storage::ExtensionStorage, String> {
    Ok(
        crate::app::extensions::storage::ExtensionStorage::in_memory(
            cx.background_executor().clone(),
        ),
    )
}

#[cfg(not(any(test, feature = "test-support")))]
fn test_storage(
    cx: &mut Context<ProductExtensionHost>,
) -> Result<crate::app::extensions::storage::ExtensionStorage, String> {
    crate::app::extensions::storage::ExtensionStorage::user_root().map(|root| {
        crate::app::extensions::storage::ExtensionStorage::new(
            root,
            cx.background_executor().clone(),
        )
    })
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

    #[cfg(test)]
    pub(crate) fn storage_stopping(&self) -> bool {
        self.storage_stopping
    }

    pub(crate) fn shutdown_storage(&mut self) -> Option<Task<()>> {
        if self.storage_stopping {
            return None;
        }
        self.storage_stopping = true;
        Some(
            match std::mem::replace(
                &mut self.storage,
                Err("application is shutting down".into()),
            ) {
                Ok(storage) => storage.shutdown(),
                Err(_) => Task::ready(()),
            },
        )
    }

    fn refresh_storage_callers(&mut self) {
        let callers = std::mem::take(&mut self.storage_callers);
        self.storage_callers = callers
            .into_iter()
            .filter(|(request, caller)| {
                let Some(caller) = caller.upgrade() else {
                    return false;
                };
                if !self.operation_is_live(
                    ExtensionKey::new(request.extension, request.lifecycle),
                    request.invocation,
                ) {
                    caller.store(false, Ordering::Release);
                    return false;
                }
                true
            })
            .collect();
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn set_test_storage_root(&mut self, root: PathBuf, cx: &Context<Self>) {
        self.storage = Ok(crate::app::extensions::storage::ExtensionStorage::new(
            root,
            cx.background_executor().clone(),
        ));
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

    /// How many spawned processes still hold a registry entry.
    #[cfg(test)]
    pub(crate) fn live_process_count_for_test(&self) -> usize {
        self.processes.len()
    }

    /// How many text searches still hold a registry entry.
    #[cfg(test)]
    pub(crate) fn live_text_search_count_for_test(&self) -> usize {
        self.text_searches.len()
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

    #[cfg(test)]
    pub(crate) fn load_test_source(
        &mut self,
        key: ExtensionKey,
        source: &str,
    ) -> Result<ExtensionExecution, String> {
        let graph = ModuleGraph::new(
            "file:///fixtures/view-command/",
            "main.js",
            BTreeMap::from([("main.js".into(), Arc::from(source))]),
        )
        .map_err(|error| error.to_string())?;
        self.load_package(key, graph, None)
    }

    /// Loads the package `name` from `main`, publishing `contract` when given,
    /// that requires the package whose name and contract module are `required`.
    #[cfg(test)]
    pub(crate) fn load_test_contract_package(
        &mut self,
        key: ExtensionKey,
        name: &str,
        main: &str,
        contract: Option<&str>,
        required: Option<(&str, &str)>,
    ) -> Result<ExtensionExecution, String> {
        let root = |name: &str| format!("file:///fixtures/{}/", name.replace(['@', '/'], "-"));
        let mut files = BTreeMap::from([("main.js".to_owned(), Arc::from(main))]);
        if let Some(contract) = contract {
            files.insert("contract.js".into(), Arc::from(contract));
        }
        let mut graph = ModuleGraph::new(&root(name), "main.js", files)?
            .owned_by(name, contract.map(|_| "contract.js"))?;
        if let Some((required, contract)) = required {
            graph = graph.with_dependency(
                required,
                &root(required),
                "main.js",
                "contract.js",
                &BTreeMap::from([("contract.js".to_owned(), Arc::from(contract))]),
            )?;
        }
        self.load_package(key, graph, None)
    }

    /// Like [`Self::load_test_source`], with storage owned by `package`.
    #[cfg(test)]
    pub(crate) fn load_test_source_with_storage(
        &mut self,
        key: ExtensionKey,
        source: &str,
        package: &str,
    ) -> Result<ExtensionExecution, String> {
        let graph = ModuleGraph::new(
            "file:///fixtures/view-command/",
            "main.js",
            BTreeMap::from([("main.js".into(), Arc::from(source))]),
        )
        .map_err(|error| error.to_string())?;
        let owner = crate::app::extensions::storage::StorageOwner::package(package)?;
        self.load_package(key, graph, Some(owner))
    }

    fn admit_lifecycle(&mut self, key: ExtensionKey) {
        if self.lifecycles.insert(key) {
            self.buffers.admit_lifecycle(key.extension, key.lifecycle);
            self.commands.admit_lifecycle(key.extension, key.lifecycle);
            self.semantics.admit_lifecycle(key.extension, key.lifecycle);
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn take_test_application_events(&mut self) -> Vec<knot_protocol::ApplicationEvent> {
        std::mem::take(&mut self.application_events)
    }

    #[cfg(test)]
    pub(crate) fn application_observer_count(&self) -> usize {
        self.application_observation.subscriptions().count()
    }

    #[cfg(test)]
    pub(crate) fn lifecycle_count(&self) -> usize {
        self.lifecycles.len()
    }

    #[cfg(test)]
    pub(crate) fn start_test_fixture(&mut self, name: &str, cx: &mut Context<Self>) {
        for (index, source) in [PRIMARY_FIXTURE, SECONDARY_FIXTURE].into_iter().enumerate() {
            let id = self.next_extension_id.fetch_add(1, Ordering::Relaxed);
            assert_ne!(id, u64::MAX, "extension identity exhausted");
            let key = ExtensionKey::new(ExtensionId::new(id), ExtensionLifecycleId::new(1));
            let graph = ModuleGraph::new(
                &format!("file:///fixtures/product-{index}/"),
                "main.js",
                BTreeMap::from([("main.js".into(), Arc::from(source))]),
            )
            .expect("test fixture graph is valid");
            let execution = self.load_package(key, graph, None);
            match execution {
                Ok(execution) => {
                    let name = name.to_owned();
                    let pool = self.pool.clone();
                    cx.spawn(async move |this, cx| {
                        if let Err(error) = execution.await {
                            let _ = pool.unload(key);
                            let _ = this.update(cx, |host, cx| host.remove_lifecycle(key, cx));
                            tracing::error!(target: "knot::extensions", "fixture {name:?} extension {index} failed: {error}");
                        }
                    })
                    .detach();
                }
                Err(error) => {
                    tracing::error!(target: "knot::extensions", "cannot start fixture {name:?} extension {index}: {error}");
                }
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn load(
        &mut self,
        key: ExtensionKey,
        config: ExtensionConfig,
    ) -> Result<(), knot_host::pool::ExtensionPoolError> {
        self.pool.load(key, config)?;
        self.admit_lifecycle(key);
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn unload(
        &mut self,
        key: ExtensionKey,
        cx: &mut Context<Self>,
    ) -> Result<(), knot_host::pool::ExtensionPoolError> {
        self.pool.unload(key)?;
        self.remove_lifecycle(key, cx);
        Ok(())
    }

    /// Unload `key` and wait until the scheduler would admit a new lifecycle
    /// of its extension.
    #[cfg(test)]
    pub(crate) fn unload_and_wait(
        host: &Entity<Self>,
        key: ExtensionKey,
        cx: &mut gpui::TestAppContext,
    ) {
        host.update(cx, |host, cx| host.unload(key, cx).unwrap());
        let pool = cx.read(|cx| host.read(cx).pool.clone());
        crate::test_support::wait_until(cx, |_| pool.is_released(key));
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
            },
            cx,
        );
    }

    /// Handle the end of `key`'s lifecycle with `failure`, as the pool reports
    /// a package that failed while running.
    #[cfg(test)]
    pub(crate) fn fail_package_for_test(
        &mut self,
        name: &str,
        failure: Failure,
        cx: &mut Context<Self>,
    ) {
        let key = self.package_keys[name];
        self.handle_event(
            ExtensionEvent::LifecycleEnded {
                key,
                reason: ExtensionExit::Failed(failure),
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

    #[cfg(test)]
    pub(crate) fn hold_clipboard_writes(&mut self) {
        self.hold_requests("writeClipboardText");
    }

    /// Hold the requests of `operation` until [`Self::release_view_requests`].
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn hold_requests(&mut self, operation: &'static str) {
        self.held_operation = Some(operation);
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn pending_view_request_count(&self) -> usize {
        self.deferred_view_requests.len()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn release_view_requests(&mut self, cx: &mut Context<Self>) {
        self.held_operation = None;
        for request in std::mem::take(&mut self.deferred_view_requests) {
            self.handle_request(request, cx);
        }
    }

    fn context_target(
        &self,
        request: &knot_protocol::RequestContext,
        explicit: Option<CommandInvocationId>,
        cx: &App,
    ) -> Result<&ProductCommandTarget, handlers::AccessError> {
        use handlers::AccessError;
        let root = self.commands.authorize_context(request, explicit)?;
        let target = self
            .command_targets
            .get(&root)
            .ok_or(AccessError::InvalidTarget)?;
        target
            .validate(cx)
            .map_err(|_| AccessError::InvalidTarget)?;
        Ok(target)
    }

    fn contextual_buffer(
        &self,
        request: &knot_protocol::RequestContext,
        explicit: Option<CommandInvocationId>,
        cx: &App,
    ) -> Result<Option<knot_protocol::BufferHandle>, handlers::AccessError> {
        self.context_target(request, explicit, cx)?;
        Ok(self.commands.captured_buffer(request.invocation.unwrap()))
    }

    fn contextual_selected_tree_item(
        &self,
        request: &knot_protocol::RequestContext,
        explicit: Option<CommandInvocationId>,
        cx: &App,
    ) -> Result<Option<String>, handlers::ContextError> {
        use crate::app::workbench::ExtensionView;
        let view = self.contextual_extension_view(request, explicit, cx)?;
        match view {
            ExtensionView::Tree(_) => Ok(view.selected_tree_item(cx)),
            ExtensionView::Layout(..) => Err(handlers::ContextError::UnsupportedOperation),
        }
    }

    /// The contributed view a view-scoped command handler was admitted for.
    fn contextual_extension_view(
        &self,
        request: &knot_protocol::RequestContext,
        explicit: Option<CommandInvocationId>,
        cx: &App,
    ) -> Result<ExtensionView, handlers::ContextError> {
        use handlers::{AccessError, ContextError};
        let target = self.context_target(request, explicit, cx)?;
        let (handler, name) = self
            .view_command_handlers
            .get(&request.invocation.unwrap())
            .ok_or(ContextError::UnsupportedOperation)?;
        let view = target.view.ok_or(ContextError::UnsupportedOperation)?;
        if self
            .commands
            .catalog()
            .borrow()
            .resolve_view(view, name.as_ref())
            != Some(*handler)
        {
            return Err(AccessError::InvalidTarget.into());
        }
        let Some(crate::app::workbench::CommandView::Extension(extension)) =
            target.command_view(cx)
        else {
            return Err(AccessError::InvalidTarget.into());
        };
        if extension.instance_id(cx) != view {
            return Err(AccessError::InvalidTarget.into());
        }
        Ok(extension)
    }

    fn drain_command_events(&mut self, cx: &mut Context<Self>) {
        loop {
            let events = self.commands.drain_events().collect::<Vec<_>>();
            if events.is_empty() {
                break;
            }
            for event in events {
                match event {
                    ExtensionCommandEvent::CancelExtension {
                        extension,
                        lifecycle,
                        invocation,
                    } => {
                        self.cancel_transients(extension, lifecycle, Some(invocation), cx);
                        let _ = self
                            .pool
                            .cancel_command(ExtensionKey::new(extension, lifecycle), invocation);
                    }
                    ExtensionCommandEvent::DispatchExtension {
                        root,
                        mut invocation,
                        buffer,
                    } => {
                        invocation.capture = self.command_targets.get(&root).map(|target| {
                            Box::new(knot_protocol::CommandCapture {
                                authority: root,
                                window: product::window_id(target.window.entity_id()),
                                view: target.view.map(|view| format!("{view:?}")),
                                view_target: target.tab.map(|tab| {
                                    Box::new(knot_protocol::PresentationTarget {
                                        pane: knot_protocol::PaneTarget {
                                            window: knot_protocol::WindowTarget {
                                                window: product::window_id(
                                                    target.window.entity_id(),
                                                ),
                                            },
                                            workbench: target
                                                .workbench
                                                .entity_id()
                                                .as_u64()
                                                .to_string(),
                                            pane: tab.pane.value().to_string(),
                                        },
                                        tab: tab.tab.value().to_string(),
                                        presentation: tab.presentation.value().to_string(),
                                    })
                                }),
                                tool: target.extension_tool_id(cx),
                                resource: target.resource.clone(),
                                editor: matches!(
                                    target.command_view(cx),
                                    Some(crate::app::workbench::CommandView::Editor(_))
                                ),
                                focused_view: target.leaf.map(|leaf| {
                                    Box::new(node_target(target.window.entity_id(), leaf))
                                }),
                                view_chain: target
                                    .view_chain(cx)
                                    .into_iter()
                                    .skip(1)
                                    .map(|view| node_target(target.window.entity_id(), view))
                                    .collect(),
                                active_editor: target
                                    .active_editor
                                    .as_ref()
                                    .and_then(gpui::WeakEntity::upgrade)
                                    .map(|editor| {
                                        Box::new(node_target(
                                            target.window.entity_id(),
                                            editor.entity_id(),
                                        ))
                                    }),
                            })
                        });
                        let id = invocation.id;
                        let key = ExtensionKey::new(invocation.extension, invocation.lifecycle);
                        let Ok(execution) = self.pool.invoke_command(key, invocation, buffer)
                        else {
                            self.commands
                                .complete(id, knot_protocol::CommandOutcome::Unavailable);
                            continue;
                        };
                        cx.spawn(async move |this, cx| {
                            let outcome = execution
                                .await
                                .unwrap_or(knot_protocol::CommandOutcome::Cancelled);
                            let _ = this.update(cx, |this, cx| {
                                let outcome =
                                    this.validate_view_command_outcome(id, root, outcome, cx);
                                this.commands.complete(id, outcome);
                                if id == root {
                                    this.command_targets.remove(&root);
                                    this.view_command_handlers.remove(&root);
                                }
                                this.drain_command_events(cx);
                            });
                        })
                        .detach();
                    }
                }
            }
        }
        self.view_command_handlers
            .retain(|invocation, _| self.commands.contains_invocation(*invocation));
        self.refresh_storage_callers();
    }

    fn validate_view_command_outcome(
        &self,
        invocation: CommandInvocationId,
        root: CommandInvocationId,
        outcome: knot_protocol::CommandOutcome,
        cx: &App,
    ) -> knot_protocol::CommandOutcome {
        use knot_protocol::CommandOutcome;

        if invocation == root {
            return outcome;
        }
        let Some((handler, name)) = self.view_command_handlers.get(&invocation) else {
            return outcome;
        };
        let Some(target) = self.command_targets.get(&root) else {
            return CommandOutcome::InvalidTarget;
        };
        if let Err(invalid) = target.validate(cx) {
            return invalid;
        }
        if !self
            .lifecycles
            .contains(&ExtensionKey::new(handler.extension, handler.lifecycle))
            || target.view.is_none_or(|view| {
                self.commands
                    .catalog()
                    .borrow()
                    .resolve_view(view, name.as_ref())
                    != Some(*handler)
            })
        {
            CommandOutcome::Cancelled
        } else {
            outcome
        }
    }

    fn handle_tree_event(&mut self, event: &TreeViewEvent, cx: &mut Context<Self>) {
        match event {
            TreeViewEvent::RequestChildren { provider, request } => {
                let key = ExtensionKey::new(provider.extension, provider.lifecycle);
                let fallback = request.clone();
                match self.pool.request_tree_children(key, request.clone()) {
                    Ok(execution) => {
                        cx.spawn(async move |this, cx| {
                            let response = execution.await.unwrap_or_else(|error| {
                                knot_protocol::TreeChildrenResponse {
                                    registration: fallback.registration,
                                    window: fallback.window.clone(),
                                    view: fallback.view,
                                    parent_id: fallback.parent_id.clone(),
                                    generation: fallback.generation,
                                    result: Err(knot_protocol::TreeProviderError {
                                        message: error.to_string(),
                                    }),
                                }
                            });
                            let _ = this.update(cx, |this, cx| {
                                this.semantics.apply_tree_response(response, cx);
                            });
                        })
                        .detach();
                    }
                    Err(error) => {
                        self.semantics.apply_tree_response(
                            knot_protocol::TreeChildrenResponse {
                                registration: fallback.registration,
                                window: fallback.window.clone(),
                                view: fallback.view,
                                parent_id: fallback.parent_id.clone(),
                                generation: fallback.generation,
                                result: Err(knot_protocol::TreeProviderError {
                                    message: error.to_string(),
                                }),
                            },
                            cx,
                        );
                    }
                }
            }
            TreeViewEvent::InvokeCommand {
                provider,
                command,
                arguments,
                window,
                view,
                resource,
                started,
            } => {
                if !self
                    .lifecycles
                    .contains(&ExtensionKey::new(provider.extension, provider.lifecycle))
                {
                    return;
                }
                // The tree must still have focus in its session.
                let Some(target) = product::find_window(window, cx).map(|window| {
                    window.update(cx, |window, cx| {
                        window.capture_row_target(resource.clone(), cx)
                    })
                }) else {
                    return;
                };
                if target.view != Some(*view) {
                    return;
                }
                let dispatcher = cx.global::<ApplicationProductCommands>().0.clone();
                let execution = dispatcher.update(cx, |dispatcher, cx| {
                    dispatcher.dispatch(
                        Command {
                            name: command.clone().into(),
                            arguments: arguments.clone(),
                        },
                        target,
                        cx,
                    )
                });
                if let Some(started) = started {
                    started(execution.completion, cx);
                }
            }
            TreeViewEvent::SelectionChanged {
                provider,
                window,
                view,
                key,
                selected,
            } => {
                let change = crate::app::extensions::semantics::TreeSelection {
                    window: window.clone(),
                    instance: *view,
                    key: key.clone(),
                    id: selected.clone(),
                };
                if self
                    .semantics
                    .tree_selection_changed(provider.registration, change)
                {
                    let _ = self.pool.dispatch_editor_event(
                        ExtensionKey::new(provider.extension, provider.lifecycle),
                        provider.registration.value(),
                        knot_protocol::EditorEvent::TreeSelectionChanged,
                    );
                }
            }
            // The window owning the tree handles its menu's focus.
            TreeViewEvent::ContextMenuOpened | TreeViewEvent::ContextMenuClosed => {}
        }
    }

    fn start_global_command(
        &mut self,
        command: Command,
        target: ProductCommandTarget,
        handler: CommandTarget,
        completion: crate::app::CommandCompletion,
        cx: &mut Context<Self>,
    ) -> Result<(), knot_protocol::CommandOutcome> {
        use knot_protocol::CommandOutcome;

        target.validate(cx)?;
        if target.window(cx).is_none() {
            return Err(CommandOutcome::InvalidTarget);
        }
        let name = command.name.clone();
        if self.commands.catalog().borrow().resolve(name.as_ref())
            != Ok(CommandTargetKind::Extension(handler))
            || !self
                .lifecycles
                .contains(&ExtensionKey::new(handler.extension, handler.lifecycle))
        {
            return Err(CommandOutcome::Cancelled);
        }
        let buffer = self.open_target_buffer(&target, cx);
        let execution = self
            .commands
            .enqueue_extension_root(command, handler, buffer);
        self.command_targets.insert(execution.id, target.clone());
        self.drain_command_events(cx);
        cx.spawn(async move |this, cx| {
            let outcome = execution
                .completion
                .await
                .unwrap_or(CommandOutcome::Cancelled);
            // The handler's own failure is logged even when a target that
            // closed meanwhile replaces it below.
            completion.log_user_outcome(&outcome);
            let outcome = cx.update(|cx| {
                if target.window(cx).is_none() {
                    return CommandOutcome::InvalidTarget;
                }
                if let Err(invalid) = target.validate(cx) {
                    return invalid;
                }
                let Some(host) = this.upgrade() else {
                    return CommandOutcome::Cancelled;
                };
                let host = host.read(cx);
                if !host
                    .lifecycles
                    .contains(&ExtensionKey::new(handler.extension, handler.lifecycle))
                    || host.commands.catalog().borrow().resolve(name.as_ref())
                        != Ok(CommandTargetKind::Extension(handler))
                {
                    CommandOutcome::Cancelled
                } else {
                    outcome
                }
            });
            completion.complete(outcome);
        })
        .detach();
        Ok(())
    }

    fn start_view_command(
        &mut self,
        command: Command,
        target: ProductCommandTarget,
        handler: CommandTarget,
        completion: crate::app::CommandCompletion,
        cx: &mut Context<Self>,
    ) -> Result<(), knot_protocol::CommandOutcome> {
        let view = target
            .view
            .ok_or(knot_protocol::CommandOutcome::InvalidTarget)?;
        let active = self
            .commands
            .catalog()
            .borrow()
            .resolve_view(view, command.name.as_ref());
        if active != Some(handler)
            || !self
                .lifecycles
                .contains(&ExtensionKey::new(handler.extension, handler.lifecycle))
        {
            return Err(knot_protocol::CommandOutcome::InvalidTarget);
        }
        let buffer = self.open_target_buffer(&target, cx);
        let name = command.name.clone();
        let execution = self
            .commands
            .enqueue_extension_root(command, handler, buffer);
        self.command_targets.insert(execution.id, target.clone());
        self.view_command_handlers
            .insert(execution.id, (handler, name.clone()));
        self.drain_command_events(cx);
        cx.spawn(async move |this, cx| {
            let outcome = execution
                .completion
                .await
                .unwrap_or(knot_protocol::CommandOutcome::Cancelled);
            let outcome = cx.update(|cx| {
                let Some(host) = this.upgrade() else {
                    return knot_protocol::CommandOutcome::Cancelled;
                };
                // A dead lifecycle cancels the command even when its frame
                // was detached first; a live lifecycle with an invalid
                // target is a distinct InvalidTarget result.
                let host = host.read(cx);
                if !host
                    .lifecycles
                    .contains(&ExtensionKey::new(handler.extension, handler.lifecycle))
                {
                    return knot_protocol::CommandOutcome::Cancelled;
                }
                if let Err(invalid) = target.validate_view(cx) {
                    return invalid;
                }
                if target.view.is_none_or(|view| {
                    host.commands
                        .catalog()
                        .borrow()
                        .resolve_view(view, name.as_ref())
                        != Some(handler)
                }) {
                    return knot_protocol::CommandOutcome::Cancelled;
                }
                outcome
            });
            completion.complete(outcome);
        })
        .detach();
        Ok(())
    }

    fn start_completion(
        &mut self,
        target: ProductCommandTarget,
        providers: Option<Vec<crate::app::completion::CompletionProviderRegistration>>,
        trigger: crate::app::completion::CompletionTrigger,
        cx: &mut Context<Self>,
    ) -> knot_protocol::CommandOutcome {
        let document = match target.document_id(cx) {
            Ok(document) => document,
            Err(outcome) => return outcome,
        };
        let Some((document, resource)) = cx
            .try_global::<crate::app::documents::ApplicationDocuments>()
            .and_then(|documents| {
                let document = documents.0.read(cx).get(document)?;
                Some((
                    document.identity().to_string(),
                    document.resource_uri().cloned(),
                ))
            })
        else {
            return knot_protocol::CommandOutcome::InvalidTarget;
        };
        let Some(workbench) = target.workbench.upgrade() else {
            return knot_protocol::CommandOutcome::InvalidTarget;
        };
        let workbench = workbench.read(cx);
        let Some(editor) = target
            .tab
            .and_then(|captured| workbench.tab(captured.pane, captured.tab))
            .filter(|tab| Some(tab.surface_id()) == target.surface())
            .and_then(|tab| workbench.editor(tab))
            .map(|view| view.read(cx).editor().clone())
        else {
            return knot_protocol::CommandOutcome::InvalidTarget;
        };
        let window = product::window_id(target.window.entity_id());
        self.completion_editors
            .retain(|editor| editor.upgrade().is_some());
        if !self
            .completion_editors
            .iter()
            .any(|candidate| candidate.upgrade().as_ref() == Some(&editor))
        {
            self.completion_editors.push(editor.downgrade());
        }
        let providers =
            providers.unwrap_or_else(|| self.completion_providers_for(resource.as_ref(), cx));
        let requests = editor.update(cx, |editor, cx| {
            editor.start_completion(providers, trigger, (document.clone(), window.clone()), cx)
        });
        self.send_completion_requests(editor, requests, &document, &window, cx);
        knot_protocol::CommandOutcome::Completed
    }

    /// Ask each provider of `requests` for `editor`'s completion, for
    /// `document` in `window`. A request cancels the provider's earlier one, and
    /// its answer settles back into the editor.
    fn send_completion_requests(
        &mut self,
        editor: Entity<crate::app::editor::Editor>,
        requests: Vec<(
            crate::app::completion::CompletionProviderRegistration,
            crate::app::completion::CompletionRequest,
        )>,
        document: &str,
        window: &str,
        cx: &mut Context<Self>,
    ) {
        for (provider, request) in requests {
            editor.update(cx, |editor, _| {
                editor.cancel_completion_request(provider.id)
            });
            let method = "provideCompletions";
            let execution = self
                .semantics
                .providers()
                .registration(provider.id)
                .map(|registration| &registration.contract)
                .ok_or_else(|| "the completion provider is no longer served".to_owned())
                .and_then(|contract| {
                    let execution = self
                        .pool
                        .call_provider(
                            ExtensionKey::new(provider.extension, provider.lifecycle),
                            knot_protocol::ProviderCallRequest {
                                registration: request.registration,
                                method: method.into(),
                                argument: request.argument(document),
                                window: Some(window.to_owned()),
                            },
                        )
                        .map_err(|error| error.to_string())?;
                    Ok(NativeContractCall {
                        execution,
                        binding: knot_model::contracts::ContractBinding::new(
                            contract.schema.clone(),
                            None,
                        ),
                        label: contract.label(),
                        method,
                    })
                });
            let generation = request.generation;
            let editor_for_task = editor.clone();
            let label = provider.label.clone();
            let started = std::time::Instant::now();
            let task = cx.spawn(async move |_, cx| {
                let result = match execution {
                    Ok(call) => call.settle().await,
                    Err(error) => Err(error),
                };
                tracing::debug!(
                    target: "knot::completion",
                    "{label} answered a request for {:?} in {:?}",
                    request.prefix,
                    started.elapsed(),
                );
                editor_for_task.update(cx, |editor, cx| {
                    editor.apply_completion_response(request.response(result), cx);
                });
            });
            editor.update(cx, |editor, _| {
                editor.retain_completion_task(generation, provider.id, task)
            });
        }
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

    /// The `completion` providers that apply to `resource`, oldest first.
    fn completion_providers_for(
        &self,
        resource: Option<&knot_model::resource::ResourceUri>,
        cx: &App,
    ) -> Vec<crate::app::completion::CompletionProviderRegistration> {
        let owners = crate::app::folder_config::owner_scope(cx);
        let mut providers = self.completion_providers();
        providers.retain(|provider| {
            let owner = ExtensionKey::new(provider.extension, provider.lifecycle);
            owners.applies_to(owner, resource)
        });
        providers
    }

    /// Every `completion` contract provider, oldest first, each labelled with
    /// its package.
    fn completion_providers(&self) -> Vec<crate::app::completion::CompletionProviderRegistration> {
        self.semantics
            .providers()
            .contracts(KNOT_CONTRACTS, COMPLETION_CONTRACT)
            .map(
                |provider| crate::app::completion::CompletionProviderRegistration {
                    id: provider.id,
                    extension: provider.extension,
                    lifecycle: provider.lifecycle,
                    label: self
                        .lifecycle_label(ExtensionKey::new(provider.extension, provider.lifecycle))
                        .unwrap_or_else(|| provider.contract.name.clone()),
                    trigger_characters: provider.trigger_characters.clone(),
                },
            )
            .collect()
    }

    fn cancel_completion_provider(
        &mut self,
        registration: knot_protocol::ProviderRegistrationId,
        cx: &mut App,
    ) {
        self.completion_editors.retain(|editor| {
            let Some(editor) = editor.upgrade() else {
                return false;
            };
            editor.update(cx, |editor, cx| {
                editor.cancel_completion_provider(registration, cx)
            });
            true
        });
    }

    fn open_target_buffer(
        &mut self,
        target: &ProductCommandTarget,
        cx: &mut Context<Self>,
    ) -> Option<knot_protocol::BufferHandle> {
        if target.view.is_some() {
            return None;
        }
        let crate::app::workbench::CommandView::Editor(editor) = target.command_view(cx)? else {
            return None;
        };
        let model = editor.read(cx).model().clone();
        Some(self.track_buffer(&model, cx))
    }

    pub(crate) fn operation_is_live(
        &self,
        key: ExtensionKey,
        invocation: Option<CommandInvocationId>,
    ) -> bool {
        self.lifecycles.contains(&key) && !self.commands.is_cancelled(invocation)
    }

    fn document_destination(
        &self,
        request: &knot_protocol::RequestContext,
        target: Option<knot_protocol::DocumentDestination>,
        cx: &App,
    ) -> Result<knot_protocol::DocumentDestination, handlers::AccessError> {
        use knot_protocol::DocumentDestination;
        if let Some(target) = target {
            return Ok(target);
        }
        Ok(DocumentDestination::Window(
            self.operation_window(request, cx)?,
        ))
    }

    fn operation_window(
        &self,
        request: &knot_protocol::RequestContext,
        cx: &App,
    ) -> Result<knot_protocol::WindowTarget, handlers::AccessError> {
        use handlers::AccessError;
        use knot_protocol::WindowTarget;
        let window = if let Some(invocation) = request.invocation {
            let root = self
                .commands
                .root_of(invocation)
                .ok_or(AccessError::InvalidTarget)?;
            self.command_targets
                .get(&root)
                .ok_or(AccessError::InvalidTarget)?
                .window
                .entity_id()
        } else {
            product::active_window(cx)
                .ok_or(AccessError::ContextUnavailable)?
                .entity_id()
        };
        Ok(WindowTarget {
            window: product::window_id(window),
        })
    }

    /// Wait for the command tree `invocation` belongs to to settle; `None`
    /// when it already has.
    pub(crate) fn watch_command_settle(
        &mut self,
        invocation: CommandInvocationId,
    ) -> Option<tokio::sync::oneshot::Receiver<knot_protocol::CommandOutcome>> {
        self.commands.watch_root_settle(invocation)
    }

    #[cfg(test)]
    pub(crate) fn cancel_active_test_commands(&mut self, cx: &mut Context<Self>) {
        for invocation in self.command_targets.keys().copied().collect::<Vec<_>>() {
            self.commands.cancel(invocation);
        }
        self.drain_command_events(cx);
    }

    fn document_info(
        &mut self,
        id: crate::app::documents::DocumentId,
        cx: &mut Context<Self>,
    ) -> Result<knot_protocol::DocumentInfo, handlers::OpenError> {
        use crate::app::documents::ApplicationDocuments;
        let documents = cx.global::<ApplicationDocuments>().0.clone();
        let model = documents
            .read(cx)
            .get(id)
            .ok_or(handlers::OpenError::BufferClosed)?
            .model()
            .clone();
        let buffer = self.track_buffer(&model, cx);
        let document = documents
            .read(cx)
            .get(id)
            .ok_or(handlers::OpenError::BufferClosed)?;
        Ok(application_document_info(document, buffer, cx))
    }

    fn document_presentation(
        &mut self,
        id: crate::app::documents::DocumentId,
        target: knot_protocol::PresentationTarget,
        cx: &mut Context<Self>,
    ) -> Result<knot_protocol::DocumentPresentation, handlers::OpenError> {
        let document = self.document_info(id, cx)?;
        let presentation = self
            .presentation_info(&target, cx)
            .ok_or(handlers::OpenError::BufferClosed)?;
        Ok(knot_protocol::DocumentPresentation {
            presentation,
            document,
        })
    }

    pub(crate) fn register_view(
        &mut self,
        request: &knot_protocol::RequestContext,
        arguments: handlers::TreeArguments,
        cx: &mut Context<Self>,
    ) -> Result<
        knot_protocol::TreeProviderRegistrationId,
        crate::app::extensions::semantics::SemanticError,
    > {
        let id = arguments.id.clone();
        let title = arguments.title.clone();
        let tool_window = !arguments.empty_center;
        let registration = self
            .semantics
            .register_tree_provider(request, arguments, cx)?;
        {
            let catalog = self.commands.catalog();
            let mut catalog = catalog.borrow_mut();
            catalog.declare_view_kind(&id);
        }
        if tool_window {
            let catalog = self.commands.catalog();
            let mut catalog = catalog.borrow_mut();
            let _ = catalog.register_native(
                crate::app::commands::dispatch::tool_toggle_command(&id).into(),
                crate::app::commands::catalog::CommandMetadata {
                    title: format!("Toggle {title}"),
                    description: Some(format!("Show and focus {title}, or hide it when focused.")),
                    palette: true,
                    keywords: Vec::new(),
                    icon: None,
                    when: Default::default(),
                    opens: false,
                },
            );
        }
        if cx.has_global::<crate::app::commands::keymaps::ApplicationKeymaps>() {
            let _ = cx
                .global_mut::<crate::app::commands::keymaps::ApplicationKeymaps>()
                .0
                .declare_extension_kind(&id);
        }
        cx.notify();
        Ok(registration)
    }

    pub(crate) fn unregister_view(
        &mut self,
        request: &knot_protocol::RequestContext,
        arguments: handlers::TreeRegistrationArguments,
        cx: &mut Context<Self>,
    ) -> Result<(), crate::app::extensions::semantics::SemanticError> {
        let id = self.semantics.owned_kind(arguments.registration, request)?;
        self.semantics
            .unregister_tree_provider(request, arguments, cx)?;
        self.remove_view_kind(&id, cx);
        cx.notify();
        Ok(())
    }

    fn remove_view_kind(&mut self, id: &str, cx: &mut App) {
        {
            let catalog = self.commands.catalog();
            let mut catalog = catalog.borrow_mut();
            catalog.remove_view_kind(id);
            catalog.unregister_native(&crate::app::commands::dispatch::tool_toggle_command(id));
        }
        if cx.has_global::<crate::app::commands::keymaps::ApplicationKeymaps>()
            && cx
                .global_mut::<crate::app::commands::keymaps::ApplicationKeymaps>()
                .0
                .remove_extension_kind(id)
        {
            crate::app::commands::keymaps::rebuild(cx);
        }
    }

    fn transient_session(
        &self,
        request: &knot_protocol::RequestContext,
        explicit: Option<&str>,
        cx: &App,
    ) -> Result<Entity<KnotWindow>, handlers::AccessError> {
        let window = match (explicit, request.invocation) {
            (Some(window), _) => window.to_owned(),
            // An explicit target or an admitted command capture is required;
            // activation and context-free callbacks cannot borrow active focus.
            (None, Some(_)) => self.operation_window(request, cx)?.window,
            (None, None) => return Err(handlers::AccessError::ContextUnavailable),
        };
        product::find_window(&window, cx).ok_or(handlers::AccessError::InvalidTarget)
    }

    /// Run one transient interaction install against the resolved window.
    fn with_transient_window<R>(
        &self,
        request: &knot_protocol::RequestContext,
        explicit: Option<&str>,
        access: impl FnOnce(
            &mut KnotWindow,
            &mut Context<KnotWindow>,
        ) -> Result<R, handlers::TransientError>,
        cx: &mut Context<Self>,
    ) -> Result<R, handlers::TransientError> {
        let window = self.transient_session(request, explicit, cx)?;
        window.update(cx, |window, cx| access(window, cx))
    }

    /// Start an inline edit in the tree view `arguments.registration`
    /// contributes to the resolved window.
    pub(crate) fn begin_tree_edit(
        &mut self,
        request: &knot_protocol::RequestContext,
        arguments: handlers::TreeEditArguments,
        cx: &mut Context<Self>,
    ) -> Result<
        (
            crate::app::tree_view::EditSession,
            gpui::WeakEntity<crate::app::tree_view::TreeView>,
        ),
        handlers::TreeEditError,
    > {
        use handlers::{AccessError, TreeEditError};
        use knot_model::tree::EditTarget;
        if !self
            .lifecycles
            .contains(&ExtensionKey::new(request.extension, request.lifecycle))
        {
            return Err(AccessError::Cancelled.into());
        }
        let handlers::TreeEditArguments {
            registration,
            new_row,
            id,
            value,
            selection,
            icon,
            session,
            window,
        } = arguments;
        let kind = self.semantics.owned_kind(registration, request)?;
        let knot_window = self.transient_session(request, window.as_deref(), cx)?;
        let (tree, handle) = knot_window
            .read(cx)
            .contributed_tree(&kind)
            .ok_or(crate::app::extensions::semantics::SemanticError::ViewNotFound)?;
        let selection =
            selection.and_then(|range| knot_model::matching::byte_ranges(&value, &[range]).pop());
        let target = if new_row {
            EditTarget::New { parent: id, icon }
        } else {
            EditTarget::Label(id)
        };
        let weak = tree.downgrade();
        let session = handle
            .update(cx, |_, window, cx| {
                tree.update(cx, |tree, cx| {
                    tree.begin_edit(target, value, selection, session.is_some(), window, cx)
                })
            })
            .map_err(|_| AccessError::InvalidTarget)?
            .ok_or(TreeEditError::ItemNotFound)?;
        // The command that started the edit waits for it, so the keys typed
        // meanwhile belong to the field.
        knot_window.update(cx, |knot_window, cx| knot_window.release_key_hold_now(cx));
        Ok((session, weak))
    }

    /// Settle any live transient interaction owned by the given extension
    /// lifetime, optionally narrowed to one command invocation.
    fn cancel_transients(
        &self,
        extension: ExtensionId,
        lifecycle: ExtensionLifecycleId,
        invocation: Option<CommandInvocationId>,
        cx: &mut App,
    ) {
        let owner = TransientOwner {
            extension,
            lifecycle,
            invocation,
            root: None,
        };
        for window in product::windows(cx) {
            window.update(cx, |window, cx| window.cancel_transient(owner, cx));
        }
    }

    /// Show, hide, or focus a live registration in all windows or in
    /// one explicit window. Programmatic presentation never publishes defaults.
    pub(crate) fn set_view_badge(
        &mut self,
        request: &knot_protocol::RequestContext,
        arguments: handlers::ViewBadgeArguments,
        cx: &mut Context<Self>,
    ) -> Result<(), crate::app::extensions::semantics::SemanticError> {
        let id = self
            .semantics
            .set_view_badge(request, arguments.registration, arguments.badge)?;
        for window in product::windows(cx) {
            window.update(cx, |window, cx| {
                window.set_contributed_view_badge(&id, arguments.badge, cx)
            });
        }
        Ok(())
    }

    pub(crate) fn present_view(
        &mut self,
        request: &knot_protocol::RequestContext,
        registration: knot_protocol::TreeProviderRegistrationId,
        window: Option<&str>,
        action: crate::app::extensions::semantics::ViewPresentation,
        member: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Result<(), crate::app::extensions::semantics::SemanticError> {
        use handlers::AccessError;
        if !self
            .lifecycles
            .contains(&ExtensionKey::new(request.extension, request.lifecycle))
        {
            return Err(AccessError::Cancelled.into());
        }
        let id = self.semantics.owned_kind(registration, request)?;
        let windows = match window {
            Some(window) => {
                vec![product::find_window(window, cx).ok_or(AccessError::InvalidTarget)?]
            }
            None => product::windows(cx),
        };
        for window in windows {
            window.update(cx, |window, cx| match action {
                crate::app::extensions::semantics::ViewPresentation::Show => {
                    window.set_contributed_view_visible(&id, true, cx);
                }
                crate::app::extensions::semantics::ViewPresentation::Hide => {
                    window.set_contributed_view_visible(&id, false, cx);
                }
                crate::app::extensions::semantics::ViewPresentation::Focus => {
                    window.focus_contributed_view(&id, member, cx);
                }
                crate::app::extensions::semantics::ViewPresentation::Toggle => {
                    window.toggle_tool(&id, cx);
                }
            });
        }
        // A command-invoked presentation change is an explicit user arrangement,
        // so it becomes the fresh-window default. Activation and callbacks never
        // publish.
        if request.invocation.is_some() {
            self.publish_command_layout(request, cx);
        }
        Ok(())
    }

    /// Publish the invoking window's arrangement after a command-invoked show,
    /// hide, or focus.
    fn publish_command_layout(
        &self,
        request: &knot_protocol::RequestContext,
        cx: &mut Context<Self>,
    ) {
        let Ok(target) = self.operation_window(request, cx) else {
            return;
        };
        let Some(window) = product::find_window(&target.window, cx) else {
            return;
        };
        window.update(cx, |window, cx| window.publish_tool_layout(cx));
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
mod tests {
    use super::*;
    use crate::test_support::settle;
    use gpui::TestAppContext;

    #[gpui::test]
    fn application_context_failures_have_distinct_results(cx: &mut TestAppContext) {
        use knot_protocol::{RequestContext, RequestId};
        cx.update(|cx| {
            let commands = cx.new(crate::app::commands::dispatch::ProductCommandDispatcher::new);
            cx.set_global(ApplicationProductCommands(commands));
            let host = install(cx);
            let key = ExtensionKey::new(ExtensionId::new(701), ExtensionLifecycleId::new(1));
            host.update(cx, |host, cx| {
                host.load(key, ExtensionConfig::default()).unwrap();
                let request = RequestContext {
                    extension: key.extension,
                    lifecycle: key.lifecycle,
                    id: RequestId::new(1),
                    invocation: None,
                };
                assert_eq!(
                    host.contextual_buffer(&request, None, cx),
                    Err(handlers::AccessError::ContextUnavailable)
                );
                assert_eq!(
                    host.contextual_buffer(&request, Some(CommandInvocationId::new(1)), cx),
                    Err(handlers::AccessError::InvalidTarget)
                );
            });
        });
    }

    #[test]
    fn installed_graph_admission_checks_constructed_manifest_versions() {
        let mut manifest: crate::app::extensions::package::Manifest = serde_json::from_str(
            r#"{"name":"@example/tools","apiVersion":1,"version":"1.0.0","main":"main.js"}"#,
        )
        .unwrap();
        for version in [0, 2] {
            manifest.api_version = version;
            let package = InstalledPackage {
                directory: PathBuf::from("/fixtures/tools"),
                origin: crate::app::extensions::package::PackageOrigin::Installed,
                manifest: manifest.clone(),
                sources: BTreeMap::new(),
                contributions: Default::default(),
                assets: Default::default(),
            };
            let cause = graph_for_package(&package, &BTreeMap::new()).unwrap_err();
            assert!(
                cause.contains("apiVersion")
                    && cause.contains("expected")
                    && cause.contains(&format!("declared {version}")),
                "{cause}"
            );
        }
    }

    #[gpui::test]
    fn nested_view_result_rejects_a_detached_captured_target(cx: &mut TestAppContext) {
        use knot_protocol::{CommandOutcome, CommandRegistrationId};

        cx.update(|cx| {
            let commands = cx.new(crate::app::commands::dispatch::ProductCommandDispatcher::new);
            cx.set_global(ApplicationProductCommands(commands));
            let host = install(cx);
            let root = CommandInvocationId::new(1);
            let child = CommandInvocationId::new(2);
            host.update(cx, |host, cx| {
                host.view_command_handlers.insert(
                    child,
                    (
                        CommandTarget {
                            registration: CommandRegistrationId::new(1),
                            extension: ExtensionId::new(1),
                            lifecycle: ExtensionLifecycleId::new(1),
                        },
                        "copy".into(),
                    ),
                );
                assert_eq!(
                    host.validate_view_command_outcome(child, root, CommandOutcome::Completed, cx),
                    CommandOutcome::InvalidTarget
                );
            });
        });
    }

    #[gpui::test]
    fn product_owns_one_bounded_pool(cx: &mut TestAppContext) {
        let pool = cx.update(|cx| {
            let commands = cx.new(crate::app::commands::dispatch::ProductCommandDispatcher::new);
            cx.set_global(ApplicationProductCommands(commands));
            install(cx);

            let host = cx.global::<ApplicationExtensionHost>()._host.clone();
            let diagnostics = host.read(cx).pool.diagnostics();
            assert!(diagnostics.worker_count > 0);
            assert!(diagnostics.extensions.is_empty());
            let pool = Arc::downgrade(&host.read(cx).pool);

            drop(host);
            drop(cx.remove_global::<ApplicationExtensionHost>());
            pool
        });
        settle(cx);
        assert!(pool.upgrade().is_none());
    }

    #[gpui::test]
    fn product_host_owns_reload_identity_and_foreground_teardown(cx: &mut TestAppContext) {
        use knot_protocol::{ExtensionId, ExtensionLifecycleId};

        cx.update(|cx| {
            let commands = cx.new(crate::app::commands::dispatch::ProductCommandDispatcher::new);
            cx.set_global(ApplicationProductCommands(commands));
            install(cx);

            let host = cx.global::<ApplicationExtensionHost>()._host.clone();
            let first = ExtensionKey::new(ExtensionId::new(7), ExtensionLifecycleId::new(1));
            let neighbor = ExtensionKey::new(ExtensionId::new(8), ExtensionLifecycleId::new(1));
            host.update(cx, |host, _| {
                host.load(first, ExtensionConfig::default()).unwrap();
                host.load(neighbor, ExtensionConfig::default()).unwrap();
                assert_eq!(host.lifecycles.len(), 2);
                assert_eq!(
                    host.pool.diagnostics().worker_count,
                    PoolConfig::default_workers().get()
                );
            });

            host.update(cx, |host, cx| {
                host.unload(first, cx).unwrap();
                let replacement = ExtensionKey::new(first.extension, ExtensionLifecycleId::new(2));
                host.load(replacement, ExtensionConfig::default()).unwrap();
                assert!(!host.lifecycles.contains(&first));
                assert!(host.lifecycles.contains(&replacement));
                assert!(host.lifecycles.contains(&neighbor));
            });

            drop(host);
            drop(cx.remove_global::<ApplicationExtensionHost>());
        });
    }

    #[gpui::test]
    fn diagnostic_client_loads_multiple_extensions_through_product_transport(
        cx: &mut TestAppContext,
    ) {
        let host = cx.update(|cx| {
            let commands = cx.new(crate::app::commands::dispatch::ProductCommandDispatcher::new);
            cx.set_global(ApplicationProductCommands(commands));
            let host = install(cx);
            host.update(cx, |host, cx| host.start_test_fixture("integration", cx));
            host
        });

        crate::test_support::wait_until(cx, |cx| {
            cx.update(|cx| {
                let host = host.read(cx);
                host.completion_providers().len() == 2
                    && host.semantics.has_definition("@fixture/primary.outline")
            })
        });
        cx.update(|cx| {
            let host = host.read(cx);
            assert_eq!(host.lifecycles.len(), 2);
            assert_eq!(host.completion_providers().len(), 2);
            let definitions = host.semantics.definitions();
            assert_eq!(definitions.len(), 1);
            assert_eq!(definitions[0].id, "@fixture/primary.outline");
            let definitions = host
                .commands
                .definitions()
                .map(|definition| definition.name.to_string())
                .collect::<Vec<_>>();
            assert!(definitions.contains(&"knot.fixture.primary".to_owned()));
            assert!(definitions.contains(&"knot.fixture.secondary".to_owned()));
        });
        cx.update(|cx| {
            let first = ExtensionKey::new(ExtensionId::new(1), ExtensionLifecycleId::new(1));
            let second = ExtensionKey::new(ExtensionId::new(2), ExtensionLifecycleId::new(1));
            host.update(cx, |host, cx| {
                host.unload(first, cx).unwrap();
                host.unload(second, cx).unwrap();
                assert!(host.completion_providers().is_empty());
                assert!(host.semantics.definitions().is_empty());
                assert!(
                    !host.commands.definitions().any(|definition| {
                        definition.name.as_ref().starts_with("knot.fixture.")
                    })
                );
            });
            drop(cx.remove_global::<ApplicationExtensionHost>());
        });
        drop(host);
        settle(cx);
    }

    #[test]
    fn failed_entry_rolls_back_the_existing_host_lifecycle() {
        use crate::app::extensions::package::{Manifest, PackageOrigin};
        use knot_host::{
            lifecycle::ExtensionState,
            pool::{ExtensionExit, ExtensionPool},
        };

        let (pool, mut inbox) = ExtensionPool::new(PoolConfig::single_worker());
        let key = ExtensionKey::new(ExtensionId::new(1), ExtensionLifecycleId::new(1));
        let plan = DependencyPlan::new(crate::app::extensions::package::DiscoveryReport {
            packages: vec![InstalledPackage {
                directory: PathBuf::from("@test/a"),
                origin: PackageOrigin::Installed,
                manifest: Manifest {
                    api_version: 1,
                    name: "@test/a".into(),
                    version: "1.0.0".into(),
                    main: Some("main.js".into()),
                    contract: None,
                    requires: Vec::new(),
                    optional: Vec::new(),
                    entitlements: Vec::new(),
                    contributes: Default::default(),
                    display_name: None,
                    description: None,
                    author: None,
                    website: None,
                    license: None,
                },
                sources: BTreeMap::new(),
                contributions: Default::default(),
                assets: Default::default(),
            }],
            diagnostics: Vec::new(),
        });
        let graph = ModuleGraph::new(
            "file:///extensions/%40test/a/",
            "main.js",
            BTreeMap::from([(
                "main.js".into(),
                Arc::from("throw new Error('startup failed');"),
            )]),
        )
        .unwrap();
        let owner = pool.clone();
        let report = pollster::block_on(plan.execute(move |_| {
            let runner = owner.clone();
            let rollback = owner.clone();
            let graph = graph.clone();
            StartupAttempt::new(
                async move {
                    runner
                        .load_package(key, ExtensionConfig::default(), graph)
                        .map_err(|error| error.to_string())?
                        .await
                        .map_err(|error| error.to_string())?;
                    Ok(())
                },
                move || {
                    let _ = rollback.unload(key);
                },
            )
        }));
        assert!(
            matches!(&report.entries[0].result, LoadResult::Failed(cause) if cause.contains("startup failed"))
        );
        assert!(
            matches!(pollster::block_on(inbox.receive()), Some(ExtensionEvent::LifecycleEnded {
            key: ended,
            reason: ExtensionExit::Unloaded,
        }) if ended == key)
        );
        assert_eq!(
            pool.diagnostics().extensions[0].state,
            ExtensionState::Stopping
        );
        assert!(pool.unload(key).is_err());
    }
}

#[cfg(test)]
mod extension_buffer_tests;
#[cfg(test)]
mod startup_report_tests;
#[cfg(test)]
mod storage_tests;
#[cfg(test)]
mod web_view_tests;
