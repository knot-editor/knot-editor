//! V8 process initialization and engine-owned isolate state.
//!
//! [`capsule`] runs turns inside one persistent isolate, [`execution`] holds
//! the futures and handles for work submitted to it, [`pool`] owns capsule
//! lifetimes and loading, [`modules`] compiles and resolves module graphs, and
//! [`marshal`] converts between V8 values and the typed host protocol.

use std::{
    collections::{HashMap, HashSet},
    ffi::c_void,
    fmt,
    pin::pin,
    ptr,
    sync::{
        Arc, Once,
        atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering},
    },
    thread::ThreadId,
    time::{Duration, Instant},
};

#[cfg(any(test, feature = "test-support"))]
use parking_lot::Condvar;
use parking_lot::Mutex;

use url::Url;

#[cfg(any(test, feature = "test-support"))]
use std::sync::mpsc;

use super::{
    lifecycle::{Failure, FailureCause},
    module_graph::{ConfigPhase, ModuleGraph, PackageModules},
    scheduler::{
        CompletionOutcome, CompletionReceiver, PoolConfig, RootId, SchedulerError, SchedulerHandle,
        SchedulerPool, Turn, TurnOutcome,
    },
    timers::{TimerDriver, TimerExpiry, TimerTable},
};
use knot_protocol::ExtensionKey;
use knot_protocol::declarations::{HostError, HostFailure, TransportError};
use knot_protocol::{
    ApplicationChange, ApplicationEvent, BufferChange, BufferHandle, BufferSubscriptionId,
    ByteRange, Command, CommandArgumentValue, CommandInvocation, CommandInvocationId,
    CommandOutcome, ContributionChange, ContributionCommand, Decoration, DecorationStyle,
    EditorContribution, EditorEvent, ExtensionId, FontFace, GutterMark, GutterStyle, HostRequest,
    HostResponse, KeybindingMutation, ProviderCallRequest, ProviderCallResponse, ProviderIdentity,
    RequestId, SettingsSubscriptionId, SnapshotText, StyledRange, SurfaceCallbackRequest,
    SymbolsSubscriptionId, TextEdit, TextSnapshot, TextStyle, TreeAction, TreeChildrenPage,
    TreeChildrenRequest, TreeChildrenResponse, TreeCollapsibleState, TreeDecorationColor,
    TreeGroupStyle, TreeItem, TreeItemKind, TreeProviderError, VirtualText, VirtualTextPlacement,
    WatchSubscriptionId, WorkbenchSubscriptionId,
};

static V8_INITIALIZATION: Once = Once::new();
const DEFAULT_HEAP_LIMIT_BYTES: usize = 128 * 1024 * 1024;
const ACTIVE: u8 = 0;
const TERMINATED: u8 = 1;
const HEAP_LIMIT_EXCEEDED: u8 = 2;
pub const DISPOSED: u8 = 3;
/// A turn at least this long has probably left garbage behind, so the worker
/// releases the isolate's memory after it.
const LONG_TURN: Duration = Duration::from_millis(100);
const PRIVATE_BOOTSTRAP_SPECIFIER: &str = "knot:bootstrap";
const PUBLIC_FACADE_SPECIFIER: &str = "knot";
const CONTRACT_SPECIFIER: &str = "knot/contract";
/// The `"knot/contract"` a package's modules import resolves to this prefix
/// followed by the package ID, so its contracts are qualified by the package
/// that defines them.
const OWNED_CONTRACT_PREFIX: &str = "knot/contract#";
const NATIVE_BINDINGS_GLOBAL: &str = "__knotNativeBindings";
// The host's own modules, compiled from `src/js/` by the build script, which
// joins the bootstrap and its modules into one.
const PRIVATE_BOOTSTRAP_SOURCE: &str = include_str!(concat!(env!("OUT_DIR"), "/bootstrap.js"));
const PUBLIC_FACADE_SOURCE: &str = include_str!(concat!(env!("OUT_DIR"), "/host-js/knot.js"));
const CONTRACT_SOURCE: &str = include_str!(concat!(env!("OUT_DIR"), "/host-js/contract.js"));

type ResultSender<T> = tokio::sync::oneshot::Sender<Result<T, RuntimeError>>;
type ResultReceiver<T> = tokio::sync::oneshot::Receiver<Result<T, RuntimeError>>;

