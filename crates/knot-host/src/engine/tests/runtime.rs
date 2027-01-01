use super::*;

#[test]
fn native_dispatch_callbacks_are_not_available_to_extension_code() {
    let capsule = RuntimeCapsule::new(key(201), IsolateConfig::default()).unwrap();
    let report = capsule
        .eval_script(
            r#"
        ["__knotNativeBindings", "__knotDispatchBufferChange", "__knotInvokeCommand",
         "__knotCancelCommand", "__knotRequestTreeChildren",
         "__knotCallProvider", "__knotCancelProvider", "__knotSurfaceCallback"]
            .every((name) => !Object.hasOwn(globalThis, name))
    "#,
        )
        .unwrap();
    assert_eq!(&*report.value, "true");
}

#[test]
fn process_initialization_is_idempotent() {
    initialize_unprotected();
    initialize_unprotected();
}

#[test]
fn capsule_preserves_globals_and_drains_microtasks() {
    let pool = runtime_pool(PoolConfig::single_worker());
    let runtime = key(1);
    load_phases(
        &pool,
        runtime,
        &[
            "globalThis.count = 41; Promise.resolve().then(() => count++);",
            "globalThis.seen = count;",
        ],
    );
    evaluate(&pool, runtime, ConfigPhase::PreInit)
        .wait()
        .unwrap();
    evaluate(&pool, runtime, ConfigPhase::PostInit)
        .wait()
        .unwrap();
    assert_eq!(inspect(&pool, runtime, "seen"), "42");
    pool.shutdown();
}

#[test]
fn scheduled_modules_resolve_static_imports_and_preserve_state() {
    let pool = runtime_pool(PoolConfig::single_worker());
    let runtime = key(1);
    let graph = config_graph(
        &["pre-init.js", "post-init.js"],
        &[
            (
                "counter.js",
                "export let count = 0; export function increment() { count++; }",
            ),
            (
                "pre-init.js",
                r#"
                    import { count, increment } from "./counter.js";
                    increment();
                    globalThis.firstModuleCount = count;
                "#,
            ),
            (
                "post-init.js",
                r#"
                    import { count, increment } from "./counter.js";
                    increment();
                    globalThis.secondModuleCount = count;
                "#,
            ),
        ],
    );
    pool.load_personal_config(runtime, IsolateConfig::default(), graph)
        .unwrap();
    for phase in [ConfigPhase::PreInit, ConfigPhase::PostInit] {
        evaluate(&pool, runtime, phase).wait().unwrap();
    }
    assert_eq!(
        inspect(&pool, runtime, "`${firstModuleCount}:${secondModuleCount}`"),
        "1:2"
    );
    pool.shutdown();
}

#[test]
fn stale_lifecycle_cannot_dispatch_a_buffer_change() {
    let pool = runtime_pool(PoolConfig::single_worker());
    let stale = key(48);
    pool.load(stale, IsolateConfig::default()).unwrap();
    pool.unload(stale).unwrap();
    let replacement = ExtensionKey::new(stale.extension, ExtensionLifecycleId::new(2));
    pool.load(replacement, IsolateConfig::default()).unwrap();
    assert!(matches!(
        pool.dispatch_buffer_change(
            stale,
            BufferSubscriptionId::new(1),
            BufferChange {
                buffer: BufferHandle::new(1),
                before_revision: 0,
                revision: 1,
                edits: vec![],
            },
        ),
        Err(RuntimePoolError::Scheduler(
            SchedulerError::StaleLifecycle { .. }
        ))
    ));
    pool.shutdown();
}

