//! Futures and handles for work submitted to a capsule: executions, provider
//! calls, cancellation, and termination.

use super::*;
#[cfg(any(test, feature = "test-support"))]
use crate::scheduler::TEST_WAIT;

/// Thread-safe, V8-free control surface for forced termination.
pub struct TerminationHandle {
    pub isolate: v8::IsolateHandle,
    pub status: Arc<AtomicU8>,
    pub(super) wake: Option<TerminationWake>,
}

pub(super) struct TerminationWake {
    pub(super) key: ExtensionKey,
    pub capsule: Arc<RuntimeCapsule>,
    pub(super) scheduler: SchedulerHandle<EngineTurn>,
}

impl TerminationHandle {
    pub fn terminate(&self) -> bool {
        if self
            .status
            .compare_exchange(ACTIVE, TERMINATED, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return false;
        }
        let terminated = self.isolate.terminate_execution();
        if terminated
            && let Some(wake) = &self.wake
            && !wake.capsule.local_state.active.lock().unwrap().is_empty()
        {
            let _ = wake.scheduler.enqueue_task(
                wake.key,
                None,
                EngineTurn {
                    capsule: Arc::clone(&wake.capsule),
                    work: EngineWork::Termination,
                },
            );
        }
        terminated
    }
}

pub struct EngineTurn {
    pub capsule: Arc<RuntimeCapsule>,
    pub(super) work: EngineWork,
}

pub(super) enum ListenerNotification {
    Buffer(BufferChange),
    Application(Box<ApplicationEvent>),
    /// The key of a setting written or reset in any scope.
    Setting(String),
    /// The URIs one file watch reports.
    Watch(Vec<String>),
    /// A watched document's symbols may have changed.
    Symbols,
    Editor(EditorEvent),
    Timer,
}

#[allow(clippy::large_enum_variant)]
pub(super) enum EngineWork {
    ApplicationChange {
        subscription: WorkbenchSubscriptionId,
        event: ApplicationEvent,
    },
    SettingChange {
        subscription: SettingsSubscriptionId,
        key: String,
    },
    WatchChange {
        subscription: WatchSubscriptionId,
        uris: Vec<String>,
    },
    SymbolsChange {
        subscription: SymbolsSubscriptionId,
    },
    EditorEvent {
        handle: u64,
        event: EditorEvent,
    },
    Timer(TimerExpiry),
    #[cfg(any(test, feature = "test-support"))]
    Script {
        source_name: Arc<str>,
        source: Arc<str>,
        result: ResultSender<ExecutionReport>,
    },
    #[cfg(any(test, feature = "test-support"))]
    FixtureModule {
        specifier: Arc<str>,
        source: Arc<str>,
        result: ResultSender<ExecutionReport>,
    },
    PackageModule {
        entry: Arc<str>,
        result: ResultSender<ExecutionReport>,
    },
    HostResponse(HostResponse),
    BufferChange {
        subscription: BufferSubscriptionId,
        change: BufferChange,
        enqueued_at: Instant,
    },
    CommandInvocation {
        invocation: CommandInvocation,
        active_buffer: Option<BufferHandle>,
        result: ResultSender<CommandOutcome>,
    },
    CancelCommand(CommandInvocationId),
    Provider(ProviderCall),
    CancelProvider,
    Termination,
    #[cfg(any(test, feature = "test-support"))]
    Panic {
        result: ResultSender<ExecutionReport>,
    },
}

/// Completion side of one scheduled JavaScript turn.
pub struct RuntimeExecution {
    /// Taken once it yields, since a oneshot receiver panics if polled again.
    pub(super) result: Option<ResultReceiver<ExecutionReport>>,
    pub(super) completion: CompletionReceiver,
}

impl RuntimeExecution {
    #[cfg(any(test, feature = "test-support"))]
    pub fn wait(mut self) -> Result<ExecutionReport, RuntimeError> {
        let mut result = self.result.take().expect("execution owns its result");
        match recv_bounded(&mut result) {
            Ok(result) => {
                let _ = self.completion.recv_timeout(TEST_WAIT);
                result
            }
            Err(_) => match self.completion.recv_timeout(TEST_WAIT) {
                Ok(CompletionOutcome::Cancelled) => Err(RuntimeError::fatal(
                    RuntimeErrorKind::Cancelled,
                    "extension JavaScript execution was cancelled",
                )),
                Ok(CompletionOutcome::Failed(failure)) => Err(RuntimeError::fatal(
                    RuntimeErrorKind::LifecycleFailed,
                    failure.message().to_owned(),
                )),
                Ok(CompletionOutcome::Completed) | Err(_) => Err(RuntimeError::fatal(
                    RuntimeErrorKind::Engine,
                    "extension worker closed without an execution result",
                )),
            },
        }
    }
}

