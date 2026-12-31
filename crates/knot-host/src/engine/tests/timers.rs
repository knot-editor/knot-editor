use super::*;

fn timer_pool() -> (RuntimePool, crate::timers::ManualTimers, ExtensionKey) {
    let timers = crate::timers::ManualTimers::new();
    let pool = RuntimePool::new(PoolConfig::new(NonZeroUsize::MIN, Arc::new(timers.clone())));
    let runtime = key(300);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    pool.execute(runtime, "file:///timers/log.js", "globalThis.log = [];")
        .unwrap()
        .wait()
        .unwrap();
    (pool, timers, runtime)
}

fn take_log(pool: &RuntimePool, runtime: ExtensionKey) -> String {
    run(pool, runtime, "log.splice(0).join(' ')")
}

#[test]
fn timers_fire_in_deadline_order_with_node_delay_coercion() {
    let (pool, timers, runtime) = timer_pool();
    run(
        &pool,
        runtime,
        "function note(label) { log.push(label); }
         setTimeout(note, 20, 'late');
         setTimeout(note, 10, 'first');
         setTimeout(note, 10, 'second');
         setTimeout(note, -5, 'negative');
         setTimeout(note, 2 ** 31, 'huge');
         setTimeout(note, 'soon', 'nan');
         globalThis.self = setTimeout(function () { log.push(this === self); }, 1);",
    );
    assert_eq!(take_log(&pool, runtime), "");
    timers.advance(Duration::from_millis(1));
    assert_eq!(take_log(&pool, runtime), "negative huge nan true");
    timers.advance(Duration::from_millis(9));
    assert_eq!(take_log(&pool, runtime), "first second");
    timers.advance(Duration::from_millis(10));
    assert_eq!(take_log(&pool, runtime), "late");
    pool.shutdown();
}

#[test]
fn an_invocation_awaiting_its_own_timer_does_not_block_the_isolate() {
    let (pool, timers, runtime) = timer_pool();
    let parked = pool
        .execute(
            runtime,
            "file:///timers/parked.js",
            "(async () => { await new Promise((resolve) => setTimeout(resolve, 10)); log.push('woke'); return 'done'; })()",
        )
        .unwrap();
    // Other work runs while the invocation waits for its timer.
    assert_eq!(run(&pool, runtime, "log.push('meanwhile'); 1"), "1");
    timers.advance(Duration::from_millis(10));
    assert_eq!(&*parked.wait().unwrap().value, "done");
    assert_eq!(take_log(&pool, runtime), "meanwhile woke");
    pool.shutdown();
}

#[test]
fn a_package_awaiting_its_own_timer_at_top_level_lets_other_work_run() {
    let timers = crate::timers::ManualTimers::new();
    let pool = RuntimePool::new(PoolConfig::new(NonZeroUsize::MIN, Arc::new(timers.clone())));
    let runtime = key(301);
    let graph = package_graph(
        "file:///extensions/%40example/waits/",
        "main.js",
        &[(
            "main.js",
            "globalThis.log = ['started']; await new Promise((resolve) => setTimeout(resolve, 10)); log.push('loaded');",
        )],
    );
    let loading = pool
        .load_package(runtime, IsolateConfig::default(), graph)
        .unwrap();
    // Other work runs while the evaluation waits for its timer.
    assert_eq!(run(&pool, runtime, "log.push('meanwhile'); 1"), "1");
    timers.advance(Duration::from_millis(10));
    loading.wait().unwrap();
    assert_eq!(take_log(&pool, runtime), "started meanwhile loaded");
    pool.shutdown();
}

#[test]
fn a_rejecting_timer_callback_leaves_the_isolate_and_parked_invocations_running() {
    let (pool, timers, runtime) = timer_pool();
    let parked = pool
        .execute(
            runtime,
            "file:///timers/parked.js",
            "(async () => { await new Promise((resolve) => setTimeout(resolve, 20)); return 'still here'; })()",
        )
        .unwrap();
    run(
        &pool,
        runtime,
        "setTimeout(async () => { throw new Error('timer failure'); }, 10);",
    );
    timers.advance(Duration::from_millis(10));
    assert_eq!(run(&pool, runtime, "'alive'"), "alive");
    timers.advance(Duration::from_millis(10));
    assert_eq!(&*parked.wait().unwrap().value, "still here");
    pool.shutdown();
}