/// Initializes V8 before any extension worker thread is created.
pub fn initialize() {
    V8_INITIALIZATION.call_once(|| {
        // With memory protection keys, only threads descending from the one that
        // initializes V8 may run JavaScript. Parallel tests initialize it from
        // whichever test thread comes first, so they opt out of the keys.
        let platform = if cfg!(test) {
            v8::new_unprotected_default_platform(0, false)
        } else {
            v8::new_default_platform(0, false)
        }
        .make_shared();
        v8::V8::initialize_platform(platform);
        v8::V8::initialize();
    });
}

/// Engine configuration for one extension lifetime.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IsolateConfig {
    heap_limit_bytes: usize,
    /// Names the extension in its console output.
    name: Option<Arc<str>>,
    /// Names the extension to the user in logged failures.
    display_name: Option<Arc<str>>,
}

impl IsolateConfig {
    pub const fn with_heap_limit(heap_limit_bytes: usize) -> Self {
        Self {
            heap_limit_bytes,
            name: None,
            display_name: None,
        }
    }

    pub fn named(name: &str, display_name: &str) -> Self {
        Self {
            name: Some(Arc::from(name)),
            display_name: Some(Arc::from(display_name)),
            ..Self::default()
        }
    }
}

impl Default for IsolateConfig {
    fn default() -> Self {
        Self::with_heap_limit(DEFAULT_HEAP_LIMIT_BYTES)
    }
}

/// V8 heap statistics of one isolate, in bytes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HeapUsage {
    pub used: usize,
    pub total: usize,
    pub external: usize,
}

/// Stable, Knot-owned classification of a JavaScript runtime failure.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RuntimeErrorKind {
    Compilation,
    InvalidModuleSpecifier,
    ModuleResolution,
    Exception,
    Rejection,
    Terminated,
    HeapLimitExceeded,
    Cancelled,
    LifecycleFailed,
    Disposed,
    Engine,
}

/// A runtime failure containing no V8-owned values or handles.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RuntimeError {
    kind: RuntimeErrorKind,
    message: Arc<str>,
    source: Option<Arc<str>>,
    line: Option<u32>,
    column: Option<u32>,
    stack: Option<Arc<str>>,
}

impl RuntimeError {
    #[cfg(any(test, feature = "test-support"))]
    pub fn kind(&self) -> RuntimeErrorKind {
        self.kind
    }

    pub fn message(&self) -> &str {
        &self.message
    }

    pub fn source(&self) -> Option<&str> {
        self.source.as_deref()
    }

    pub fn line(&self) -> Option<u32> {
        self.line
    }

    pub fn column(&self) -> Option<u32> {
        self.column
    }

    pub fn stack(&self) -> Option<&str> {
        self.stack.as_deref()
    }

    fn fatal(kind: RuntimeErrorKind, message: impl Into<Arc<str>>) -> Self {
        Self {
            kind,
            message: message.into(),
            source: None,
            line: None,
            column: None,
            stack: None,
        }
    }

    fn disposed() -> Self {
        Self::fatal(RuntimeErrorKind::Disposed, "extension isolate is disposed")
    }

    /// The lifecycle failure this fatal error causes.
    fn failure(&self) -> Failure {
        let cause = match self.kind {
            RuntimeErrorKind::HeapLimitExceeded => FailureCause::OutOfMemory,
            _ => FailureCause::Other,
        };
        Failure::with_cause(cause, self.to_string())
    }

    fn is_fatal(&self) -> bool {
        matches!(
            self.kind,
            RuntimeErrorKind::Terminated
                | RuntimeErrorKind::HeapLimitExceeded
                | RuntimeErrorKind::Disposed
                | RuntimeErrorKind::Engine
        )
    }
}

/// A failure to admit or address a runtime lifecycle.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RuntimePoolError {
    Scheduler(SchedulerError),
    Runtime(RuntimeError),
}

/// A host response that cannot address one live pending request.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RuntimeResponseError {
    Scheduler(SchedulerError),
    WrongExtension,
    UnknownRequest,
}

impl From<SchedulerError> for RuntimeResponseError {
    fn from(error: SchedulerError) -> Self {
        Self::Scheduler(error)
    }
}

