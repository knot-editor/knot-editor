use super::*;

#[test]
fn heap_exhaustion_at_host_boundaries_child() {
    if std::env::var_os("KNOT_RUN_HOST_BOUNDARY_OOM_PROBE").is_none() {
        return;
    }
    use knot_protocol::declarations::{DeclaredResponse, EncodedValue};

    let pool = RuntimePool::new(PoolConfig::with_manual_timers(
        NonZeroUsize::new(2).unwrap(),
    ));
    let call_exhausted = key(320);
    let response_exhausted = key(321);
    let return_exhausted = key(322);
    let neighbor = key(323);
    let limit = IsolateConfig::with_heap_limit(16 * 1024 * 1024);

    pool.load(call_exhausted, limit.clone()).unwrap();
    pool.load(response_exhausted, limit.clone()).unwrap();
    pool.load(return_exhausted, limit).unwrap();
    pool.load(neighbor, IsolateConfig::default()).unwrap();
    let mut inbox = pool.take_event_inbox().unwrap();

    let mut oom_ended = HashSet::new();
    fn record_event(
        event: EngineEvent,
        oom_ended: &mut HashSet<ExtensionKey>,
    ) -> Option<HostRequest> {
        match event {
            EngineEvent::Request(request) => Some(request),
            EngineEvent::LifecycleEnded {
                key,
                reason: LifecycleEnd::Failed(failure),
            } => {
                assert_eq!(
                    failure.cause(),
                    FailureCause::OutOfMemory,
                    "{key:?}: {failure:?}"
                );
                oom_ended.insert(key);
                None
            }
            EngineEvent::LifecycleEnded { key, reason } => {
                panic!("unexpected lifecycle end for {key:?}: {reason:?}");
            }
        }
    }

    // 1. Heap exhaustion while host calls are in flight and issuing new ones.
    let call_execution = pool
        .execute_fixture_module(
            call_exhausted,
            "file:///fixtures/call-oom.js",
            r#"
                import { workbench } from "knot";
                const pending = [workbench.readClipboardText()];
                const chunks = [];
                while (true) {
                  const text = `${chunks.length}:` + "0123456789abcdef".repeat(4096);
                  chunks.push({ text });
                  pending.push(workbench.readClipboardText());
                }
            "#,
        )
        .unwrap();
    assert_eq!(
        call_execution.wait().unwrap_err().kind(),
        RuntimeErrorKind::HeapLimitExceeded
    );

    // 2. Heap exhaustion while marshalling a host response back into V8.
    let response_execution = pool
        .execute_fixture_module(
            response_exhausted,
            "file:///fixtures/response-oom.js",
            r#"
                import { workbench } from "knot";
                const text = await workbench.readClipboardText();
                globalThis.length = text.length;
            "#,
        )
        .unwrap();
    let mut response_request = None;
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if let Some(event) = inbox.receive_timeout(Duration::from_millis(100))
            && let Some(request) = record_event(event, &mut oom_ended)
            && request.extension == response_exhausted.extension
        {
            response_request = Some(request);
            break;
        }
    }
    let request = response_request.expect("response_exhausted must issue readClipboardText");
    pool.respond(HostResponse {
        extension: response_exhausted.extension,
        lifecycle: response_exhausted.lifecycle,
        id: request.id,
        result: Ok(DeclaredResponse {
            operation: "readClipboardText",
            result: Ok(Ok(EncodedValue::Json(serde_json::Value::String(
                "x".repeat(16 * 1024 * 1024),
            )))),
        }),
    })
    .unwrap();
    assert_eq!(
        response_execution.wait().unwrap_err().kind(),
        RuntimeErrorKind::HeapLimitExceeded
    );

    // 3. Heap exhaustion during synchronous non-promise script evaluation/return.
    let return_execution = pool
        .execute(
            return_exhausted,
            "return-oom.js",
            "Array.from({ length: 1_000_000 }, (_, index) => ({ index, label: `item-${index}` })).length",
        )
        .unwrap();
    assert_eq!(
        return_execution.wait().unwrap_err().kind(),
        RuntimeErrorKind::HeapLimitExceeded
    );

    let deadline = Instant::now() + Duration::from_secs(5);
    while oom_ended.len() < 3 && Instant::now() < deadline {
        if let Some(event) = inbox.receive_timeout(Duration::from_millis(100)) {
            let _ = record_event(event, &mut oom_ended);
        }
    }
    assert_eq!(
        oom_ended,
        HashSet::from([call_exhausted, response_exhausted, return_exhausted])
    );

    assert_eq!(run(&pool, neighbor, "6 * 7"), "42");

    // Non-promise return wrapping and status mapping preserve the lifecycle cause.
    let neighbor_capsule = pool.capsule(neighbor).unwrap();
    assert_eq!(
        neighbor_capsule.status_error().kind(),
        RuntimeErrorKind::Engine
    );
    neighbor_capsule
        .status
        .store(HEAP_LIMIT_EXCEEDED, Ordering::Release);
    assert_eq!(
        neighbor_capsule.status_error().kind(),
        RuntimeErrorKind::HeapLimitExceeded
    );
    neighbor_capsule.status.store(TERMINATED, Ordering::Release);
    assert_eq!(
        neighbor_capsule.status_error().kind(),
        RuntimeErrorKind::Terminated
    );
    neighbor_capsule.status.store(ACTIVE, Ordering::Release);
    pool.shutdown();
}