#[test]
fn unloading_cancels_every_outstanding_invocation() {
    let (pool, _timers, runtime) = timer_pool();
    let source = "(async () => { await new Promise((resolve) => setTimeout(resolve, 1000)); })()";
    let first = pool
        .execute(runtime, "file:///timers/first.js", source)
        .unwrap();
    let second = pool
        .execute(runtime, "file:///timers/second.js", source)
        .unwrap();
    assert_eq!(run(&pool, runtime, "1"), "1");
    pool.unload(runtime).unwrap();
    for execution in [first, second] {
        assert_eq!(
            execution.wait().unwrap_err().kind(),
            RuntimeErrorKind::Cancelled
        );
    }
    pool.shutdown();
}

#[test]
fn termination_fails_every_outstanding_invocation_with_its_cause() {
    let (pool, _timers, runtime) = timer_pool();
    let source = "(async () => { await new Promise((resolve) => setTimeout(resolve, 1000)); })()";
    let first = pool
        .execute(runtime, "file:///timers/first.js", source)
        .unwrap();
    let second = pool
        .execute(runtime, "file:///timers/second.js", source)
        .unwrap();
    assert_eq!(run(&pool, runtime, "1"), "1");
    assert!(pool.termination_handle(runtime).unwrap().terminate());
    for execution in [first, second] {
        assert_eq!(
            execution.wait().unwrap_err().kind(),
            RuntimeErrorKind::Terminated
        );
    }
    pool.shutdown();
}

#[test]
fn refresh_restarts_the_delay_and_reactivates_a_fired_timeout() {
    let (pool, timers, runtime) = timer_pool();
    run(
        &pool,
        runtime,
        "globalThis.timeout = setTimeout(() => log.push('fired'), 10);",
    );
    timers.advance(Duration::from_millis(6));
    run(&pool, runtime, "timeout.refresh() === timeout");
    timers.advance(Duration::from_millis(6));
    assert_eq!(take_log(&pool, runtime), "");
    timers.advance(Duration::from_millis(4));
    assert_eq!(take_log(&pool, runtime), "fired");

    run(&pool, runtime, "timeout.refresh();");
    timers.advance(Duration::from_millis(10));
    assert_eq!(take_log(&pool, runtime), "fired");

    run(&pool, runtime, "clearTimeout(timeout); timeout.refresh();");
    timers.advance(Duration::from_millis(10));
    assert_eq!(take_log(&pool, runtime), "");
    assert_eq!(timers.pending(), 0);
    pool.shutdown();
}

#[test]
fn numeric_ids_clear_timeouts_and_intervals_interchangeably() {
    let (pool, timers, runtime) = timer_pool();
    assert_eq!(
        run(
            &pool,
            runtime,
            "var a = setTimeout(() => log.push('a'), 1);
             var b = setInterval(() => log.push('b'), 1);
             var c = setTimeout(() => log.push('c'), 1);
             clearInterval(+a);
             clearTimeout(String(+b));
             c.close();
             typeof +a === 'number' && +a !== +b && a.hasRef() && !a.unref().hasRef()",
        ),
        "true"
    );
    timers.advance(Duration::from_millis(1));
    assert_eq!(take_log(&pool, runtime), "");
    assert_eq!(timers.pending(), 0);
    pool.shutdown();
}

#[test]
fn intervals_wait_again_after_their_callback_so_ticks_never_stack() {
    let (pool, timers, runtime) = timer_pool();
    run(
        &pool,
        runtime,
        "var ticks = 0;
         globalThis.interval = setInterval(() => {
           log.push(++ticks);
           if (ticks === 3) clearInterval(interval);
         }, 10);",
    );
    timers.advance(Duration::from_millis(35));
    assert_eq!(take_log(&pool, runtime), "1");
    timers.advance(Duration::from_millis(9));
    assert_eq!(take_log(&pool, runtime), "");
    timers.advance(Duration::from_millis(1));
    assert_eq!(take_log(&pool, runtime), "2");
    timers.advance(Duration::from_millis(10));
    assert_eq!(take_log(&pool, runtime), "3");
    assert_eq!(timers.pending(), 0);
    pool.shutdown();
}

