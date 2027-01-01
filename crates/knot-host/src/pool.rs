//! Product-facing ownership and controls for the pooled extension host.

use std::sync::Arc;

use super::{
    engine::{self, EngineEvent, LifecycleEnd, RuntimePool},
    module_graph::{ConfigPhase, ModuleGraph, PackageDependency},
    scheduler::PoolConfig,
};
use knot_protocol::{
    BufferChange, BufferHandle, BufferSubscriptionId, CommandInvocation, CommandInvocationId,
    ExtensionKey, HostRequest, HostResponse, TreeChildrenRequest,
};

pub use super::engine::{
    HeapUsage as ExtensionHeapUsage, RuntimeCommandExecution as ExtensionCommandExecution,
    RuntimeError, RuntimeExecution as ExtensionExecution, RuntimePoolError as ExtensionPoolError,
    RuntimeProviderExecution as ExtensionProviderExecution,
    RuntimeResponseError as ExtensionResponseError, validate_requested_operations,
};

/// Check syntax and static imports without evaluating user code. The caller
/// supplies an immutable graph and runs this away from the foreground thread.
pub fn validate_module_graph_entry(graph: &ModuleGraph, entry: &str) -> Result<(), RuntimeError> {
    engine::initialize(engine::protected_platform);
    engine::validate_module_graph_entry(graph, entry)
}

/// Configuration for one persistent extension isolate.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ExtensionConfig(engine::IsolateConfig);

impl ExtensionConfig {
    /// Names the extension by its id in its console output, and by both
    /// names in logged failures.
    pub fn named(name: &str, display_name: &str) -> Self {
        Self(engine::IsolateConfig::named(name, display_name))
    }

    #[cfg(test)]
    pub const fn with_heap_limit(heap_limit_bytes: usize) -> Self {
        Self(engine::IsolateConfig::with_heap_limit(heap_limit_bytes))
    }
}

/// Why one admitted extension lifetime ended.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ExtensionExit {
    StartupFailed,
    Unloaded,
    Failed(super::lifecycle::Failure),
    Shutdown,
}

/// Event emitted by the pool for foreground processing.
#[derive(Clone, Debug)]
pub enum ExtensionEvent {
    Request(HostRequest),
    LifecycleEnded {
        key: ExtensionKey,
        reason: ExtensionExit,
    },
}

/// Unique, awaitable event stream for the application foreground.
pub struct ExtensionEventInbox(engine::EngineEventInbox);

impl ExtensionEventInbox {
    pub async fn receive(&mut self) -> Option<ExtensionEvent> {
        self.0.receive().await.map(|event| match event {
            EngineEvent::Request(request) => ExtensionEvent::Request(request),
            EngineEvent::LifecycleEnded { key, reason } => ExtensionEvent::LifecycleEnded {
                key,
                reason: match reason {
                    LifecycleEnd::StartupFailed => ExtensionExit::StartupFailed,
                    LifecycleEnd::Unloaded => ExtensionExit::Unloaded,
                    LifecycleEnd::Failed(failure) => ExtensionExit::Failed(failure),
                    LifecycleEnd::Shutdown => ExtensionExit::Shutdown,
                },
            },
        })
    }

    #[cfg(test)]
    fn receive_timeout(&mut self, timeout: std::time::Duration) -> Option<ExtensionEvent> {
        self.0.receive_timeout(timeout).map(|event| match event {
            EngineEvent::Request(request) => ExtensionEvent::Request(request),
            EngineEvent::LifecycleEnded { key, reason } => ExtensionEvent::LifecycleEnded {
                key,
                reason: match reason {
                    LifecycleEnd::StartupFailed => ExtensionExit::StartupFailed,
                    LifecycleEnd::Unloaded => ExtensionExit::Unloaded,
                    LifecycleEnd::Failed(failure) => ExtensionExit::Failed(failure),
                    LifecycleEnd::Shutdown => ExtensionExit::Shutdown,
                },
            },
        })
    }
}

/// One application-owned bounded worker pool.
pub struct ExtensionPool {
    engine: RuntimePool,
}

impl ExtensionPool {
    pub fn new(config: PoolConfig) -> (Arc<Self>, ExtensionEventInbox) {
        engine::initialize(engine::protected_platform);
        Self::over(RuntimePool::new(config, |_| {}))
    }

    fn over(engine: RuntimePool) -> (Arc<Self>, ExtensionEventInbox) {
        let inbox = engine
            .take_event_inbox()
            .expect("a new extension pool owns its event inbox");
        (Arc::new(Self { engine }), ExtensionEventInbox(inbox))
    }

    #[cfg(test)]
    pub fn load(
        &self,
        key: ExtensionKey,
        config: ExtensionConfig,
    ) -> Result<(), ExtensionPoolError> {
        self.engine.load(key, config.0)
    }