impl std::future::Future for RuntimeExecution {
    type Output = Result<ExecutionReport, RuntimeError>;

    fn poll(
        mut self: std::pin::Pin<&mut Self>,
        context: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Self::Output> {
        if let Some(receiver) = self.result.as_mut() {
            match std::pin::Pin::new(receiver).poll(context) {
                std::task::Poll::Ready(Ok(result)) => {
                    self.result = None;
                    return std::task::Poll::Ready(result);
                }
                std::task::Poll::Ready(Err(_)) => self.result = None,
                std::task::Poll::Pending => return std::task::Poll::Pending,
            }
        }
        std::pin::Pin::new(&mut self.completion)
            .poll(context)
            .map(|outcome| match outcome {
                Ok(CompletionOutcome::Cancelled) => Err(RuntimeError::fatal(
                    RuntimeErrorKind::Cancelled,
                    "extension JavaScript execution was cancelled",
                )),
                Ok(CompletionOutcome::Failed(failure)) => Err(RuntimeError::fatal(
                    RuntimeErrorKind::LifecycleFailed,
                    failure.message().to_owned(),
                )),
                Ok(CompletionOutcome::Completed) | Err(_) => Err(RuntimeError::fatal(
                    RuntimeErrorKind::Engine,
                    "extension worker closed without an execution result",
                )),
            })
    }
}

/// Completion side of one scheduled extension command handler.
pub struct RuntimeCommandExecution {
    /// Taken once it yields, since a oneshot receiver panics if polled again.
    pub(super) result: Option<ResultReceiver<CommandOutcome>>,
    pub(super) completion: CompletionReceiver,
}

impl RuntimeCommandExecution {
    #[cfg(any(test, feature = "test-support"))]
    pub fn wait(mut self) -> Result<CommandOutcome, RuntimeError> {
        let mut result = self.result.take().expect("execution owns its result");
        match recv_bounded(&mut result) {
            Ok(result) => {
                let _ = self.completion.recv_timeout(TEST_WAIT);
                result
            }
            Err(_) => match self.completion.recv_timeout(TEST_WAIT) {
                Ok(CompletionOutcome::Cancelled) => Ok(CommandOutcome::Cancelled),
                Ok(CompletionOutcome::Failed(failure)) => Err(RuntimeError::fatal(
                    RuntimeErrorKind::LifecycleFailed,
                    failure.message().to_owned(),
                )),
                Ok(CompletionOutcome::Completed) | Err(_) => Err(RuntimeError::fatal(
                    RuntimeErrorKind::Engine,
                    "extension worker closed without a command outcome",
                )),
            },
        }
    }
}

impl std::future::Future for RuntimeCommandExecution {
    type Output = Result<CommandOutcome, RuntimeError>;

    fn poll(
        mut self: std::pin::Pin<&mut Self>,
        context: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Self::Output> {
        if let Some(receiver) = self.result.as_mut() {
            match std::pin::Pin::new(receiver).poll(context) {
                std::task::Poll::Ready(Ok(result)) => {
                    self.result = None;
                    return std::task::Poll::Ready(result);
                }
                std::task::Poll::Ready(Err(_)) => self.result = None,
                std::task::Poll::Pending => return std::task::Poll::Pending,
            }
        }
        std::pin::Pin::new(&mut self.completion)
            .poll(context)
            .map(|outcome| match outcome {
                Ok(CompletionOutcome::Cancelled) => Ok(CommandOutcome::Cancelled),
                Ok(CompletionOutcome::Failed(failure)) => Err(RuntimeError::fatal(
                    RuntimeErrorKind::LifecycleFailed,
                    failure.message().to_owned(),
                )),
                Ok(CompletionOutcome::Completed) | Err(_) => Err(RuntimeError::fatal(
                    RuntimeErrorKind::Engine,
                    "extension worker closed without a command outcome",
                )),
            })
    }
}

/// Completion side of one native-to-extension semantic provider callback.
pub struct RuntimeProviderExecution<T> {
    /// Taken once it yields, since a oneshot receiver panics if polled again.
    pub(super) result: Option<ResultReceiver<T>>,
    pub(super) completion: CompletionReceiver,
    pub(super) cancellation: Option<ProviderCancellation>,
}

impl<T> Unpin for RuntimeProviderExecution<T> {}

pub(super) struct ProviderCancellation {
    /// The provider whose own mutation may drop the receiver, if any.
    pub(super) provider: Option<ProviderIdentity>,
    pub(super) key: ExtensionKey,
    pub(super) root: RootId,
    pub capsule: Arc<RuntimeCapsule>,
    pub(super) scheduler: SchedulerHandle<EngineTurn>,
    pub(super) cancelled: Arc<AtomicBool>,
    pub(super) completed: Arc<AtomicBool>,
}

impl<T> RuntimeProviderExecution<T> {
    #[cfg(any(test, feature = "test-support"))]
    pub fn wait(mut self) -> Result<T, RuntimeError> {
        let result = match self
            .result
            .take()
            .map(|mut result| recv_bounded(&mut result))
            .expect("provider execution owns its result")
        {
            Ok(result) => {
                let _ = self.completion.recv_timeout(TEST_WAIT);
                result
            }
            Err(_) => match self.completion.recv_timeout(TEST_WAIT) {
                Ok(CompletionOutcome::Cancelled) => Err(RuntimeError::fatal(
                    RuntimeErrorKind::Cancelled,
                    "semantic provider request was cancelled",
                )),
                Ok(CompletionOutcome::Failed(failure)) => Err(RuntimeError::fatal(
                    RuntimeErrorKind::LifecycleFailed,
                    failure.message().to_owned(),
                )),
                Ok(CompletionOutcome::Completed) | Err(_) => Err(RuntimeError::fatal(
                    RuntimeErrorKind::Engine,
                    "extension worker closed without a provider response",
                )),
            },
        };
        self.cancellation = None;
        result
    }
}

impl<T> std::future::Future for RuntimeProviderExecution<T> {
    type Output = Result<T, RuntimeError>;