#[test]
fn module_failures_are_scoped_and_classified() {
    assert!(ModuleGraph::new("not a URL", "main.js", Default::default()).is_err());

    let pool = runtime_pool(PoolConfig::single_worker());
    for (index, (source, kind, message)) in [
        (
            "import 'bare-specifier';",
            RuntimeErrorKind::ModuleResolution,
            "extension import must be relative",
        ),
        (
            "import './missing.js';",
            RuntimeErrorKind::ModuleResolution,
            "package module not found",
        ),
        (
            "import { activeBuffer } from 'knot:bootstrap'; void activeBuffer;",
            RuntimeErrorKind::ModuleResolution,
            "not importable by extensions",
        ),
        (
            "import 'knot:editor';",
            RuntimeErrorKind::ModuleResolution,
            "extension import must be relative",
        ),
        (
            "export const = 1;",
            RuntimeErrorKind::Compilation,
            "SyntaxError",
        ),
        (
            "throw new Error('expected module throw');",
            RuntimeErrorKind::Rejection,
            "expected module throw",
        ),
        (
            "await Promise.reject(new Error('expected module rejection'));",
            RuntimeErrorKind::Rejection,
            "expected module rejection",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let runtime = key(1 + index as u64);
        load_phases(&pool, runtime, &[source, "globalThis.recovered = true;"]);
        let error = evaluate(&pool, runtime, ConfigPhase::PreInit)
            .wait()
            .unwrap_err();
        assert_eq!(error.kind(), kind, "{source}");
        assert!(error.message().contains(message), "{source}: {error}");
        assert_eq!(error.source(), Some("file:///config/knot/pre-init.js"));
        evaluate(&pool, runtime, ConfigPhase::PostInit)
            .wait()
            .unwrap();
        assert_eq!(inspect(&pool, runtime, "recovered"), "true");
    }
    pool.shutdown();
}

#[test]
fn exceptions_and_rejections_are_scoped_to_a_turn() {
    const SOURCE: &str = "file:///config/knot/pre-init.js";
    let pool = runtime_pool(PoolConfig::single_worker());

    let runtime = key(1);
    load_phases(
        &pool,
        runtime,
        &[
            "globalThis.afterThrow = 0; Promise.resolve().then(() => afterThrow = 1); throw new Error('expected throw')",
            "globalThis.seen = afterThrow;",
        ],
    );
    let thrown = evaluate(&pool, runtime, ConfigPhase::PreInit)
        .wait()
        .unwrap_err();
    assert_eq!(thrown.kind(), RuntimeErrorKind::Rejection);
    assert!(thrown.message().contains("expected throw"));
    assert_eq!(thrown.source(), Some(SOURCE));
    assert_eq!(thrown.line(), Some(1));
    // Where the error was created, which is what a rejection reports.
    assert_eq!(thrown.column(), Some(80));
    assert!(thrown.stack().is_some_and(|stack| stack.contains(SOURCE)));
    evaluate(&pool, runtime, ConfigPhase::PostInit)
        .wait()
        .unwrap();
    assert_eq!(inspect(&pool, runtime, "seen"), "1");

    let runtime = key(2);
    load_phases(
        &pool,
        runtime,
        &[
            "Promise.reject(new Error('expected rejection one')); Promise.reject(new Error('expected rejection two'))",
            "globalThis.recovered = true;",
        ],
    );
    let rejected = evaluate(&pool, runtime, ConfigPhase::PreInit)
        .wait()
        .unwrap_err();
    assert_eq!(rejected.kind(), RuntimeErrorKind::Rejection);
    assert!(rejected.message().contains("expected rejection one"));
    assert!(rejected.message().contains("expected rejection two"));
    assert_eq!(rejected.source(), Some(SOURCE));
    assert_eq!(rejected.line(), Some(1));
    evaluate(&pool, runtime, ConfigPhase::PostInit)
        .wait()
        .unwrap();
    assert_eq!(inspect(&pool, runtime, "recovered"), "true");
    pool.shutdown();
}

#[test]
fn external_utf16_storage_is_retained_until_isolate_disposal() {
    let text: Arc<[u16]> = "héllo".encode_utf16().collect::<Vec<_>>().into();
    let weak = Arc::downgrade(&text);
    let first = RuntimeCapsule::new(key(1), IsolateConfig::default()).unwrap();
    let second = RuntimeCapsule::new(key(2), IsolateConfig::default()).unwrap();
    first
        .hold_external_utf16("held", Arc::clone(&text))
        .unwrap();
    second
        .hold_external_utf16("held", Arc::clone(&text))
        .unwrap();
    drop(text);
    assert_eq!(weak.strong_count(), 2);
    assert_eq!(&*first.eval_script("held").unwrap().value, "héllo");
    first.dispose();
    assert_eq!(weak.strong_count(), 1);
    second.dispose();
    assert!(weak.upgrade().is_none());
}

#[test]
fn pooled_capsule_moves_between_workers_and_retains_state() {
    enum Work {
        Execute {
            capsule: Arc<RuntimeCapsule>,
            source: &'static str,
            result: mpsc::Sender<ExecutionReport>,
        },
        Block {
            started: mpsc::Sender<ThreadId>,
            release: mpsc::Receiver<()>,
        },
    }

    initialize_unprotected();
    let pool = SchedulerPool::new(
        PoolConfig::with_manual_timers(NonZeroUsize::new(2).unwrap()),
        |turn: Turn<Work>| match turn.work {
            Work::Execute {
                capsule,
                source,
                result,
            } => {
                result.send(capsule.eval_script(source).unwrap()).unwrap();
                TurnOutcome::Completed {
                    settled: turn.root.into_iter().collect(),
                }
            }
            Work::Block { started, release } => {
                started.send(std::thread::current().id()).unwrap();
                release.recv_timeout(TEST_WAIT).unwrap();
                TurnOutcome::Completed {
                    settled: turn.root.into_iter().collect(),
                }
            }
        },
    );
    let handle = pool.handle();
    let capsule = Arc::new(RuntimeCapsule::new(key(1), IsolateConfig::default()).unwrap());
    for admitted in [key(1), key(2), key(3)] {
        handle.admit(admitted).unwrap();
        handle.finish_loading(admitted, Ok(())).unwrap();
    }

    let (first_sender, first_result) = mpsc::channel();
    let (_, mut first_completion) = handle
        .enqueue_root(
            key(1),
            Work::Execute {
                capsule: Arc::clone(&capsule),
                source: "globalThis.count = 1; count",
                result: first_sender,
            },
        )
        .unwrap();
    let first_worker = first_result.recv_timeout(TEST_WAIT).unwrap().worker;
    assert_eq!(
        recv_bounded(&mut first_completion).unwrap(),
        CompletionOutcome::Completed
    );

    let mut blockers: Vec<_> = [key(2), key(3)]
        .into_iter()
        .map(|key| {
            let (started_sender, started) = mpsc::channel();
            let (release, release_receiver) = mpsc::channel();
            let (_, completion) = handle
                .enqueue_root(
                    key,
                    Work::Block {
                        started: started_sender,
                        release: release_receiver,
                    },
                )
                .unwrap();
            (started, release, completion)
        })
        .collect();
    let blocker_workers: Vec<_> = blockers
        .iter()
        .map(|(started, _, _)| started.recv_timeout(TEST_WAIT).unwrap())
        .collect();
    assert_eq!(
        blocker_workers
            .iter()
            .copied()
            .collect::<HashSet<_>>()
            .len(),
        2
    );
    let free_index = blocker_workers
        .iter()
        .position(|worker| *worker != first_worker)
        .unwrap();
    blockers[free_index].1.send(()).unwrap();
    assert_eq!(
        recv_bounded(&mut blockers[free_index].2).unwrap(),
        CompletionOutcome::Completed
    );

    let (second_sender, second_result) = mpsc::channel();
    let (_, mut second_completion) = handle
        .enqueue_root(
            key(1),
            Work::Execute {
                capsule: Arc::clone(&capsule),
                source: "++count",
                result: second_sender,
            },
        )
        .unwrap();
    let second = second_result.recv_timeout(TEST_WAIT).unwrap();
    assert_ne!(second.worker, first_worker);
    assert_eq!(&*second.value, "2");
    assert_eq!(
        recv_bounded(&mut second_completion).unwrap(),
        CompletionOutcome::Completed
    );

    blockers[1 - free_index].1.send(()).unwrap();
    assert_eq!(
        recv_bounded(&mut blockers[1 - free_index].2).unwrap(),
        CompletionOutcome::Completed
    );
    pool.shutdown();
}

#[test]
fn movement_stress_alternates_workers_before_disposal() {
    type Command = Option<(&'static str, mpsc::Sender<ExecutionReport>)>;

    let capsule = Arc::new(RuntimeCapsule::new(key(1), IsolateConfig::default()).unwrap());
    capsule.eval_script("globalThis.count = 0").unwrap();
    let mut workers = Vec::new();
    for index in 0..2 {
        let (sender, receiver) = mpsc::channel::<Command>();
        let capsule = Arc::clone(&capsule);
        let worker = std::thread::Builder::new()
            .name(format!("knot-movement-stress-{index}"))
            .spawn(move || {
                while let Some((source, result)) = receiver.recv_timeout(TEST_WAIT).unwrap() {
                    result.send(capsule.eval_script(source).unwrap()).unwrap();
                }
            })
            .unwrap();
        workers.push((sender, worker));
    }

    let mut worker_ids = HashSet::new();
    for index in 0..500 {
        let (result_sender, result) = mpsc::channel();
        workers[index % 2]
            .0
            .send(Some(("++count", result_sender)))
            .unwrap();
        worker_ids.insert(result.recv_timeout(TEST_WAIT).unwrap().worker);
    }
    assert_eq!(worker_ids.len(), 2);
    assert_eq!(&*capsule.eval_script("count").unwrap().value, "500");
    for (sender, worker) in workers {
        sender.send(None).unwrap();
        worker.join().unwrap();
    }
    capsule.dispose();
    assert_eq!(
        capsule.eval_script("count").unwrap_err().kind(),
        RuntimeErrorKind::Disposed
    );
}

#[test]
fn independent_isolates_execute_javascript_concurrently() {
    let pool = runtime_pool(PoolConfig::with_manual_timers(
        NonZeroUsize::new(2).unwrap(),
    ));
    let first = key(1);
    let second = key(2);
    load_phases(
        &pool,
        first,
        &["__knotTestBarrier(); globalThis.done = true;"],
    );
    load_phases(
        &pool,
        second,
        &["__knotTestBarrier(); globalThis.done = true;"],
    );
    let barrier = Arc::new(TestGate::default());
    pool.capsule(first)
        .unwrap()
        .install_test_barrier(Arc::clone(&barrier));
    pool.capsule(second)
        .unwrap()
        .install_test_barrier(Arc::clone(&barrier));

    let first_execution = evaluate(&pool, first, ConfigPhase::PreInit);
    let second_execution = evaluate(&pool, second, ConfigPhase::PreInit);
    let first_report = first_execution.wait().unwrap();
    let second_report = second_execution.wait().unwrap();
    assert_ne!(first_report.worker, second_report.worker);
    assert_eq!(inspect(&pool, first, "done"), "true");
    assert_eq!(inspect(&pool, second, "done"), "true");
    assert!(!barrier.timed_out.load(Ordering::Acquire));
    pool.shutdown();
}

#[test]
fn command_arguments_reject_non_json_values_before_dispatch() {
    let pool = runtime_pool(PoolConfig::single_worker());
    let runtime = key(58);
    pool.execute_fixture_module(
        runtime,
        "file:///fixtures/invalid-command-arguments.js",
        r#"
            import * as knot from "knot"; const { commands } = knot;
            const cyclic = {};
            cyclic.self = cyclic;
            for (const value of [NaN, () => {}, cyclic]) {
              let rejected = false;
              try {
                await commands.invoke("knot.fixture.missing", value);
              } catch (error) {
                rejected = error instanceof TypeError;
              }
              if (!rejected) throw new Error("invalid command arguments were accepted");
            }
        "#,
    )
    .unwrap()
    .wait()
    .unwrap();
    assert!(
        pool.receive_request_timeout(Duration::from_millis(20))
            .is_none()
    );
    pool.shutdown();
}

#[test]
fn forced_termination_is_fatal_and_does_not_poison_a_neighbor() {
    let pool = runtime_pool(PoolConfig::with_manual_timers(
        NonZeroUsize::new(2).unwrap(),
    ));
    let runaway = key(1);
    let neighbor = key(2);
    load_phases(&pool, runaway, &["__knotTestEntered(); while (true) {}"]);
    load_neighbor(&pool, neighbor);
    let (entered_sender, entered) = mpsc::channel();
    pool.capsule(runaway)
        .unwrap()
        .install_test_entered_signal(entered_sender);
    let retained: Arc<[u16]> = "worker-owned".encode_utf16().collect::<Vec<_>>().into();
    let retained_weak = Arc::downgrade(&retained);
    pool.capsule(runaway)
        .unwrap()
        .hold_external_utf16("held", retained)
        .unwrap();
    let termination = pool.termination_handle(runaway).unwrap();
    let execution = evaluate(&pool, runaway, ConfigPhase::PreInit);
    entered.recv_timeout(Duration::from_secs(1)).unwrap();
    assert!(termination.terminate());
    let error = execution.wait().unwrap_err();
    assert_eq!(error.kind(), RuntimeErrorKind::Terminated);
    assert!(retained_weak.upgrade().is_none());
    assert!(neighbor_answers(&pool, neighbor));
    assert!(
        pool.evaluate_personal_config_phase(runaway, ConfigPhase::PreInit)
            .is_err()
    );
    pool.shutdown();
}

#[test]
fn unload_terminates_running_javascript_before_disposal() {
    let pool = runtime_pool(PoolConfig::single_worker());
    let runtime = key(1);
    load_phases(
        &pool,
        runtime,
        &["__knotTestEntered(); while (true) {}", "1"],
    );
    let (entered_sender, entered) = mpsc::channel();
    pool.capsule(runtime)
        .unwrap()
        .install_test_entered_signal(entered_sender);
    let execution = evaluate(&pool, runtime, ConfigPhase::PreInit);
    let queued = evaluate(&pool, runtime, ConfigPhase::PostInit);
    entered.recv_timeout(Duration::from_secs(1)).unwrap();
    let started = Instant::now();
    pool.unload(runtime).unwrap();
    assert!(started.elapsed() < Duration::from_secs(1));
    let error = execution.wait().unwrap_err();
    assert_eq!(error.kind(), RuntimeErrorKind::Terminated);
    assert_eq!(
        queued.wait().unwrap_err().kind(),
        RuntimeErrorKind::Cancelled
    );
    assert!(
        pool.evaluate_personal_config_phase(runtime, ConfigPhase::PostInit)
            .is_err()
    );
    pool.shutdown();
}

#[test]
fn unload_releases_external_state_before_returning() {
    let pool = runtime_pool(PoolConfig::single_worker());
    let runtime = key(1);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    let text: Arc<[u16]> = "retained".encode_utf16().collect::<Vec<_>>().into();
    let weak = Arc::downgrade(&text);
    pool.capsule(runtime)
        .unwrap()
        .hold_external_utf16("held", Arc::clone(&text))
        .unwrap();
    drop(text);
    assert_eq!(weak.strong_count(), 1);
    pool.unload(runtime).unwrap();
    assert!(weak.upgrade().is_none());
    pool.shutdown();
}

#[test]
fn stale_unload_cannot_dispose_a_replacement_lifecycle() {
    let pool = runtime_pool(PoolConfig::single_worker());
    let old = key(1);
    let replacement = ExtensionKey::new(old.extension, ExtensionLifecycleId::new(2));
    pool.load(old, IsolateConfig::default()).unwrap();
    pool.unload(old).unwrap();
    load_neighbor(&pool, replacement);

    assert!(matches!(
        pool.unload(old),
        Err(RuntimePoolError::Scheduler(
            SchedulerError::StaleLifecycle { .. }
        ))
    ));
    assert!(neighbor_answers(&pool, replacement));
    pool.shutdown();
}

fn used_heap(pool: &RuntimePool, runtime: ExtensionKey) -> usize {
    pool.heap_usage()
        .into_iter()
        .find(|(key, _)| *key == runtime)
        .and_then(|(_, usage)| usage)
        .expect("an idle isolate reports its heap")
        .used
}

#[test]
fn startup_garbage_is_released_once_the_package_settles() {
    let pool = runtime_pool(PoolConfig::single_worker());
    let runtime = key(1);
    let graph = package_graph(
        "file:///extensions/%40example/burst/",
        "main.js",
        &[(
            "main.js",
            "{ const a = []; for (let i = 0; i < 100000; i++) a.push({ i, s: 'x' + i }); } await Promise.resolve(); globalThis.kept = 'kept';",
        )],
    );
    pool.load_package(runtime, IsolateConfig::default(), graph)
        .unwrap()
        .wait()
        .unwrap();
    // The burst allocates about 9 MiB that no turn would otherwise collect.
    assert!(used_heap(&pool, runtime) < 2 * 1024 * 1024);
    assert_eq!(inspect(&pool, runtime, "kept"), "kept");
    pool.shutdown();
}

#[test]
fn a_long_allocating_turn_runs_normally_and_its_garbage_is_released() {
    let pool = runtime_pool(PoolConfig::single_worker());
    let runtime = key(1);
    load_with_script_command(
        &pool,
        runtime,
        IsolateConfig::default(),
        "file:///fixtures/long.js",
        "",
    )
    .wait()
    .unwrap();
    let rounds = run(
        &pool,
        runtime,
        "const start = Date.now(); let rounds = 0;
             while (Date.now() - start < 150) {
               const a = []; for (let i = 0; i < 20000; i++) a.push({ i, s: 'x' + i });
               rounds++;
             }
             globalThis.rounds = rounds; rounds > 0 ? 'done' : 'none'",
    );
    assert_eq!(rounds, "done");
    assert!(used_heap(&pool, runtime) < 2 * 1024 * 1024);
    assert_eq!(inspect(&pool, runtime, "rounds > 0"), "true");
    pool.shutdown();
}

/// Polls `future` once with a waker that does nothing.
fn poll_once<F: Future + Unpin>(future: &mut F) -> std::task::Poll<F::Output> {
    std::pin::Pin::new(future).poll(&mut std::task::Context::from_waker(std::task::Waker::noop()))
}

#[test]
fn executions_keep_waiting_for_completion_after_their_result_closes() {
    let (completion_sender, completion) = tokio::sync::oneshot::channel();
    let (_, result) = tokio::sync::oneshot::channel();
    let mut execution = RuntimeExecution {
        result: Some(result),
        completion,
    };
    assert!(poll_once(&mut execution).is_pending());
    assert!(poll_once(&mut execution).is_pending());
    completion_sender
        .send(CompletionOutcome::Cancelled)
        .unwrap();
    let std::task::Poll::Ready(Err(error)) = poll_once(&mut execution) else {
        panic!("a cancelled execution fails");
    };
    assert_eq!(error.kind, RuntimeErrorKind::Cancelled);

    let (completion_sender, completion) = tokio::sync::oneshot::channel();
    let (_, result) = tokio::sync::oneshot::channel();
    let mut command = RuntimeCommandExecution {
        result: Some(result),
        completion,
    };
    assert!(poll_once(&mut command).is_pending());
    assert!(poll_once(&mut command).is_pending());
    completion_sender
        .send(CompletionOutcome::Cancelled)
        .unwrap();
    assert!(matches!(
        poll_once(&mut command),
        std::task::Poll::Ready(Ok(CommandOutcome::Cancelled))
    ));

    let (completion_sender, completion) = tokio::sync::oneshot::channel();
    let (_, result) = tokio::sync::oneshot::channel::<Result<(), RuntimeError>>();
    let mut provider = RuntimeProviderExecution {
        result: Some(result),
        completion,
        cancellation: None,
    };
    assert!(poll_once(&mut provider).is_pending());
    assert!(poll_once(&mut provider).is_pending());
    completion_sender
        .send(CompletionOutcome::Cancelled)
        .unwrap();
    let std::task::Poll::Ready(Err(error)) = poll_once(&mut provider) else {
        panic!("a cancelled provider request fails");
    };
    assert_eq!(error.kind, RuntimeErrorKind::Cancelled);
}

#[test]
fn panic_while_holding_capsule_locks_disposes_cleanly_and_spares_neighbor() {
    let timers = crate::timers::ManualTimers::new();
    let failed = key(310);
    let neighbor = key(311);
    let pool = runtime_pool_panicking_in(
        failed,
        PoolConfig::new(NonZeroUsize::new(2).unwrap(), Arc::new(timers.clone())),
    );
    load_phases(&pool, failed, &["1"]);
    load_with_script_command(
        &pool,
        neighbor,
        IsolateConfig::default(),
        "file:///fixtures/neighbor.js",
        "",
    )
    .wait()
    .unwrap();
    let mut inbox = pool.take_event_inbox().unwrap();

    run(
        &pool,
        neighbor,
        "globalThis.ticked = false; setTimeout(() => { globalThis.ticked = true; }, 10);",
    );

    let capsule = pool.capsule(failed).unwrap();
    let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _data = capsule.data.lock();
        let _active = capsule.local_state.active.lock();
        let _pending = capsule.local_state.pending.lock();
        let _timers = capsule.local_state.timers.lock();
        let _rejections = capsule.local_state.rejections.lock();
        let _callbacks = capsule.local_state.callbacks.lock();
        let _running_task = capsule.local_state.running_task.lock();
        panic!("simulated panic while holding capsule locks");
    }));
    assert!(panicked.is_err());

    let execution = evaluate(&pool, failed, ConfigPhase::PreInit);
    assert!(execution.wait().is_err());
    assert!(matches!(
        inbox.receive_timeout(Duration::from_secs(1)),
        Some(EngineEvent::LifecycleEnded {
            key,
            reason: LifecycleEnd::Failed(_),
        }) if key == failed
    ));
    assert!(pool.capsule(failed).is_err());
    assert_eq!(capsule.status.load(Ordering::Acquire), DISPOSED);

    assert_eq!(run(&pool, neighbor, "6 * 7"), "42");
    timers.advance(Duration::from_millis(10));
    assert_eq!(run(&pool, neighbor, "String(globalThis.ticked)"), "true");
    pool.shutdown();
}