    #[cfg(test)]
    pub fn execute_fixture_module(
        &self,
        key: ExtensionKey,
        specifier: impl Into<Arc<str>>,
        source: impl Into<Arc<str>>,
    ) -> Result<ExtensionExecution, ExtensionPoolError> {
        self.engine.execute_fixture_module(key, specifier, source)
    }

    pub fn load_package(
        &self,
        key: ExtensionKey,
        config: ExtensionConfig,
        graph: ModuleGraph,
    ) -> Result<ExtensionExecution, ExtensionPoolError> {
        self.engine.load_package(key, config.0, graph)
    }

    pub fn load_personal_config(
        &self,
        key: ExtensionKey,
        config: ExtensionConfig,
        graph: ModuleGraph,
    ) -> Result<(), ExtensionPoolError> {
        self.engine.load_personal_config(key, config.0, graph)
    }

    pub fn add_personal_config_dependencies(
        &self,
        key: ExtensionKey,
        packages: Vec<PackageDependency>,
    ) -> Result<(), ExtensionPoolError> {
        self.engine.add_personal_config_dependencies(key, packages)
    }

    pub fn evaluate_personal_config_phase(
        &self,
        key: ExtensionKey,
        phase: ConfigPhase,
    ) -> Result<ExtensionExecution, ExtensionPoolError> {
        self.engine.evaluate_personal_config_phase(key, phase)
    }

    pub fn invoke_command(
        &self,
        key: ExtensionKey,
        invocation: CommandInvocation,
        active_buffer: Option<BufferHandle>,
    ) -> Result<ExtensionCommandExecution, ExtensionPoolError> {
        self.engine.invoke_command(key, invocation, active_buffer)
    }

    pub fn request_tree_children(
        &self,
        key: ExtensionKey,
        request: TreeChildrenRequest,
    ) -> Result<ExtensionProviderExecution<knot_protocol::TreeChildrenResponse>, ExtensionPoolError>
    {
        self.engine.request_tree_children(key, request)
    }

    pub fn call_provider(
        &self,
        key: ExtensionKey,
        request: knot_protocol::ProviderCallRequest,
    ) -> Result<ExtensionProviderExecution<knot_protocol::ProviderCallResponse>, ExtensionPoolError>
    {
        self.engine.call_provider(key, request)
    }

    pub fn call_surface(
        &self,
        key: ExtensionKey,
        request: knot_protocol::SurfaceCallbackRequest,
    ) -> Result<ExtensionProviderExecution<knot_protocol::ProviderCallResponse>, ExtensionPoolError>
    {
        self.engine.call_surface(key, request)
    }

    pub fn cancel_command(
        &self,
        key: ExtensionKey,
        invocation: CommandInvocationId,
    ) -> Result<(), ExtensionPoolError> {
        self.engine.cancel_command(key, invocation)
    }

    pub fn respond(&self, response: HostResponse) -> Result<(), ExtensionResponseError> {
        self.engine.respond(response)
    }

    pub fn dispatch_application_change(
        &self,
        key: ExtensionKey,
        subscription: knot_protocol::WorkbenchSubscriptionId,
        event: knot_protocol::ApplicationEvent,
    ) -> Result<(), ExtensionPoolError> {
        self.engine
            .dispatch_application_change(key, subscription, event)
    }

    pub fn dispatch_setting_change(
        &self,
        key: ExtensionKey,
        subscription: knot_protocol::SettingsSubscriptionId,
        setting: String,
    ) -> Result<(), ExtensionPoolError> {
        self.engine
            .dispatch_setting_change(key, subscription, setting)
    }

    pub fn dispatch_watch_change(
        &self,
        key: ExtensionKey,
        subscription: knot_protocol::WatchSubscriptionId,
        uris: Vec<String>,
    ) -> Result<(), ExtensionPoolError> {
        self.engine.dispatch_watch_change(key, subscription, uris)
    }

    pub fn dispatch_symbols_change(
        &self,
        key: ExtensionKey,
        subscription: knot_protocol::SymbolsSubscriptionId,
    ) -> Result<(), ExtensionPoolError> {
        self.engine.dispatch_symbols_change(key, subscription)
    }

    pub fn dispatch_editor_event(
        &self,
        key: ExtensionKey,
        handle: u64,
        event: knot_protocol::EditorEvent,
    ) -> Result<(), ExtensionPoolError> {
        self.engine.dispatch_editor_event(key, handle, event)
    }

    pub fn dispatch_buffer_change(
        &self,
        key: ExtensionKey,
        subscription: BufferSubscriptionId,
        change: BufferChange,
    ) -> Result<(), ExtensionPoolError> {
        self.engine
            .dispatch_buffer_change(key, subscription, change)
    }