    fn poll(
        mut self: std::pin::Pin<&mut Self>,
        context: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Self::Output> {
        if let Some(receiver) = self.result.as_mut() {
            match std::pin::Pin::new(receiver).poll(context) {
                std::task::Poll::Ready(Ok(result)) => {
                    self.result = None;
                    self.cancellation = None;
                    return std::task::Poll::Ready(result);
                }
                std::task::Poll::Ready(Err(_)) => self.result = None,
                std::task::Poll::Pending => return std::task::Poll::Pending,
            }
        }
        let outcome = std::task::ready!(std::pin::Pin::new(&mut self.completion).poll(context));
        self.cancellation = None;
        std::task::Poll::Ready(match outcome {
            Ok(CompletionOutcome::Cancelled) => Err(RuntimeError::fatal(
                RuntimeErrorKind::Cancelled,
                "semantic provider request was cancelled",
            )),
            Ok(CompletionOutcome::Failed(failure)) => Err(RuntimeError::fatal(
                RuntimeErrorKind::LifecycleFailed,
                failure.message().to_owned(),
            )),
            Ok(CompletionOutcome::Completed) | Err(_) => Err(RuntimeError::fatal(
                RuntimeErrorKind::Engine,
                "extension worker closed without a provider response",
            )),
        })
    }
}

impl<T> Drop for RuntimeProviderExecution<T> {
    fn drop(&mut self) {
        let Some(cancellation) = self.cancellation.take() else {
            return;
        };
        if cancellation.completed.load(Ordering::Acquire) {
            return;
        }
        // A native ownership mutation may discard its own callback receiver.
        // Its host response must still settle the callback's awaited mutation.
        let self_mutation = cancellation
            .capsule
            .local_state
            .pending
            .lock()
            .unwrap()
            .values()
            .any(|pending| {
                pending.root == Some(cancellation.root)
                    && cancellation.provider.is_some()
                    && pending.provider_mutation == cancellation.provider
            });
        if self_mutation {
            return;
        }
        cancellation.cancelled.store(true, Ordering::Release);
        let _ = cancellation.scheduler.enqueue_task(
            cancellation.key,
            Some(cancellation.root),
            EngineTurn {
                capsule: cancellation.capsule,
                work: EngineWork::CancelProvider,
            },
        );
    }
}

/// Receives a oneshot result, failing the test instead of blocking forever.
#[cfg(any(test, feature = "test-support"))]
fn recv_bounded<T>(receiver: &mut tokio::sync::oneshot::Receiver<T>) -> Result<T, ()> {
    use tokio::sync::oneshot::error::TryRecvError;
    let deadline = std::time::Instant::now() + TEST_WAIT;
    loop {
        match receiver.try_recv() {
            Ok(value) => return Ok(value),
            Err(TryRecvError::Closed) => return Err(()),
            Err(TryRecvError::Empty) if std::time::Instant::now() >= deadline => {
                panic!("timed out waiting for an execution result")
            }
            Err(TryRecvError::Empty) => std::thread::sleep(std::time::Duration::from_millis(1)),
        }
    }
}