impl From<SchedulerError> for RuntimePoolError {
    fn from(error: SchedulerError) -> Self {
        Self::Scheduler(error)
    }
}

impl From<RuntimeError> for RuntimePoolError {
    fn from(error: RuntimeError) -> Self {
        Self::Runtime(error)
    }
}

impl fmt::Display for RuntimeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}", self.message)?;
        if let (Some(source), Some(line), Some(column)) = (&self.source, self.line, self.column) {
            write!(formatter, " ({source}:{line}:{column})")?;
        }
        Ok(())
    }
}

impl std::error::Error for RuntimeError {}

impl fmt::Display for RuntimePoolError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Scheduler(error) => error.fmt(formatter),
            Self::Runtime(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for RuntimePoolError {}

/// Knot-owned result diagnostics for one isolate turn.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExecutionReport {
    pub value: Arc<str>,
    pub worker: ThreadId,
}

#[derive(Clone, Copy, Eq, Hash, PartialEq)]
enum RuntimeCallback {
    ApplicationChange,
    BufferChange,
    SettingChange,
    WatchChange,
    SymbolsChange,
    EditorEvent,
    Timer,
    Command,
    CancelCommand,
    Tree,
    ProviderCall,
    CancelProvider,
    SurfaceCallback,
}

pub struct RuntimeLocalState {
    key: ExtensionKey,
    heap_limit_bytes: usize,
    name: Option<Arc<str>>,
    display_name: Option<Arc<str>>,
    pub status: Arc<AtomicU8>,
    next_request: AtomicU64,
    event_sender: Mutex<Option<tokio::sync::mpsc::UnboundedSender<EngineEvent>>>,
    pub pending: Mutex<HashMap<RequestId, PendingRequest>>,
    /// Unsettled invocations, by root.
    active: Mutex<HashMap<RootId, ActiveExecution>>,
    rejections: Mutex<Vec<RejectionReport>>,
    modules: Mutex<ModuleRegistry>,
    callbacks: Mutex<HashMap<RuntimeCallback, v8::Global<v8::Function>>>,
    buffer_changes: Mutex<BufferChangeQueueState>,
    cancelled_commands: Mutex<HashSet<CommandInvocationId>>,
    /// The label of the task the current turn serves, which a whole-package
    /// failure during the turn names.
    running_task: Mutex<Option<Arc<str>>>,
    #[cfg(any(test, feature = "test-support"))]
    pub command_start_gate: Mutex<Option<Arc<std::sync::Barrier>>>,
    keybinding_mutations: Mutex<Vec<KeybindingMutation>>,
    keybinding_batch_pending: Mutex<Option<RequestId>>,
    deferred_responses: Mutex<Vec<HostResponse>>,
    /// Set once the capsule joins a pool, and dropped at teardown.
    timers: Mutex<Option<TimerTable>>,
    #[cfg(any(test, feature = "test-support"))]
    host_error: Mutex<Option<HostFailure>>,
    #[cfg(any(test, feature = "test-support"))]
    barrier: Mutex<Option<Arc<TestGate>>>,
    #[cfg(any(test, feature = "test-support"))]
    pub entered: Mutex<Option<mpsc::Sender<()>>>,
}

impl RuntimeLocalState {
    /// The package's display name and id, as logged failures name it.
    fn package_label(&self) -> String {
        let name = self.name.as_deref().unwrap_or("unknown");
        match self.display_name.as_deref() {
            Some(display_name) if display_name != name => format!("{display_name} ({name})"),
            _ => name.to_owned(),
        }
    }

    fn new(
        key: ExtensionKey,
        config: &IsolateConfig,
        graph: Option<&ModuleGraph>,
        status: Arc<AtomicU8>,
    ) -> Self {
        Self {
            key,
            heap_limit_bytes: config.heap_limit_bytes,
            name: config.name.clone(),
            display_name: config.display_name.clone(),
            status,
            next_request: AtomicU64::new(1),
            event_sender: Mutex::new(None),
            pending: Mutex::new(HashMap::new()),
            active: Mutex::new(HashMap::new()),
            rejections: Mutex::new(Vec::new()),
            modules: Mutex::new(ModuleRegistry::new(graph)),
            callbacks: Mutex::new(HashMap::new()),
            buffer_changes: Mutex::new(BufferChangeQueueState::default()),
            cancelled_commands: Mutex::new(HashSet::new()),
            running_task: Mutex::new(None),
            #[cfg(any(test, feature = "test-support"))]
            command_start_gate: Mutex::new(None),
            keybinding_mutations: Mutex::new(Vec::new()),
            keybinding_batch_pending: Mutex::new(None),
            deferred_responses: Mutex::new(Vec::new()),
            timers: Mutex::new(None),
            #[cfg(any(test, feature = "test-support"))]
            host_error: Mutex::new(None),
            #[cfg(any(test, feature = "test-support"))]
            barrier: Mutex::new(None),
            #[cfg(any(test, feature = "test-support"))]
            entered: Mutex::new(None),
        }
    }

