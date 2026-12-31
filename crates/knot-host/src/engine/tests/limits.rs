use super::*;

#[derive(knot_protocol::declarations::HostError)]
enum TestClipboardError {
    #[error(code = "ProbeFailed", message = "{message}")]
    ProbeFailed { message: String },
}

#[knot_protocol::declarations::host_operation("readClipboardText")]
async fn test_read_clipboard(_: (), _: ()) -> Result<String, TestClipboardError> {
    Ok(String::new())
}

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
            ..TestClipboardError::ProbeFailed {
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
