//! The runtime pool: capsule lifetimes, loading, finalization, and engine events.

use super::*;

/// Engine-owned composition of persistent capsules and the bounded scheduler.
pub struct RuntimePool {
    scheduler: Option<SchedulerPool<EngineTurn>>,
    pub scheduler_handle: SchedulerHandle<EngineTurn>,
    finalizer: LifecycleFinalizer,
    events: Mutex<Option<tokio::sync::mpsc::UnboundedReceiver<EngineEvent>>>,
    timers: Arc<dyn TimerDriver>,
}

#[derive(Clone)]
pub(super) struct LifecycleFinalizer {
    runtimes: Arc<Mutex<HashMap<ExtensionId, Arc<RuntimeCapsule>>>>,
    events: tokio::sync::mpsc::UnboundedSender<EngineEvent>,
}

impl LifecycleFinalizer {
    fn startup_failed(&self, key: ExtensionKey) {
        let _ = self.events.send(EngineEvent::LifecycleEnded {
            key,
            reason: LifecycleEnd::StartupFailed,
        });
    }

    pub(super) fn finalize(
        &self,
        key: ExtensionKey,
        reason: LifecycleEnd,
        error: RuntimeError,
        terminate: bool,
    ) -> bool {
        let capsule = {
            let mut runtimes = self.runtimes.lock();
            if !runtimes
                .get(&key.extension)
                .is_some_and(|current| current.key() == key)
            {
                return false;
            }
            runtimes.remove(&key.extension).expect("matching lifecycle")
        };
        if terminate {
            let _ = capsule.termination_handle().terminate();
        }
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            capsule.dispose_with_error(error);
        }));
        let _ = self
            .events
            .send(EngineEvent::LifecycleEnded { key, reason });
        true
    }

    fn capsules(&self) -> Vec<Arc<RuntimeCapsule>> {
        self.runtimes.lock().values().cloned().collect()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LifecycleEnd {
    StartupFailed,
    Unloaded,
    Failed(Failure),
    Shutdown,
}

#[derive(Clone, Debug)]
pub enum EngineEvent {
    Request(HostRequest),
    LifecycleEnded {
        key: ExtensionKey,
        reason: LifecycleEnd,
    },
}

pub struct EngineEventInbox {
    receiver: tokio::sync::mpsc::UnboundedReceiver<EngineEvent>,
}

impl EngineEventInbox {
    pub async fn receive(&mut self) -> Option<EngineEvent> {
        self.receiver.recv().await
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn receive_timeout(&mut self, timeout: Duration) -> Option<EngineEvent> {
        let deadline = Instant::now() + timeout;
        loop {
            match self.receiver.try_recv() {
                Ok(event) => return Some(event),
                Err(tokio::sync::mpsc::error::TryRecvError::Disconnected) => return None,
                Err(tokio::sync::mpsc::error::TryRecvError::Empty) => {
                    if Instant::now() >= deadline {
                        return None;
                    }
                    std::thread::yield_now();
                }
            }
        }
    }
}

impl RuntimePool {
    pub fn new(config: PoolConfig) -> Self {
        initialize();
        let timers = config.timers();
        let runtimes = Arc::new(Mutex::new(HashMap::new()));
        let (event_sender, events) = tokio::sync::mpsc::unbounded_channel();
        let finalizer = LifecycleFinalizer {
            runtimes,
            events: event_sender,
        };
        let executor_finalizer = finalizer.clone();
        let scheduler = SchedulerPool::new(config, move |turn| {
            execute_engine_turn(turn, &executor_finalizer)
        });
        let scheduler_handle = scheduler.handle();
        Self {
            scheduler: Some(scheduler),
            scheduler_handle,
            finalizer,
            events: Mutex::new(Some(events)),
            timers,
        }
    }

    pub fn take_event_inbox(&self) -> Option<EngineEventInbox> {
        self.events
            .lock()
            .take()
            .map(|receiver| EngineEventInbox { receiver })
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn load(&self, key: ExtensionKey, config: IsolateConfig) -> Result<(), RuntimePoolError> {
        self.load_with_graph(key, config, None)
    }

    fn load_with_graph(
        &self,
        key: ExtensionKey,
        config: IsolateConfig,
        graph: Option<&ModuleGraph>,
    ) -> Result<(), RuntimePoolError> {
        let scheduler = self.scheduler.as_ref().expect("runtime pool is active");
        let handle = scheduler.handle();
        handle.admit(key)?;
        let capsule = match RuntimeCapsule::new_with_graph(key, config, graph) {
            Ok(capsule) => {
                *capsule.local_state.event_sender.lock() = Some(self.finalizer.events.clone());
                let capsule = Arc::new(capsule);
                *capsule.local_state.timers.lock() = Some(self.timer_table(key, &capsule));
                capsule
            }
            Err(error) => {
                let _ = handle.finish_loading(key, Err(error.failure()));
                self.finalizer.startup_failed(key);
                return Err(error.into());
            }
        };
        self.finalizer
            .runtimes
            .lock()
            .insert(key.extension, Arc::clone(&capsule));
        let finish = handle.finish_loading(key, Ok(()));
        if let Err(error) = finish {
            self.finalizer.finalize(
                key,
                LifecycleEnd::StartupFailed,
                RuntimeError::fatal(RuntimeErrorKind::Cancelled, "extension startup failed"),
                true,
            );
            return Err(error.into());
        }
        Ok(())
    }

    /// Expired timers enter as roots of the capsule while it lives.
    fn timer_table(&self, key: ExtensionKey, capsule: &Arc<RuntimeCapsule>) -> TimerTable {
        let capsule = Arc::downgrade(capsule);
        let scheduler = self.scheduler_handle.clone();
        TimerTable::new(Arc::clone(&self.timers), move |expiry| {
            if let Some(capsule) = capsule.upgrade() {
                let _ = scheduler.enqueue_root(
                    key,
                    EngineTurn {
                        capsule,
                        work: EngineWork::Timer(expiry),
                    },
                );
            }
        })
    }

    pub fn load_package(
        &self,
        key: ExtensionKey,
        config: IsolateConfig,
        graph: ModuleGraph,
    ) -> Result<RuntimeExecution, RuntimePoolError> {
        let entry: Arc<str> = Arc::from(graph.entry());
        self.load_with_graph(key, config, Some(&graph))?;
        let capsule = self.capsule(key)?;
        let (result_sender, result) = tokio::sync::oneshot::channel();
        let scheduled = self.scheduler_handle.enqueue_root(
            key,
            EngineTurn {
                capsule,
                work: EngineWork::PackageModule {
                    entry,
                    result: result_sender,
                },
            },
        );
        let (_, completion) = match scheduled {
            Ok(scheduled) => scheduled,
            Err(error) => {
                let _ = self.unload(key);
                return Err(error.into());
            }
        };
        Ok(RuntimeExecution {
            result: Some(result),
            completion,
        })
    }

    pub fn load_personal_config(
        &self,
        key: ExtensionKey,
        config: IsolateConfig,
        graph: ModuleGraph,
    ) -> Result<(), RuntimePoolError> {
        if graph.entries().keys().any(|name| {
            name != ConfigPhase::PreInit.entry() && name != ConfigPhase::PostInit.entry()
        }) {
            return Err(RuntimeError::fatal(
                RuntimeErrorKind::InvalidModuleSpecifier,
                "personal config has an unknown phase entry",
            )
            .into());
        }
        self.load_with_graph(key, config, Some(&graph))
    }

    /// Lets the loaded personal config import the contract modules of
    /// `packages`, each with its sources, from now on.
    pub fn add_personal_config_dependencies(
        &self,
        key: ExtensionKey,
        packages: Vec<crate::module_graph::PackageDependency>,
    ) -> Result<(), RuntimePoolError> {
        let capsule = self.capsule(key)?;
        let mut modules = capsule.local_state.modules.lock();
        for (package, sources) in packages {
            modules.add_dependency(package, sources);
        }
        Ok(())
    }

    pub fn evaluate_personal_config_phase(
        &self,
        key: ExtensionKey,
        phase: ConfigPhase,
    ) -> Result<RuntimeExecution, RuntimePoolError> {
        let capsule = self.capsule(key)?;
        let entry = {
            let modules = capsule.local_state.modules.lock();
            modules.entries.get(phase.entry()).cloned().ok_or_else(|| {
                RuntimeError::fatal(
                    RuntimeErrorKind::InvalidModuleSpecifier,
                    format!("personal config {} is unavailable", phase.entry()),
                )
            })?
        };
        let (result_sender, result) = tokio::sync::oneshot::channel();
        let (_, completion) = self.scheduler_handle.enqueue_root(
            key,
            EngineTurn {
                capsule,
                work: EngineWork::PackageModule {
                    entry,
                    result: result_sender,
                },
            },
        )?;
        Ok(RuntimeExecution {
            result: Some(result),
            completion,
        })
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn execute(
        &self,
        key: ExtensionKey,
        source_name: impl Into<Arc<str>>,
        source: impl Into<Arc<str>>,
    ) -> Result<RuntimeExecution, RuntimePoolError> {
        let capsule = self.capsule(key)?;
        let (result_sender, result) = tokio::sync::oneshot::channel();
        let (_, completion) = self
            .scheduler
            .as_ref()
            .expect("runtime pool is active")
            .handle()
            .enqueue_root(
                key,
                EngineTurn {
                    capsule,
                    work: EngineWork::Script {
                        source_name: source_name.into(),
                        source: source.into(),
                        result: result_sender,
                    },
                },
            )?;
        Ok(RuntimeExecution {
            result: Some(result),
            completion,
        })
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn execute_fixture_module(
        &self,
        key: ExtensionKey,
        specifier: impl Into<Arc<str>>,
        source: impl Into<Arc<str>>,
    ) -> Result<RuntimeExecution, RuntimePoolError> {
        let capsule = self.capsule(key)?;
        let (result_sender, result) = tokio::sync::oneshot::channel();
        let (_, completion) = self
            .scheduler
            .as_ref()
            .expect("runtime pool is active")
            .handle()
            .enqueue_root(
                key,
                EngineTurn {
                    capsule,
                    work: EngineWork::FixtureModule {
                        specifier: specifier.into(),
                        source: source.into(),
                        result: result_sender,
                    },
                },
            )?;
        Ok(RuntimeExecution {
            result: Some(result),
            completion,
        })
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn panic_worker_turn(
        &self,
        key: ExtensionKey,
    ) -> Result<RuntimeExecution, RuntimePoolError> {
        let capsule = self.capsule(key)?;
        let (result_sender, result) = tokio::sync::oneshot::channel();
        let (_, completion) = self.scheduler_handle.enqueue_root(
            key,
            EngineTurn {
                capsule,
                work: EngineWork::Panic {
                    result: result_sender,
                },
            },
        )?;
        Ok(RuntimeExecution {
            result: Some(result),
            completion,
        })
    }

    pub fn invoke_command(
        &self,
        key: ExtensionKey,
        invocation: CommandInvocation,
        active_buffer: Option<BufferHandle>,
    ) -> Result<RuntimeCommandExecution, RuntimePoolError> {
        if invocation.extension != key.extension || invocation.lifecycle != key.lifecycle {
            return Err(SchedulerError::StaleLifecycle {
                current: key.lifecycle,
                received: invocation.lifecycle,
            }
            .into());
        }
        let capsule = self.capsule(key)?;
        let (result_sender, result) = tokio::sync::oneshot::channel();
        let (_, completion) = self.scheduler_handle.enqueue_root(
            key,
            EngineTurn {
                capsule,
                work: EngineWork::CommandInvocation {
                    invocation,
                    active_buffer,
                    result: result_sender,
                },
            },
        )?;
        Ok(RuntimeCommandExecution {
            result: Some(result),
            completion,
        })
    }

    pub fn request_tree_children(
        &self,
        key: ExtensionKey,
        request: TreeChildrenRequest,
    ) -> Result<RuntimeProviderExecution<TreeChildrenResponse>, RuntimePoolError> {
        let capsule = self.capsule(key)?;
        let registration = request.registration;
        let (result_sender, result) = tokio::sync::oneshot::channel();
        let cancelled = Arc::new(AtomicBool::new(false));
        let completed = Arc::new(AtomicBool::new(false));
        let (root, completion) = self.scheduler_handle.enqueue_root(
            key,
            EngineTurn {
                capsule: Arc::clone(&capsule),
                work: EngineWork::Provider(ProviderCall::Tree {
                    request,
                    result: result_sender,
                    cancelled: Arc::clone(&cancelled),
                    completed: Arc::clone(&completed),
                }),
            },
        )?;
        Ok(RuntimeProviderExecution {
            result: Some(result),
            completion,
            cancellation: Some(ProviderCancellation {
                provider: Some(ProviderIdentity::Tree(registration)),
                key,
                root,
                capsule,
                scheduler: self.scheduler_handle.clone(),
                cancelled,
                completed,
            }),
        })
    }

    /// Runs one provider method in the provider's isolate as one of its roots.
    pub fn call_provider(
        &self,
        key: ExtensionKey,
        request: ProviderCallRequest,
    ) -> Result<RuntimeProviderExecution<ProviderCallResponse>, RuntimePoolError> {
        let capsule = self.capsule(key)?;
        let registration = request.registration;
        let (result_sender, result) = tokio::sync::oneshot::channel();
        let cancelled = Arc::new(AtomicBool::new(false));
        let completed = Arc::new(AtomicBool::new(false));
        let (root, completion) = self.scheduler_handle.enqueue_root(
            key,
            EngineTurn {
                capsule: Arc::clone(&capsule),
                work: EngineWork::Provider(ProviderCall::Call {
                    request,
                    result: result_sender,
                    cancelled: Arc::clone(&cancelled),
                    completed: Arc::clone(&completed),
                }),
            },
        )?;
        Ok(RuntimeProviderExecution {
            result: Some(result),
            completion,
            cancellation: Some(ProviderCancellation {
                provider: Some(ProviderIdentity::Named(registration)),
                key,
                root,
                capsule,
                scheduler: self.scheduler_handle.clone(),
                cancelled,
                completed,
            }),
        })
    }

    /// Runs the callback a command passed to a native surface as one of the
    /// isolate's tasks.
    pub fn call_surface(
        &self,
        key: ExtensionKey,
        request: SurfaceCallbackRequest,
    ) -> Result<RuntimeProviderExecution<ProviderCallResponse>, RuntimePoolError> {
        let capsule = self.capsule(key)?;
        let (result_sender, result) = tokio::sync::oneshot::channel();
        let cancelled = Arc::new(AtomicBool::new(false));
        let completed = Arc::new(AtomicBool::new(false));
        let (root, completion) = self.scheduler_handle.enqueue_root(
            key,
            EngineTurn {
                capsule: Arc::clone(&capsule),
                work: EngineWork::Provider(ProviderCall::Surface {
                    request,
                    result: result_sender,
                    cancelled: Arc::clone(&cancelled),
                    completed: Arc::clone(&completed),
                }),
            },
        )?;
        Ok(RuntimeProviderExecution {
            result: Some(result),
            completion,
            cancellation: Some(ProviderCancellation {
                provider: None,
                key,
                root,
                capsule,
                scheduler: self.scheduler_handle.clone(),
                cancelled,
                completed,
            }),
        })
    }

    pub fn cancel_command(
        &self,
        key: ExtensionKey,
        invocation: CommandInvocationId,
    ) -> Result<(), RuntimePoolError> {
        if invocation.value() > MAX_JS_INTEGER {
            return Err(RuntimeError::fatal(
                RuntimeErrorKind::Engine,
                "native command identity cannot be represented exactly",
            )
            .into());
        }
        let capsule = self.capsule(key)?;
        // A command that is not running yet finds the flag when it starts; a
        // running one is told to abort. An inline child is told even when its
        // root's execution has already finished, since it runs on in the
        // root's frame.
        capsule
            .local_state
            .cancelled_commands
            .lock()
            .insert(invocation);
        self.scheduler_handle.enqueue_task(
            key,
            None,
            EngineTurn {
                capsule,
                work: EngineWork::CancelCommand(invocation),
            },
        )?;
        Ok(())
    }

    /// Panics if the extension's lifecycle ends in failure while a test awaits a
    /// request: that always means the fixture never reached the expected call,
    /// and hiding the failure behind a generic missing-request panic makes the
    /// cause much harder to find.
    #[cfg(any(test, feature = "test-support"))]
    fn lifecycle_failure_while_waiting(reason: &LifecycleEnd) {
        match reason {
            LifecycleEnd::Failed(failure) => panic!(
                "extension failed while a request was expected: {}",
                failure.message()
            ),
            LifecycleEnd::StartupFailed => {
                panic!("extension startup failed while a request was expected")
            }
            LifecycleEnd::Unloaded | LifecycleEnd::Shutdown => {}
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn receive_request(&self) -> Option<HostRequest> {
        match self.receive_request_timeout(crate::scheduler::TEST_WAIT) {
            Some(request) => Some(request),
            None => panic!("no host request arrived (timed out or the event channel closed)"),
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn receive_request_timeout(&self, timeout: Duration) -> Option<HostRequest> {
        let deadline = Instant::now() + timeout;
        loop {
            let event = self.events.lock().as_mut()?.try_recv();
            match event {
                Ok(EngineEvent::Request(request)) => return Some(request),
                Ok(EngineEvent::LifecycleEnded { reason, .. }) => {
                    Self::lifecycle_failure_while_waiting(&reason)
                }
                Err(tokio::sync::mpsc::error::TryRecvError::Disconnected) => return None,
                Err(tokio::sync::mpsc::error::TryRecvError::Empty) => {
                    if Instant::now() >= deadline {
                        return None;
                    }
                    std::thread::yield_now();
                }
            }
        }
    }

    pub fn respond(&self, response: HostResponse) -> Result<(), RuntimeResponseError> {
        let request_id = response.id;
        let capsule = {
            let runtimes = self.finalizer.runtimes.lock();
            let Some(capsule) = runtimes.get(&response.extension) else {
                return Err(RuntimeResponseError::WrongExtension);
            };
            if capsule.key().lifecycle != response.lifecycle {
                return Err(RuntimeResponseError::WrongExtension);
            }
            Arc::clone(capsule)
        };
        let root = {
            let mut pending = capsule.local_state.pending.lock();
            let Some(pending) = pending.get_mut(&request_id) else {
                return Err(RuntimeResponseError::UnknownRequest);
            };
            if pending.response_queued {
                return Err(RuntimeResponseError::UnknownRequest);
            }
            pending.response_queued = true;
            pending.root
        };
        if let Err(error) = self.scheduler_handle.enqueue_task(
            capsule.key(),
            root,
            EngineTurn {
                capsule: Arc::clone(&capsule),
                work: EngineWork::HostResponse(response),
            },
        ) {
            if let Some(pending) = capsule.local_state.pending.lock().get_mut(&request_id) {
                pending.response_queued = false;
            }
            return Err(error.into());
        }
        Ok(())
    }

    pub fn dispatch_application_change(
        &self,
        key: ExtensionKey,
        subscription: WorkbenchSubscriptionId,
        event: ApplicationEvent,
    ) -> Result<(), RuntimePoolError> {
        let capsule = self.capsule(key)?;
        self.scheduler_handle.enqueue_root(
            key,
            EngineTurn {
                capsule,
                work: EngineWork::ApplicationChange {
                    subscription,
                    event,
                },
            },
        )?;
        Ok(())
    }

    pub fn dispatch_setting_change(
        &self,
        key: ExtensionKey,
        subscription: SettingsSubscriptionId,
        setting: String,
    ) -> Result<(), RuntimePoolError> {
        let capsule = self.capsule(key)?;
        self.scheduler_handle.enqueue_root(
            key,
            EngineTurn {
                capsule,
                work: EngineWork::SettingChange {
                    subscription,
                    key: setting,
                },
            },
        )?;
        Ok(())
    }

    pub fn dispatch_watch_change(
        &self,
        key: ExtensionKey,
        subscription: WatchSubscriptionId,
        uris: Vec<String>,
    ) -> Result<(), RuntimePoolError> {
        let capsule = self.capsule(key)?;
        self.scheduler_handle.enqueue_root(
            key,
            EngineTurn {
                capsule,
                work: EngineWork::WatchChange { subscription, uris },
            },
        )?;
        Ok(())
    }

    pub fn dispatch_symbols_change(
        &self,
        key: ExtensionKey,
        subscription: SymbolsSubscriptionId,
    ) -> Result<(), RuntimePoolError> {
        let capsule = self.capsule(key)?;
        self.scheduler_handle.enqueue_root(
            key,
            EngineTurn {
                capsule,
                work: EngineWork::SymbolsChange { subscription },
            },
        )?;
        Ok(())
    }

    pub fn dispatch_editor_event(
        &self,
        key: ExtensionKey,
        handle: u64,
        event: EditorEvent,
    ) -> Result<(), RuntimePoolError> {
        let capsule = self.capsule(key)?;
        self.scheduler_handle.enqueue_root(
            key,
            EngineTurn {
                capsule,
                work: EngineWork::EditorEvent { handle, event },
            },
        )?;
        Ok(())
    }

    pub fn dispatch_buffer_change(
        &self,
        key: ExtensionKey,
        subscription: BufferSubscriptionId,
        change: BufferChange,
    ) -> Result<(), RuntimePoolError> {
        let capsule = self.capsule(key)?;
        capsule.local_state.buffer_change_enqueued();
        let result = self.scheduler_handle.enqueue_root(
            key,
            EngineTurn {
                capsule: Arc::clone(&capsule),
                work: EngineWork::BufferChange {
                    subscription,
                    change,
                    enqueued_at: Instant::now(),
                },
            },
        );
        if let Err(error) = result {
            capsule.local_state.buffer_change_discarded();
            return Err(error.into());
        }
        Ok(())
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn buffer_change_queue_metrics(
        &self,
        key: ExtensionKey,
    ) -> Result<BufferChangeQueueMetrics, RuntimePoolError> {
        Ok(self.capsule(key)?.local_state.buffer_change_queue_metrics())
    }

    /// Heap statistics of every live lifecycle; `None` for one running a turn.
    pub fn heap_usage(&self) -> Vec<(ExtensionKey, Option<HeapUsage>)> {
        self.finalizer
            .capsules()
            .into_iter()
            .map(|capsule| (capsule.key(), capsule.heap_usage()))
            .collect()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn diagnostics(&self) -> crate::scheduler::SchedulerDiagnostics {
        self.scheduler_handle.diagnostics()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn is_released(&self, key: ExtensionKey) -> bool {
        self.scheduler_handle.is_released(key)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn activity(&self) -> crate::scheduler::Activity {
        self.scheduler_handle.activity()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn wait_for_turn(&self, finished: u64, timeout: Duration) -> bool {
        self.scheduler_handle.wait_for_turn(finished, timeout)
    }

    pub fn termination_handle(
        &self,
        key: ExtensionKey,
    ) -> Result<TerminationHandle, RuntimePoolError> {
        let capsule = self.capsule(key)?;
        Ok(TerminationHandle {
            isolate: capsule.heap_state.isolate.clone(),
            status: Arc::clone(&capsule.status),
            wake: Some(TerminationWake {
                key,
                capsule,
                scheduler: self.scheduler_handle.clone(),
            }),
        })
    }

    pub fn unload(&self, key: ExtensionKey) -> Result<(), RuntimePoolError> {
        {
            let runtimes = self.finalizer.runtimes.lock();
            let Some(capsule) = runtimes.get(&key.extension) else {
                return Err(SchedulerError::UnknownExtension(key.extension).into());
            };
            if capsule.key() != key {
                return Err(SchedulerError::StaleLifecycle {
                    current: capsule.key().lifecycle,
                    received: key.lifecycle,
                }
                .into());
            }
        }
        self.scheduler_handle.stop(key)?;
        self.finalizer.finalize(
            key,
            LifecycleEnd::Unloaded,
            RuntimeError::fatal(RuntimeErrorKind::Cancelled, "extension unloaded"),
            true,
        );
        Ok(())
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn shutdown(mut self) {
        self.shutdown_inner();
    }

    pub fn capsule(&self, key: ExtensionKey) -> Result<Arc<RuntimeCapsule>, RuntimePoolError> {
        let runtimes = self.finalizer.runtimes.lock();
        let Some(capsule) = runtimes.get(&key.extension) else {
            return Err(SchedulerError::UnknownExtension(key.extension).into());
        };
        if capsule.key().lifecycle != key.lifecycle {
            return Err(SchedulerError::StaleLifecycle {
                current: capsule.key().lifecycle,
                received: key.lifecycle,
            }
            .into());
        }
        Ok(Arc::clone(capsule))
    }

    fn shutdown_inner(&mut self) {
        let capsules = self.finalizer.capsules();
        for capsule in &capsules {
            let _ = capsule.termination_handle().terminate();
        }
        if let Some(scheduler) = self.scheduler.take() {
            scheduler.shutdown();
        }
        for capsule in capsules {
            let key = capsule.key();
            self.finalizer.finalize(
                key,
                LifecycleEnd::Shutdown,
                RuntimeError::fatal(RuntimeErrorKind::Cancelled, "extension pool shut down"),
                false,
            );
        }
    }
}

impl Drop for RuntimePool {
    fn drop(&mut self) {
        self.shutdown_inner();
    }
}

pub(super) fn initialize_extension_context(
    scope: &mut v8::PinScope<'_, '_>,
    state: &Arc<RuntimeLocalState>,
) -> Result<(), RuntimeError> {
    let bindings_name =
        v8::String::new(scope, NATIVE_BINDINGS_GLOBAL).ok_or_else(|| state.status_error())?;
    let bindings = v8::Object::new(scope);
    let request_name = v8::String::new(scope, "request").ok_or_else(|| state.status_error())?;
    let request =
        v8::Function::new(scope, host_request_callback).ok_or_else(|| state.status_error())?;
    let keybinding_name =
        v8::String::new(scope, "keybinding").ok_or_else(|| state.status_error())?;
    let keybinding =
        v8::Function::new(scope, keybinding_callback).ok_or_else(|| state.status_error())?;
    let encode_answer_name =
        v8::String::new(scope, "encodeAnswer").ok_or_else(|| state.status_error())?;
    let encode_answer =
        v8::Function::new(scope, encode_answer_callback).ok_or_else(|| state.status_error())?;
    let answer_tree_name =
        v8::String::new(scope, "answerTree").ok_or_else(|| state.status_error())?;
    let answer_tree =
        v8::Function::new(scope, answer_tree_callback).ok_or_else(|| state.status_error())?;
    let log_name = v8::String::new(scope, "log").ok_or_else(|| state.status_error())?;
    let log = v8::Function::new(scope, log_callback).ok_or_else(|| state.status_error())?;
    let platform_name = v8::String::new(scope, "platform").ok_or_else(|| state.status_error())?;
    let platform = v8::String::new(
        scope,
        if cfg!(target_os = "macos") {
            "macos"
        } else if cfg!(windows) {
            "windows"
        } else {
            "linux"
        },
    )
    .ok_or_else(|| state.status_error())?;
    let home_uri_name = v8::String::new(scope, "homeUri").ok_or_else(|| state.status_error())?;
    let home_uri: v8::Local<'_, v8::Value> = directories::BaseDirs::new()
        .and_then(|base| Url::from_directory_path(base.home_dir()).ok())
        .and_then(|url| v8::String::new(scope, url.as_str()))
        .map(|uri| uri.into())
        .unwrap_or_else(|| v8::null(scope).into());
    let frame_name = v8::String::new(scope, "frame").ok_or_else(|| state.status_error())?;
    let frame = v8::Function::new(scope, frame_callback).ok_or_else(|| state.status_error())?;
    let timer_name = v8::String::new(scope, "timer").ok_or_else(|| state.status_error())?;
    let timer = v8::Function::new(scope, timer_callback).ok_or_else(|| state.status_error())?;
    let listener_failure_name = v8::String::new(scope, "reportCancellationListenerFailure")
        .ok_or_else(|| state.status_error())?;
    let listener_failure = v8::Function::new(scope, cancellation_listener_failure_callback)
        .ok_or_else(|| state.status_error())?;
    if bindings.set(scope, request_name.into(), request.into()) != Some(true)
        || bindings.set(scope, keybinding_name.into(), keybinding.into()) != Some(true)
        || bindings.set(scope, encode_answer_name.into(), encode_answer.into()) != Some(true)
        || bindings.set(scope, answer_tree_name.into(), answer_tree.into()) != Some(true)
        || bindings.set(scope, log_name.into(), log.into()) != Some(true)
        || bindings.set(scope, platform_name.into(), platform.into()) != Some(true)
        || bindings.set(scope, home_uri_name.into(), home_uri) != Some(true)
        || bindings.set(scope, frame_name.into(), frame.into()) != Some(true)
        || bindings.set(scope, timer_name.into(), timer.into()) != Some(true)
        || bindings.set(scope, listener_failure_name.into(), listener_failure.into()) != Some(true)
        || scope.get_current_context().global(scope).set(
            scope,
            bindings_name.into(),
            bindings.into(),
        ) != Some(true)
    {
        if state.status.load(Ordering::Acquire) != ACTIVE {
            return Err(state.status_error());
        }
        return Err(RuntimeError::fatal(
            RuntimeErrorKind::Engine,
            "could not install private native bindings",
        ));
    }

    evaluate_fixture_module(scope, state, PUBLIC_FACADE_SPECIFIER, None, true)?;
    let global = scope.get_current_context().global(scope);
    let mut callbacks = HashMap::new();
    for (kind, name) in [
        (RuntimeCallback::BufferChange, "__knotDispatchBufferChange"),
        (
            RuntimeCallback::ApplicationChange,
            "__knotDispatchApplicationChange",
        ),
        (
            RuntimeCallback::SettingChange,
            "__knotDispatchSettingChange",
        ),
        (RuntimeCallback::WatchChange, "__knotDispatchWatchChange"),
        (
            RuntimeCallback::SymbolsChange,
            "__knotDispatchSymbolsChange",
        ),
        (RuntimeCallback::EditorEvent, "__knotDispatchEditorEvent"),
        (RuntimeCallback::Timer, "__knotDispatchTimer"),
        (RuntimeCallback::Command, "__knotInvokeCommand"),
        (RuntimeCallback::CancelCommand, "__knotCancelCommand"),
        (RuntimeCallback::Tree, "__knotRequestTreeChildren"),
        (RuntimeCallback::ProviderCall, "__knotCallProvider"),
        (RuntimeCallback::CancelProvider, "__knotCancelProvider"),
        (RuntimeCallback::SurfaceCallback, "__knotSurfaceCallback"),
    ] {
        let name = v8::String::new(scope, name).ok_or_else(|| state.status_error())?;
        let function = global
            .get(scope, name.into())
            .ok_or_else(|| state.status_error())?;
        let function = v8::Local::<v8::Function>::try_from(function).map_err(|_| {
            if state.status.load(Ordering::Acquire) != ACTIVE {
                state.status_error()
            } else {
                RuntimeError::fatal(
                    RuntimeErrorKind::Engine,
                    "private runtime callback is missing",
                )
            }
        })?;
        callbacks.insert(kind, v8::Global::new(scope, function));
        if global.delete(scope, name.into()) != Some(true) {
            if state.status.load(Ordering::Acquire) != ACTIVE {
                return Err(state.status_error());
            }
            return Err(RuntimeError::fatal(
                RuntimeErrorKind::Engine,
                "private runtime callback could not be hidden",
            ));
        }
    }
    *state.callbacks.lock() = callbacks;
    Ok(())
}