    /// Record that the current turn serves the task `label`.
    fn run_task(&self, label: impl Into<Arc<str>>) {
        *self.running_task.lock() = Some(label.into());
    }

    pub(super) fn status_error(&self) -> RuntimeError {
        match self.status.load(Ordering::Acquire) {
            HEAP_LIMIT_EXCEEDED => RuntimeError::fatal(
                RuntimeErrorKind::HeapLimitExceeded,
                format!(
                    "extension exceeded its JavaScript heap limit of {} MiB",
                    self.heap_limit_bytes / (1024 * 1024)
                ),
            ),
            TERMINATED => RuntimeError::fatal(
                RuntimeErrorKind::Terminated,
                "extension JavaScript execution was terminated",
            ),
            ACTIVE => {
                RuntimeError::fatal(RuntimeErrorKind::Engine, "V8 boundary allocation failed")
            }
            _ => RuntimeError::disposed(),
        }
    }

    fn callback<'s>(
        &self,
        scope: &mut v8::PinScope<'s, '_>,
        callback: RuntimeCallback,
    ) -> Option<v8::Local<'s, v8::Function>> {
        self.callbacks
            .lock()
            .get(&callback)
            .map(|function| v8::Local::new(scope, function))
    }

    fn buffer_change_enqueued(&self) {
        let mut state = self.buffer_changes.lock();
        state.queued += 1;
        state.metrics.max_depth = state.metrics.max_depth.max(state.queued);
    }

    fn buffer_change_discarded(&self) {
        let mut state = self.buffer_changes.lock();
        state.queued = state.queued.saturating_sub(1);
    }

    fn buffer_change_started(&self, enqueued_at: Instant) {
        let mut state = self.buffer_changes.lock();
        state.queued = state.queued.saturating_sub(1);
        state.metrics.max_enqueue_to_start_lag = state
            .metrics
            .max_enqueue_to_start_lag
            .max(enqueued_at.elapsed());
    }

    #[cfg(any(test, feature = "test-support"))]
    fn buffer_change_queue_metrics(&self) -> BufferChangeQueueMetrics {
        self.buffer_changes.lock().metrics
    }
}

pub struct PendingRequest {
    /// The invocation whose continuation issued the request, if any.
    root: Option<RootId>,
    invocation: Option<CommandInvocationId>,
    operation: &'static str,
    resolver: Option<v8::Global<v8::PromiseResolver>>,
    response_queued: bool,
    provider_mutation: Option<ProviderIdentity>,
}

struct ActiveExecution {
    promise: v8::Global<v8::Promise>,
    source: Arc<str>,
    /// What the invocation serves, for logged failures.
    label: Arc<str>,
    completion: ActiveCompletion,
    /// The command this invocation runs, for cancellation.
    command: Option<CommandInvocationId>,
    /// An unhandled rejection seen while the invocation ran; it fails the
    /// invocation when its promise fulfills.
    rejection: Option<RuntimeError>,
}

impl ActiveExecution {
    fn new(
        promise: v8::Global<v8::Promise>,
        source: Arc<str>,
        label: Arc<str>,
        completion: ActiveCompletion,
    ) -> Self {
        Self {
            promise,
            source,
            label,
            completion,
            command: None,
            rejection: None,
        }
    }
}

enum ActiveCompletion {
    Report(ResultSender<ExecutionReport>),
    Command(ResultSender<CommandOutcome>),
    Tree {
        request: TreeChildrenRequest,
        result: ResultSender<TreeChildrenResponse>,
        completed: Arc<AtomicBool>,
    },
    Call {
        result: ResultSender<ProviderCallResponse>,
        completed: Arc<AtomicBool>,
    },
    Detached,
}