#[test]
fn heap_exhaustion_at_host_boundaries_reports_oom_and_spares_neighbor() {
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .arg("--exact")
        .arg("engine::tests::limits::heap_exhaustion_at_host_boundaries_child")
        .arg("--nocapture")
        .env("KNOT_RUN_HOST_BOUNDARY_OOM_PROBE", "1")
        .output()
        .expect("host-boundary OOM probe process must start");
    assert!(
        output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed"),
        "boundary heap limit must report OutOfMemory and spare neighbor; status: {:?}\n--- stdout ---\n{}\n--- stderr ---\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
}

#[test]
fn oversized_host_response_and_failure_strings_reject_only_the_offending_call() {
    use knot_protocol::declarations::{DeclaredResponse, EncodedValue, HostFailure};

    // Exceeds V8's maximum string length (~512 MiB on 64-bit) without
    // exhausting the isolate's JS heap, so V8 refuses the boundary string
    // allocation while the isolate stays ACTIVE.
    let oversized = "x".repeat(536_870_912);

    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(324);
    pool.load(runtime, IsolateConfig::default()).unwrap();

    let execution = pool
        .execute_fixture_module(
            runtime,
            "file:///fixtures/oversized-response.js",
            r#"
                import { workbench } from "knot";
                const outcomes = [];
                try {
                  await workbench.readClipboardText();
                  outcomes.push("resolved");
                } catch (error) {
                  outcomes.push(`${error.name}:${error.message}`);
                }
                try {
                  await workbench.readClipboardText();
                  outcomes.push("resolved");
                } catch (error) {
                  outcomes.push(`${error.name}:${error.code}:${error.message}:${error.details?.ok}`);
                }
                try {
                  await workbench.readClipboardText();
                  outcomes.push("resolved");
                } catch (error) {
                  outcomes.push(`${error.name}:${error.code}:${error.message}:${"details" in error}`);
                }
                outcomes.push(await workbench.readClipboardText());
                globalThis.outcomes = outcomes.join("|");
            "#,
        )
        .unwrap();

    let first = pool.receive_request().unwrap();
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: first.id,
        result: Ok(DeclaredResponse {
            operation: "readClipboardText",
            result: Ok(Ok(EncodedValue::Json(serde_json::Value::String(
                oversized.clone(),
            )))),
        }),
    })
    .unwrap();

    let second = pool.receive_request().unwrap();
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: second.id,
        result: Err(HostFailure {
            code: "ProbeFailed",
            message: oversized.clone(),
            details: serde_json::json!({ "ok": true }),
        }),
    })
    .unwrap();

    let third = pool.receive_request().unwrap();
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: third.id,
        result: Err(HostFailure {
            details: serde_json::Value::String(oversized),
            ..operations::ClipboardError::ProbeFailed {
                message: "short message".into(),
            }
            .into_failure()
        }),
    })
    .unwrap();

    let fourth = pool.receive_request().unwrap();
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: fourth.id,
        result: Ok(DeclaredResponse {
            operation: "readClipboardText",
            result: Ok(Ok(EncodedValue::Json(serde_json::Value::String(
                "still alive".into(),
            )))),
        }),
    })
    .unwrap();

    execution.wait().unwrap();
    assert_eq!(
        run(&pool, runtime, "outcomes"),
        "RangeError:host response exceeds JavaScript string limit\
         |KnotHostError:ProbeFailed:ProbeFailed:true\
         |KnotHostError:ProbeFailed:short message:false\
         |still alive"
    );
    pool.shutdown();
}