#[test]
fn a_callback_clears_a_timer_whose_expiry_is_already_queued() {
    let (pool, timers, runtime) = timer_pool();
    run(
        &pool,
        runtime,
        "setTimeout(() => { log.push('first'); clearTimeout(second); }, 5);
         var second = setTimeout(() => log.push('second'), 5);",
    );
    timers.advance(Duration::from_millis(5));
    assert_eq!(take_log(&pool, runtime), "first");
    pool.shutdown();
}

#[test]
fn immediates_run_as_later_roots_without_time_passing() {
    let (pool, _timers, runtime) = timer_pool();
    run(
        &pool,
        runtime,
        "setImmediate((a, b) => log.push(a + b), 'im', 'mediate');
         var cancelled = setImmediate(() => log.push('cancelled'));
         clearTimeout(cancelled);
         clearImmediate(cancelled);
         log.push('sync');",
    );
    assert_eq!(take_log(&pool, runtime), "sync immediate");
    pool.shutdown();
}

#[test]
fn timer_failures_are_isolated_from_later_callbacks() {
    let (pool, timers, runtime) = timer_pool();
    run(
        &pool,
        runtime,
        "setTimeout(() => { throw new Error('sync boom'); }, 1);
         setTimeout(async () => { await null; throw new Error('async boom'); }, 1);
         setTimeout(() => log.push('survived'), 1);",
    );
    timers.advance(Duration::from_millis(1));
    assert_eq!(take_log(&pool, runtime), "survived");
    assert_eq!(
        run(
            &pool,
            runtime,
            "try { setTimeout(42); } catch (error) { error instanceof TypeError && error.code }"
        ),
        "ERR_INVALID_ARG_TYPE"
    );
    pool.shutdown();
}

#[test]
fn unloading_cancels_every_timer() {
    let (pool, timers, runtime) = timer_pool();
    run(
        &pool,
        runtime,
        "setTimeout(() => {}, 10); setInterval(() => {}, 10);",
    );
    assert_eq!(timers.pending(), 2);
    pool.unload(runtime).unwrap();
    assert_eq!(timers.pending(), 0);
    timers.advance(Duration::from_millis(10));
    pool.shutdown();
}

#[test]
fn a_failing_callback_is_logged_with_package_task_position_and_stack() {
    #[derive(Clone, Default)]
    struct Captured(Arc<std::sync::Mutex<Vec<u8>>>);
    impl std::io::Write for Captured {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let captured = Captured::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer({
            let captured = captured.clone();
            move || captured.clone()
        })
        .with_ansi(false)
        .finish();
    // Pool workers run on their own threads, so the subscriber is global; no
    // other test installs one.
    tracing::subscriber::set_global_default(subscriber).unwrap();
    {
        let timers = crate::timers::ManualTimers::new();
        let pool = RuntimePool::new(PoolConfig::new(NonZeroUsize::MIN, Arc::new(timers.clone())));
        let runtime = key(301);
        pool.load(
            runtime,
            IsolateConfig::named("@scope/failing", "Failing Package"),
        )
        .unwrap();
        // The failure is reported while another invocation awaits.
        let parked = pool
            .execute(
                runtime,
                "file:///timers/parked.js",
                "(async () => { await new Promise((resolve) => setTimeout(resolve, 2)); return 'parked'; })()",
            )
            .unwrap();
        run(
            &pool,
            runtime,
            "setTimeout(async function explode() { throw new Error('timer boom'); }, 1);",
        );
        timers.advance(Duration::from_millis(1));
        // A later root queues behind the failed callback.
        run(&pool, runtime, "0");
        timers.advance(Duration::from_millis(1));
        assert_eq!(&*parked.wait().unwrap().value, "parked");
        pool.shutdown();
    }
    let text = String::from_utf8(captured.0.lock().unwrap().clone()).unwrap();
    assert!(text.contains("ERROR knot::extensions"), "{text}");
    assert!(text.contains("timer boom"), "{text}");
    assert!(
        text.contains(r#"package="Failing Package (@scope/failing)""#),
        "{text}"
    );
    assert!(text.contains("timer callback failed"), "{text}");
    assert!(text.contains(".explode (file:///timers/run.js"), "{text}");
}