/// Observed buffer-change callback pressure for one extension lifetime.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct BufferChangeQueueMetrics {
    pub max_depth: usize,
    pub max_enqueue_to_start_lag: Duration,
}

#[derive(Default)]
struct BufferChangeQueueState {
    metrics: BufferChangeQueueMetrics,
    queued: usize,
}

enum RootEvaluation {
    #[cfg(any(test, feature = "test-support"))]
    Script {
        source: Arc<str>,
    },
    Module {
        source: Option<Arc<str>>,
    },
}

enum ProviderCall {
    Tree {
        request: TreeChildrenRequest,
        result: ResultSender<TreeChildrenResponse>,
        cancelled: Arc<AtomicBool>,
        completed: Arc<AtomicBool>,
    },
    Call {
        request: ProviderCallRequest,
        result: ResultSender<ProviderCallResponse>,
        cancelled: Arc<AtomicBool>,
        completed: Arc<AtomicBool>,
    },
    Surface {
        request: SurfaceCallbackRequest,
        result: ResultSender<ProviderCallResponse>,
        cancelled: Arc<AtomicBool>,
        completed: Arc<AtomicBool>,
    },
}

impl ProviderCall {
    /// What the call serves, for logged failures.
    fn label(&self) -> Arc<str> {
        match self {
            Self::Tree { request, .. } => {
                format!("tree provider {}", request.registration.value()).into()
            }
            Self::Call { request, .. } => format!(
                "provider {} {}",
                request.registration.value(),
                request.method
            )
            .into(),
            Self::Surface { request, .. } => format!("surface callback {}", request.session).into(),
        }
    }

    fn cancelled(&self) -> bool {
        match self {
            Self::Tree { cancelled, .. }
            | Self::Call { cancelled, .. }
            | Self::Surface { cancelled, .. } => cancelled.load(Ordering::Acquire),
        }
    }

    fn complete_with_error(self, error: RuntimeError) {
        match self {
            Self::Tree {
                result, completed, ..
            } => {
                completed.store(true, Ordering::Release);
                let _ = result.send(Err(error));
            }
            Self::Call {
                result, completed, ..
            }
            | Self::Surface {
                result, completed, ..
            } => {
                completed.store(true, Ordering::Release);
                let _ = result.send(Err(error));
            }
        }
    }

    fn into_active_completion(self) -> ActiveCompletion {
        match self {
            Self::Tree {
                request,
                result,
                completed,
                ..
            } => ActiveCompletion::Tree {
                request,
                result,
                completed,
            },
            Self::Call {
                result, completed, ..
            }
            | Self::Surface {
                result, completed, ..
            } => ActiveCompletion::Call { result, completed },
        }
    }
}

struct ModuleRegistry {
    sources: HashMap<String, Arc<str>>,
    modules: Vec<CompiledModule>,
    resolutions: Vec<ModuleResolution>,
    package_root: Option<Arc<str>>,
    entries: HashMap<String, Arc<str>>,
    package: Option<PackageModules>,
    dependencies: Vec<PackageModules>,
    contractless: Vec<Arc<str>>,
    optional: Vec<Arc<str>>,
    absent: Vec<Arc<str>>,
    /// Only checking syntax and imports: a package import names a module that
    /// is not known yet, so it resolves to an empty stand-in.
    validating: bool,
}

impl ModuleRegistry {
    fn new(graph: Option<&ModuleGraph>) -> Self {
        let mut sources = HashMap::from([
            (
                PRIVATE_BOOTSTRAP_SPECIFIER.to_owned(),
                Arc::from(PRIVATE_BOOTSTRAP_SOURCE),
            ),
            (
                PUBLIC_FACADE_SPECIFIER.to_owned(),
                Arc::from(PUBLIC_FACADE_SOURCE),
            ),
            (CONTRACT_SPECIFIER.to_owned(), Arc::from(CONTRACT_SOURCE)),
        ]);
        if let Some(graph) = graph {
            sources.extend(
                graph
                    .sources()
                    .iter()
                    .map(|(name, source)| (name.clone(), source.clone())),
            );
        }
        Self {
            sources,
            modules: Vec::new(),
            resolutions: Vec::new(),
            package_root: graph.map(|graph| Arc::from(graph.root())),
            entries: graph
                .map(|graph| {
                    graph
                        .entries()
                        .iter()
                        .map(|(name, url)| (name.clone(), url.clone()))
                        .collect()
                })
                .unwrap_or_default(),
            package: graph.and_then(|graph| graph.package().cloned()),
            dependencies: graph
                .map(|graph| graph.dependencies().to_vec())
                .unwrap_or_default(),
            contractless: graph
                .map(|graph| graph.contractless_dependencies().to_vec())
                .unwrap_or_default(),
            optional: graph
                .map(|graph| graph.optional_dependencies().to_vec())
                .unwrap_or_default(),
            absent: graph
                .map(|graph| graph.absent_optional_dependencies().to_vec())
                .unwrap_or_default(),
            validating: false,
        }
    }