    /// Heap statistics of every live lifecycle, read between turns; `None`
    /// for one running a turn.
    pub fn heap_usage(&self) -> Vec<(ExtensionKey, Option<ExtensionHeapUsage>)> {
        self.engine.heap_usage()
    }

    #[cfg(test)]
    pub fn diagnostics(&self) -> super::scheduler::SchedulerDiagnostics {
        self.engine.diagnostics()
    }

    /// Whether a new lifecycle of `key`'s extension would be admitted.
    pub fn is_released(&self, key: ExtensionKey) -> bool {
        self.engine.is_released(key)
    }

    pub fn activity(&self) -> super::scheduler::Activity {
        self.engine.activity()
    }

    /// Block until more than `finished` turns have finished, or `timeout`
    /// passes; false on timeout.
    pub fn wait_for_turn(&self, finished: u64, timeout: std::time::Duration) -> bool {
        self.engine.wait_for_turn(finished, timeout)
    }

    #[allow(
        dead_code,
        reason = "per-turn timeouts (D019) issue it; Restart Extension unloads instead"
    )]
    pub fn watchdog(&self, key: ExtensionKey) -> Result<ExtensionWatchdog, ExtensionPoolError> {
        self.engine
            .termination_handle(key)
            .map(|handle| ExtensionWatchdog { handle })
    }

    pub fn unload(&self, key: ExtensionKey) -> Result<(), ExtensionPoolError> {
        self.engine.unload(key)
    }

    #[cfg(test)]
    pub fn shutdown(self) {
        self.engine.shutdown();
    }
}

/// The process's resident memory in bytes, where the platform reports it.
#[cfg(target_os = "macos")]
pub fn process_resident_bytes() -> Option<u64> {
    let mut info = std::mem::MaybeUninit::<libc::proc_taskinfo>::zeroed();
    let size = size_of::<libc::proc_taskinfo>() as libc::c_int;
    // SAFETY: the buffer is a zeroed `proc_taskinfo` of exactly `size` bytes,
    // which is what this flavor writes.
    let written = unsafe {
        libc::proc_pidinfo(
            libc::getpid(),
            libc::PROC_PIDTASKINFO,
            0,
            info.as_mut_ptr().cast(),
            size,
        )
    };
    // SAFETY: a full write initialized the structure.
    (written == size).then(|| unsafe { info.assume_init() }.pti_resident_size)
}

/// The process's resident memory in bytes, where the platform reports it.
#[cfg(target_os = "linux")]
pub fn process_resident_bytes() -> Option<u64> {
    let statm = std::fs::read_to_string("/proc/self/statm").ok()?;
    let pages: u64 = statm.split_whitespace().nth(1)?.parse().ok()?;
    // SAFETY: `sysconf` has no preconditions.
    let page_size = u64::try_from(unsafe { libc::sysconf(libc::_SC_PAGESIZE) }).ok()?;
    Some(pages * page_size)
}

/// The process's resident memory in bytes, where the platform reports it.
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub fn process_resident_bytes() -> Option<u64> {
    None
}

/// Cloneable, non-V8 watchdog for forcefully interrupting one isolate.
#[allow(
    dead_code,
    reason = "per-turn timeouts (D019) issue it; Restart Extension unloads instead"
)]
pub struct ExtensionWatchdog {
    handle: engine::TerminationHandle,
}

#[allow(
    dead_code,
    reason = "per-turn timeouts (D019) issue it; Restart Extension unloads instead"
)]
impl ExtensionWatchdog {
    pub fn terminate(&self) -> bool {
        self.handle.terminate()
    }
}

#[cfg(test)]
mod tests {
    use std::{num::NonZeroUsize, time::Duration};

    use knot_protocol::{ExtensionId, ExtensionLifecycleId};

    use super::*;

    fn key(extension: u64, lifecycle: u64) -> ExtensionKey {
        ExtensionKey::new(
            ExtensionId::new(extension),
            ExtensionLifecycleId::new(lifecycle),
        )
    }

    fn extension_pool(config: PoolConfig) -> (Arc<ExtensionPool>, ExtensionEventInbox) {
        ExtensionPool::over(engine::runtime_pool(config))
    }