#[test]
fn heap_exhaustion_probe_child() {
    if std::env::var_os("KNOT_RUN_HEAP_EXHAUSTION_PROBE").is_none() {
        return;
    }
    let pool = RuntimePool::new(PoolConfig::with_manual_timers(
        NonZeroUsize::new(2).unwrap(),
    ));
    let exhausted = key(1);
    let neighbor = key(2);
    let command_exhausted = key(3);
    // A limit near V8's minimum working set can fail a background compiler's
    // allocation, which is fatal for the process rather than reaching the
    // near-heap-limit callback.
    pool.load(exhausted, IsolateConfig::with_heap_limit(16 * 1024 * 1024))
        .unwrap();
    pool.load(neighbor, IsolateConfig::default()).unwrap();
    pool.load(
        command_exhausted,
        IsolateConfig::with_heap_limit(16 * 1024 * 1024),
    )
    .unwrap();
    let registration = CommandRegistrationId::new(89);
    let setup = pool
        .execute_fixture_module(
            command_exhausted,
            "file:///fixtures/heap-command.js",
            r#"
                import * as knot from "knot"; const { commands } = knot;
                await commands.register("knot.fixture.heap", () => {
                  let value = ""; while (true) { value += "0123456789abcdef"; }
                });
            "#,
        )
        .unwrap();
    let request = pool
        .receive_request_timeout(Duration::from_secs(1))
        .unwrap();
    pool.respond(HostResponse {
        extension: command_exhausted.extension,
        lifecycle: command_exhausted.lifecycle,
        id: request.id,
        result: Ok(success::<operations::register_command>(registration)),
    })
    .unwrap();
    setup.wait().unwrap();
    let mut inbox = pool.take_event_inbox().unwrap();

    let error = pool
        .execute(
            exhausted,
            "heap.js",
            "let value = ''; while (true) { value += '0123456789abcdef'; }",
        )
        .unwrap()
        .wait()
        .unwrap_err();
    assert_eq!(error.kind(), RuntimeErrorKind::HeapLimitExceeded);
    assert!(matches!(
        inbox.receive_timeout(Duration::from_secs(2)),
        Some(EngineEvent::LifecycleEnded { key: ended, reason: LifecycleEnd::Failed(failure) })
            if ended == exhausted
                && failure.cause() == FailureCause::OutOfMemory
                && failure.message() == "extension exceeded its JavaScript heap limit of 16 MiB"
                && failure.task() == Some("entry module heap.js")
    ));
    assert!(pool.execute(exhausted, "late.js", "1").is_err());

    let error = pool
        .invoke_command(
            command_exhausted,
            command_invocation(command_exhausted, 909, registration),
            None,
        )
        .unwrap()
        .wait()
        .unwrap_err();
    assert_eq!(error.kind(), RuntimeErrorKind::HeapLimitExceeded);
    assert!(matches!(
        inbox.receive_timeout(Duration::from_secs(2)),
        Some(EngineEvent::LifecycleEnded { key: ended, reason: LifecycleEnd::Failed(failure) })
            if ended == command_exhausted
                && failure.cause() == FailureCause::OutOfMemory
                && failure.task() == Some("command test.command")
    ));

    assert_eq!(
        &*pool
            .execute(neighbor, "neighbor.js", "6 * 7")
            .unwrap()
            .wait()
            .unwrap()
            .value,
        "42"
    );
    pool.shutdown();
}

#[test]
fn heap_exhaustion_probe_runs_in_a_sacrificial_process() {
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .arg("--exact")
        .arg("engine::tests::limits::heap_exhaustion_probe_child")
        .arg("--nocapture")
        .env("KNOT_RUN_HEAP_EXHAUSTION_PROBE", "1")
        .output()
        .expect("heap-exhaustion probe process must start");
    assert!(
        output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed"),
        "heap limit must fail only its isolate; child status: {:?}\n--- stdout ---\n{}\n--- stderr ---\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
}