#[test]
fn public_facade_is_semantic_and_private_bindings_are_hidden() {
    let pool = runtime_pool(PoolConfig::single_worker());
    let runtime = key(1);
    pool.execute_fixture_module(
        runtime,
        "file:///fixtures/facade.js",
        r#"
            import * as knot from "knot";
            if (typeof Deno !== "undefined") throw new Error("Deno is exposed");
            if (typeof globalThis.__knotNativeBindings !== "undefined") {
                throw new Error("private native bindings are exposed");
            }
            if (Object.keys(knot).sort().join(",") !== "buffers,commands,completion,completionContract,decorations,diff,documents,editor,errorCode,files,folderConfig,history,homeUri,icons,isGone,keymaps,languages,menus,pasteContract,platform,processes,recovery,settings,storage,terminals,themes,uris,utf8Length,web,windows,workbench,workspaces") {
                throw new Error("unexpected public exports");
            }
            if (!Object.isFrozen(knot.editor) || !Object.isFrozen(knot.commands) || !Object.isFrozen(knot.workbench) || !Object.isFrozen(knot.storage)) {
                throw new Error("facade objects are mutable");
            }
            if (!Object.isFrozen(knot.files) || Object.keys(knot.files).sort().join(",") !== "copy,createDirectory,createFile,delete,isIgnored,list,onIndexChanged,readText,rename,reveal,search,searchText,stat,watch,writeText") {
                throw new Error("unexpected files facade");
            }
            if (Object.keys(knot.storage).sort().join(",") !== "delete,list,read,write") {
                throw new Error("storage facade is incomplete");
            }
            if (!Object.isFrozen(knot.recovery) || Object.keys(knot.recovery).sort().join(",") !== "list,release,restore,retain") {
                throw new Error("recovery facade is incomplete");
            }
            if (!Object.isFrozen(knot.settings) || Object.keys(knot.settings).sort().join(",") !== "define,get,observe,reset,set") {
                throw new Error("settings facade is incomplete");
            }
            if (!Object.isFrozen(knot.themes) || Object.keys(knot.themes).sort().join(",") !== "defineColor,get,list,register") {
                throw new Error("themes facade is incomplete");
            }
            if (!Object.isFrozen(knot.icons) || Object.keys(knot.icons).sort().join(",") !== "associate,define,listPacks,override,registerPack") {
                throw new Error("icons facade is incomplete");
            }
            if (!Object.isFrozen(knot.decorations) || Object.keys(knot.decorations).join(",") !== "createSource") {
                throw new Error("decorations facade is incomplete");
            }
            if (!Object.isFrozen(knot.menus) || Object.keys(knot.menus).join(",") !== "add") {
                throw new Error("menus facade is incomplete");
            }
            if (!Object.isFrozen(knot.keymaps) || Object.keys(knot.keymaps).sort().join(",") !== "bind,bindText,getPreset,listPresets,registerPreset,unbind,unbindText") {
                throw new Error("keymaps facade is incomplete");
            }
            if (!["macos", "windows", "linux"].includes(knot.platform)) {
                throw new Error("platform is missing");
            }
            if (knot.homeUri !== null && !(typeof knot.homeUri === "string" && knot.homeUri.startsWith("file:"))) {
                throw new Error("homeUri is neither a file URI nor null");
            }
            if (typeof knot.editor.activeBuffer !== "function"
                || typeof knot.commands.invalidArguments !== "function"
                || typeof knot.commands.invoke !== "function"
                || typeof knot.commands.register !== "function"
                || typeof knot.workbench.registerView !== "function") {
                throw new Error("facade shape is incomplete");
            }
        "#,
    )
    .unwrap()
    .wait()
    .unwrap();

    let unsupported_runtime = key(2);
    let unsupported = pool
        .execute_fixture_module(
            unsupported_runtime,
            "file:///fixtures/unsupported.js",
            r#"
                import * as knot from "knot"; const { workbench } = knot;
                await workbench.writeClipboardText("wait");
            "#,
        )
        .unwrap();
    let request = pool.receive_request().unwrap();
    pool.respond(HostResponse {
        key: unsupported_runtime,
        id: request.id,
        result: Err(test_failure("UnsupportedOperation")),
    })
    .unwrap();
    let unsupported = unsupported.wait().unwrap_err();
    assert_eq!(unsupported.kind(), RuntimeErrorKind::Rejection);
    assert!(unsupported.message().contains("UnsupportedOperation"));
    pool.shutdown();
}