    #[test]
    fn pool_owner_exposes_async_events_diagnostics_and_exact_once_unload() {
        let (pool, mut inbox) = extension_pool(PoolConfig::with_manual_timers(
            NonZeroUsize::new(2).unwrap(),
        ));
        let first = key(1, 1);
        let second = key(2, 1);
        pool.load(first, ExtensionConfig::default()).unwrap();
        pool.load(second, ExtensionConfig::default()).unwrap();

        let diagnostics = pool.diagnostics();
        assert_eq!(diagnostics.worker_count, 2);
        assert_eq!(diagnostics.extensions.len(), 2);

        let execution = pool
            .execute_fixture_module(
                first,
                "file:///fixtures/pool-owner.js",
                "globalThis.poolOwnerProbe = 42;",
            )
            .unwrap();
        execution.wait().unwrap();

        pool.unload(first).unwrap();
        assert!(matches!(
            inbox.receive_timeout(Duration::from_secs(1)),
            Some(ExtensionEvent::LifecycleEnded {
                key,
                reason: ExtensionExit::Unloaded,
            }) if key == first
        ));
        assert!(pool.unload(first).is_err());
        assert!(inbox.receive_timeout(Duration::from_millis(20)).is_none());

        pool.unload(second).unwrap();
        assert!(matches!(
            inbox.receive_timeout(Duration::from_secs(1)),
            Some(ExtensionEvent::LifecycleEnded { key, .. }) if key == second
        ));
        let pool = Arc::try_unwrap(pool).unwrap_or_else(|_| panic!("pool owner leaked"));
        pool.shutdown();
    }

    #[test]
    fn heap_usage_reports_live_lifecycles_and_drops_disposed_ones() {
        let (pool, mut inbox) = extension_pool(PoolConfig::single_worker());
        let first = key(1, 1);
        let second = key(2, 1);
        pool.load(first, ExtensionConfig::default()).unwrap();
        pool.load(second, ExtensionConfig::default()).unwrap();
        pool.execute_fixture_module(
            second,
            "file:///fixtures/heap-usage.js",
            "globalThis.retained = new Array(100000).fill(1);",
        )
        .unwrap()
        .wait()
        .unwrap();

        let mut usage = pool.heap_usage();
        usage.sort_by_key(|(key, _)| key.extension.value());
        assert_eq!(
            usage.iter().map(|(key, _)| *key).collect::<Vec<_>>(),
            [first, second]
        );
        let first_usage = usage[0].1.expect("an idle isolate reports statistics");
        let second_usage = usage[1].1.expect("an idle isolate reports statistics");
        assert!(first_usage.used > 0 && first_usage.used <= first_usage.total);
        assert!(second_usage.used > first_usage.used + 400_000);

        pool.unload(first).unwrap();
        assert!(matches!(
            inbox.receive_timeout(Duration::from_secs(1)),
            Some(ExtensionEvent::LifecycleEnded { key, .. }) if key == first
        ));
        assert_eq!(
            pool.heap_usage()
                .iter()
                .map(|(key, _)| *key)
                .collect::<Vec<_>>(),
            [second]
        );
        pool.unload(second).unwrap();
        assert!(pool.heap_usage().is_empty());
    }

    #[test]
    fn process_resident_size_is_reported() {
        if cfg!(any(target_os = "macos", target_os = "linux")) {
            assert!(process_resident_bytes().unwrap() > 1024 * 1024);
        }
    }

    #[test]
    fn watchdog_is_lifecycle_scoped_and_v8_free_to_call() {
        let (pool, _inbox) = extension_pool(PoolConfig::single_worker());
        let runtime = key(1, 1);
        pool.load(runtime, ExtensionConfig::with_heap_limit(32 * 1024 * 1024))
            .unwrap();
        let watchdog = pool.watchdog(runtime).unwrap();
        assert!(watchdog.terminate());
        assert!(!watchdog.terminate());
        drop(watchdog);
        drop(pool);
    }

    #[test]
    fn worker_panic_finalizes_only_the_failed_lifecycle() {
        let failed = key(1, 1);
        let neighbor = key(2, 1);
        let (pool, mut inbox) = ExtensionPool::over(engine::runtime_pool_panicking_in(
            failed,
            PoolConfig::single_worker(),
        ));
        pool.load(failed, ExtensionConfig::default()).unwrap();
        pool.load(neighbor, ExtensionConfig::default()).unwrap();

        let execution = pool
            .execute_fixture_module(failed, "file:///fixtures/panicking.js", "")
            .unwrap();
        assert!(execution.wait().is_err());
        assert!(matches!(
            inbox.receive_timeout(Duration::from_secs(1)),
            Some(ExtensionEvent::LifecycleEnded {
                key,
                reason: ExtensionExit::Failed(_),
            }) if key == failed
        ));
        assert!(pool.watchdog(failed).is_err());

        pool.execute_fixture_module(
            neighbor,
            "file:///fixtures/panic-neighbor.js",
            "globalThis.neighborSurvived = true;",
        )
        .unwrap()
        .wait()
        .unwrap();
        pool.unload(neighbor).unwrap();
    }
}