    /// Makes a loaded package's contract module importable.
    fn add_dependency(&mut self, modules: PackageModules, sources: Vec<(String, Arc<str>)>) {
        self.sources.extend(sources);
        self.dependencies.push(modules);
    }

    /// The required package whose root holds `url`.
    fn dependency_at(&self, url: &str) -> Option<&PackageModules> {
        self.dependencies
            .iter()
            .find(|dependency| url.starts_with(&*dependency.root))
    }
}

struct CompiledModule {
    specifier: String,
    module: v8::Global<v8::Module>,
}

struct ModuleResolution {
    referrer: v8::Global<v8::Module>,
    request: String,
    resolved: String,
}

struct ModuleCompileFailure {
    kind: RuntimeErrorKind,
    location: Option<(Arc<str>, u32, u32)>,
}

impl From<RuntimeErrorKind> for ModuleCompileFailure {
    fn from(kind: RuntimeErrorKind) -> Self {
        Self {
            kind,
            location: None,
        }
    }
}

impl ModuleCompileFailure {
    fn at_import(kind: RuntimeErrorKind, source: &str, location: v8::Location) -> Self {
        let line = u32::try_from(location.get_line_number())
            .ok()
            .and_then(|value| value.checked_add(1));
        let column = u32::try_from(location.get_column_number())
            .ok()
            .and_then(|value| value.checked_add(1));
        Self {
            kind,
            location: line
                .zip(column)
                .map(|(line, column)| (source.into(), line, column)),
        }
    }

    fn report(
        self,
        try_catch: &mut v8::PinnedRef<'_, v8::TryCatch<v8::HandleScope>>,
        fallback_source: &str,
    ) -> RuntimeError {
        let mut error = runtime_error_from_try_catch(try_catch, self.kind, fallback_source);
        if let Some((source, line, column)) = self.location {
            error.source = Some(source);
            error.line = Some(line);
            error.column = Some(column);
        }
        error
    }
}

#[cfg(any(test, feature = "test-support"))]
#[derive(Default)]
pub struct TestGate {
    pub entered: Mutex<usize>,
    pub ready: Condvar,
    pub timed_out: AtomicBool,
}

#[cfg(any(test, feature = "test-support"))]
impl TestGate {
    pub fn wait(&self) {
        let mut entered = self.entered.lock();
        *entered += 1;
        self.ready.notify_all();
        let timeout =
            self.ready
                .wait_while_for(&mut entered, |entered| *entered < 2, Duration::from_secs(2));
        if timeout.timed_out() {
            self.timed_out.store(true, Ordering::Release);
        }
    }
}

struct RejectionReport {
    promise: v8::Global<v8::Promise>,
    message: String,
    source: Option<String>,
    line: Option<u32>,
    column: Option<u32>,
    stack: Option<String>,
}

struct HeapLimitState {
    pub status: Arc<AtomicU8>,
    isolate: v8::IsolateHandle,
}

pub struct IsolateData {
    pub isolate: v8::SharedIsolate,
    pub context: v8::Global<v8::Context>,
}

mod capsule;
mod execution;
mod marshal;
mod modules;
mod pool;

pub use capsule::*;
pub use execution::*;
use marshal::*;
#[cfg(any(test, feature = "test-support"))]
pub use marshal::{
    BoundaryError, MAX_JS_INTEGER, host_request_callback, string_property, value_u64,
};
pub use modules::validate_module_graph_entry;
use modules::*;
pub use pool::*;

#[cfg(test)]
mod tests;
