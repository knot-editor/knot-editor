use super::*;
use knot_protocol::CommandInvokeDispatch;
use std::collections::BTreeMap;

#[test]
fn native_json_transport_preserves_deep_plain_data_without_custom_conversion() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(199);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    let execution = execute_captured_fixture(
        &pool,
        runtime,
        "file:///fixtures/plain-json.js",
        r#"
      const items = [42];
      Object.defineProperty(items, "0", { value: 42, enumerable: false });
      let data = { toJSON: "literal field", items, plain: Object.assign(Object.create(null), { enabled: true }) };
      for (let index = 0; index < 100; index++) data = { next: data };
      if ((await commands.invoke("plain-child", data)).kind !== "completed") throw new Error("plain JSON failed");
    "#,
    );
    let request = pool.receive_request().unwrap();
    let command = request
        .operation
        .arguments::<operations::invoke_command>()
        .expect("command invocation");
    let mut data = &command.arguments;
    for _ in 0..100 {
        let CommandArgumentValue::Object(object) = data else {
            panic!("lost JSON depth");
        };
        data = object.get("next").unwrap();
    }
    let CommandArgumentValue::Object(object) = data else {
        panic!("lost JSON leaf");
    };
    assert_eq!(
        object.get("toJSON"),
        Some(&CommandArgumentValue::String("literal field".into()))
    );
    assert_eq!(
        object.get("items"),
        Some(&CommandArgumentValue::Array(vec![
            CommandArgumentValue::Number(42.0)
        ]))
    );
    assert_eq!(
        object.get("plain"),
        Some(&CommandArgumentValue::Object(BTreeMap::from([(
            "enabled".into(),
            CommandArgumentValue::Boolean(true)
        )])))
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: request.id,
        result: Ok(success::<operations::invoke_command>(
            CommandInvokeDispatch::Outcome {
                outcome: CommandOutcome::Completed,
            },
        )),
    })
    .unwrap();
    assert_eq!(execution.wait().unwrap(), CommandOutcome::Completed);
    pool.shutdown();
}

#[test]
fn private_dispatch_handles_ignore_author_globals_and_teardown_rejects_new_requests() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(202);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    let first = execute_captured_fixture(
        &pool,
        runtime,
        "file:///fixtures/dispatch-handles.js",
        r#"
        globalThis.commandCalls = (globalThis.commandCalls ?? 0) + 1;
        globalThis.__knotInvokeCommand = () => { throw new Error("forged dispatch"); };
    "#,
    );
    assert_eq!(first.wait().unwrap(), CommandOutcome::Completed);
    let second = pool
        .invoke_command(
            runtime,
            CommandInvocation {
                id: CommandInvocationId::new(901),
                name: "test.command".into(),
                registration: CommandRegistrationId::new(900),
                extension: runtime.extension,
                lifecycle: runtime.lifecycle,
                arguments: CommandArgumentValue::Null,
                capture: None,
            },
            None,
        )
        .unwrap();
    assert_eq!(second.wait().unwrap(), CommandOutcome::Completed);
    assert_eq!(
        &*pool
            .execute(runtime, "verify-private-dispatch.js", "commandCalls")
            .unwrap()
            .wait()
            .unwrap()
            .value,
        "2"
    );
    pool.shutdown();

    let capsule = RuntimeCapsule::new(key(203), IsolateConfig::default()).unwrap();
    {
        let data = capsule.data.lock();
        let data = data.as_ref().unwrap();
        let mut locker = data.isolate.lock();
        let scope = pin!(v8::HandleScope::new(&mut *locker));
        let mut scope = scope.init();
        let context = v8::Local::new(&scope, &data.context);
        let scope = &mut v8::ContextScope::new(&mut scope, context);
        capsule.status.store(DISPOSED, Ordering::Release);
        let request = v8::Function::new(scope, host_request_callback).unwrap();
        let operation = v8::String::new(scope, "writeClipboardText").unwrap();
        let text = v8::String::new(scope, "cleanup").unwrap();
        let result = request
            .call(
                scope,
                v8::undefined(scope).into(),
                &[v8::null(scope).into(), operation.into(), text.into()],
            )
            .unwrap();
        let promise = v8::Local::<v8::Promise>::try_from(result).unwrap();
        promise.mark_as_handled();
        assert_eq!(promise.state(), v8::PromiseState::Rejected);
        let error = v8::Local::<v8::Object>::try_from(promise.result(scope)).unwrap();
        assert_eq!(string_property(scope, error, "code").unwrap(), "Cancelled");
        assert!(capsule.local_state.pending.lock().is_empty());
    }
    capsule.dispose();
}

#[test]
fn host_response_resumes_a_pending_root_and_drains_microtasks() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(1);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    let execution = pool
        .execute_fixture_module(
            runtime,
            "file:///fixtures/request.js",
            r#"
                import * as knot from "knot"; const { workbench } = knot;
                const buffer = await workbench.writeClipboardText("wait");
                await Promise.resolve();
                globalThis.responseValue = buffer === undefined;
            "#,
        )
        .unwrap();
    let request = pool.receive_request().unwrap();
    assert_eq!(request.extension, runtime.extension);
    assert_eq!(request.lifecycle, runtime.lifecycle);
    assert_eq!(request.id, RequestId::new(1));
    assert_eq!(request.operation, clipboard_operation("wait"));
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: request.id,
        result: Ok(clipboard_written()),
    })
    .unwrap();
    execution.wait().unwrap();
    assert_eq!(
        &*pool
            .execute(runtime, "verify-response.js", "responseValue")
            .unwrap()
            .wait()
            .unwrap()
            .value,
        "true"
    );
    pool.shutdown();
}

#[test]
fn declared_responses_preserve_structured_errors_precision_and_operation_pairing() {
    use knot_protocol::declarations::{DeclaredResponse, EncodedValue, HostError};
    #[derive(HostError)]
    enum ProbeError {
        #[error(code = "ProbeFailed", message = "probe diagnostic")]
        RenamableVariant { revision: u64 },
    }
    let cases = [
        (
            "structured",
            DeclaredResponse {
                operation: "writeClipboardText",
                result: Err(ProbeError::RenamableVariant { revision: 7 }.into_failure()),
            },
            r#"if (error.name !== "KnotHostError" || error.code !== "ProbeFailed" || error.message !== "probe diagnostic" || error.details.revision !== 7) throw error;"#,
        ),
        (
            "precision",
            DeclaredResponse {
                operation: "writeClipboardText",
                result: Ok(Ok(EncodedValue::Json(
                    serde_json::json!({"revision": MAX_JS_INTEGER + 1}),
                ))),
            },
            r#"if (error.name !== "KnotHostError" || error.code !== "UnsupportedOperation") throw error;"#,
        ),
        (
            "error-detail-precision",
            DeclaredResponse {
                operation: "writeClipboardText",
                result: Err(HostFailure {
                    code: "ProbeFailed",
                    message: "probe diagnostic".into(),
                    details: serde_json::json!({"revision": MAX_JS_INTEGER + 1}),
                }),
            },
            r#"if (error.code !== "UnsupportedOperation") throw error;"#,
        ),
        (
            "pairing",
            DeclaredResponse {
                operation: "openDocument",
                result: Ok(Ok(EncodedValue::Undefined)),
            },
            r#"if (error.code !== "UnsupportedOperation") throw error;"#,
        ),
    ];
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(719);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    for (name, response, check) in cases {
        let execution = pool
            .execute_fixture_module(
                runtime,
                format!("file:///fixtures/declared-{name}.js"),
                format!(
                    r#"
            import {{ workbench }} from "knot";
            let rejected = false;
            try {{ await workbench.writeClipboardText("probe"); }}
            catch (error) {{ rejected = true; {check} }}
            if (!rejected) throw new Error("invalid native response accepted");
        "#
                ),
            )
            .unwrap();
        let request = pool.receive_request().unwrap();
        pool.respond(HostResponse {
            extension: request.extension,
            lifecycle: request.lifecycle,
            id: request.id,
            result: Ok(response),
        })
        .unwrap();
        execution.wait().unwrap();
    }
    pool.shutdown();
}

#[test]
fn multiple_host_requests_settle_out_of_order_exactly_once() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(1);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    let execution = pool
        .execute_fixture_module(
            runtime,
            "file:///fixtures/concurrent-requests.js",
            r#"
                import * as knot from "knot"; const { workbench } = knot;
                globalThis.responseOrder = [];
                await Promise.all([
                  workbench.writeClipboardText("wait").then(() => responseOrder.push(1)),
                  workbench.writeClipboardText("wait").then(() => responseOrder.push(2)),
                ]);
                globalThis.responsesAreDistinct = responseOrder.join(",") === "2,1";
            "#,
        )
        .unwrap();
    let first = pool.receive_request().unwrap();
    let second = pool.receive_request().unwrap();
    assert_eq!(first.id, RequestId::new(1));
    assert_eq!(second.id, RequestId::new(2));
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: second.id,
        result: Ok(clipboard_written()),
    })
    .unwrap();
    assert_eq!(
        pool.respond(HostResponse {
            extension: runtime.extension,
            lifecycle: runtime.lifecycle,
            id: second.id,
            result: Ok(clipboard_written()),
        }),
        Err(RuntimeResponseError::UnknownRequest)
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: first.id,
        result: Ok(clipboard_written()),
    })
    .unwrap();
    execution.wait().unwrap();
    assert_eq!(
        &*pool
            .execute(runtime, "verify-order.js", "responsesAreDistinct")
            .unwrap()
            .wait()
            .unwrap()
            .value,
        "true"
    );
    assert_eq!(
        pool.respond(HostResponse {
            extension: runtime.extension,
            lifecycle: runtime.lifecycle,
            id: first.id,
            result: Ok(clipboard_written()),
        }),
        Err(RuntimeResponseError::UnknownRequest)
    );
    pool.shutdown();
}

#[test]
fn root_rejection_rejects_and_removes_sibling_request_resolvers() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(1);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    let execution = pool
        .execute_fixture_module(
            runtime,
            "file:///fixtures/rejected-siblings.js",
            r#"
                import * as knot from "knot"; const { workbench } = knot;
                await Promise.all([workbench.writeClipboardText("wait"), workbench.writeClipboardText("wait")]);
            "#,
        )
        .unwrap();
    let first = pool.receive_request().unwrap();
    let second = pool.receive_request().unwrap();
    wait_for_state(&pool, runtime, ExtensionState::AwaitingHostWork);
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: first.id,
        result: Err(test_failure("BufferClosed")),
    })
    .unwrap();
    let error = execution.wait().unwrap_err();
    assert_eq!(error.kind(), RuntimeErrorKind::Rejection);
    assert!(error.message().contains("BufferClosed"));
    assert_eq!(
        pool.respond(HostResponse {
            extension: runtime.extension,
            lifecycle: runtime.lifecycle,
            id: second.id,
            result: Ok(clipboard_written()),
        }),
        Err(RuntimeResponseError::UnknownRequest)
    );
    pool.shutdown();
}

#[test]
fn response_identity_is_validated_without_consuming_the_request() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(1);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    let execution = pool
        .execute_fixture_module(
            runtime,
            "file:///fixtures/identity.js",
            "import * as knot from 'knot'; const { workbench } = knot; await workbench.writeClipboardText('wait');",
        )
        .unwrap();
    let request = pool.receive_request().unwrap();
    for response in [
        HostResponse {
            extension: ExtensionId::new(99),
            lifecycle: runtime.lifecycle,
            id: request.id,
            result: Ok(clipboard_written()),
        },
        HostResponse {
            extension: runtime.extension,
            lifecycle: ExtensionLifecycleId::new(99),
            id: request.id,
            result: Ok(clipboard_written()),
        },
        HostResponse {
            extension: runtime.extension,
            lifecycle: runtime.lifecycle,
            id: RequestId::new(99),
            result: Ok(clipboard_written()),
        },
    ] {
        assert!(pool.respond(response).is_err());
    }
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: request.id,
        result: Ok(clipboard_written()),
    })
    .unwrap();
    execution.wait().unwrap();
    pool.shutdown();
}

#[test]
fn single_worker_progresses_while_another_extension_awaits_host_work() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let waiting = key(1);
    let neighbor = key(2);
    pool.load(waiting, IsolateConfig::default()).unwrap();
    pool.load(neighbor, IsolateConfig::default()).unwrap();
    let delayed = pool
        .execute_fixture_module(
            waiting,
            "file:///fixtures/delayed.js",
            "import * as knot from 'knot'; const { workbench } = knot; await workbench.writeClipboardText('wait');",
        )
        .unwrap();
    let request = pool.receive_request().unwrap();
    assert_eq!(
        &*pool
            .execute(neighbor, "neighbor.js", "6 * 7")
            .unwrap()
            .wait()
            .unwrap()
            .value,
        "42"
    );
    pool.respond(HostResponse {
        extension: waiting.extension,
        lifecycle: waiting.lifecycle,
        id: request.id,
        result: Ok(clipboard_written()),
    })
    .unwrap();
    delayed.wait().unwrap();
    pool.shutdown();
}

#[test]
fn sequential_host_requests_keep_the_root_active_until_the_last_response() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(1);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    let execution = pool
        .execute_fixture_module(
            runtime,
            "file:///fixtures/sequential.js",
            r#"
                import * as knot from "knot"; const { workbench } = knot;
                await Promise.resolve();
                await workbench.writeClipboardText("wait");
                globalThis.firstResponse = true;
                await workbench.writeClipboardText("wait");
                globalThis.secondResponse = true;
            "#,
        )
        .unwrap();
    let first = pool.receive_request().unwrap();
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: first.id,
        result: Ok(clipboard_written()),
    })
    .unwrap();
    let second = pool.receive_request().unwrap();
    assert_eq!(second.id, RequestId::new(2));
    wait_for_state(&pool, runtime, ExtensionState::AwaitingHostWork);
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: second.id,
        result: Ok(clipboard_written()),
    })
    .unwrap();
    execution.wait().unwrap();
    assert_eq!(
        &*pool
            .execute(
                runtime,
                "verify-sequential.js",
                "`${firstResponse}:${secondResponse}`"
            )
            .unwrap()
            .wait()
            .unwrap()
            .value,
        "true:true"
    );
    pool.shutdown();
}

#[test]
fn mismatched_typed_response_rejects_the_javascript_request() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(1);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    let execution = pool
        .execute_fixture_module(
            runtime,
            "file:///fixtures/mismatched-response.js",
            "import * as knot from 'knot'; const { workbench } = knot; await workbench.writeClipboardText('wait');",
        )
        .unwrap();
    let request = pool.receive_request().unwrap();
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: request.id,
        result: Ok(success::<operations::dispose_editor_contributions>(())),
    })
    .unwrap();
    let error = execution.wait().unwrap_err();
    assert_eq!(error.kind(), RuntimeErrorKind::Rejection);
    assert!(error.message().contains("UnsupportedOperation"));
    pool.shutdown();
}

#[test]
fn unload_settles_waiting_execution_and_rejects_stale_responses() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let first = key(1);
    pool.load(first, IsolateConfig::default()).unwrap();
    let execution = pool
        .execute_fixture_module(
            first,
            "file:///fixtures/unload-pending.js",
            r#"
                import * as knot from "knot"; const { workbench } = knot;
                await Promise.all([workbench.writeClipboardText("wait"), workbench.writeClipboardText("wait")]);
            "#,
        )
        .unwrap();
    let first_request = pool.receive_request().unwrap();
    let _second_request = pool.receive_request().unwrap();
    wait_for_state(&pool, first, ExtensionState::AwaitingHostWork);
    pool.unload(first).unwrap();
    let error = execution.wait().unwrap_err();
    assert_eq!(error.kind(), RuntimeErrorKind::Cancelled);
    assert_eq!(
        pool.respond(HostResponse {
            extension: first.extension,
            lifecycle: first.lifecycle,
            id: first_request.id,
            result: Ok(clipboard_written()),
        }),
        Err(RuntimeResponseError::WrongExtension)
    );

    let replacement = ExtensionKey::new(first.extension, ExtensionLifecycleId::new(2));
    pool.load(replacement, IsolateConfig::default()).unwrap();
    let replacement_execution = pool
        .execute_fixture_module(
            replacement,
            "file:///fixtures/replacement.js",
            "import * as knot from 'knot'; const { workbench } = knot; await workbench.writeClipboardText('wait');",
        )
        .unwrap();
    let replacement_request = pool.receive_request().unwrap();
    assert_eq!(replacement_request.id, RequestId::new(1));
    assert_eq!(
        pool.respond(HostResponse {
            extension: first.extension,
            lifecycle: first.lifecycle,
            id: replacement_request.id,
            result: Ok(clipboard_written()),
        }),
        Err(RuntimeResponseError::WrongExtension)
    );
    pool.respond(HostResponse {
        extension: replacement.extension,
        lifecycle: replacement.lifecycle,
        id: replacement_request.id,
        result: Ok(clipboard_written()),
    })
    .unwrap();
    replacement_execution.wait().unwrap();
    pool.shutdown();
}

#[test]
fn shutdown_and_forced_termination_settle_pending_executions() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(1);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    let execution = pool
        .execute_fixture_module(
            runtime,
            "file:///fixtures/shutdown-pending.js",
            "import * as knot from 'knot'; const { workbench } = knot; await workbench.writeClipboardText('wait');",
        )
        .unwrap();
    pool.receive_request().unwrap();
    wait_for_state(&pool, runtime, ExtensionState::AwaitingHostWork);
    pool.shutdown();
    assert_eq!(
        execution.wait().unwrap_err().kind(),
        RuntimeErrorKind::Cancelled
    );

    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(2);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    let execution = pool
        .execute_fixture_module(
            runtime,
            "file:///fixtures/terminated-pending.js",
            "import * as knot from 'knot'; const { workbench } = knot; await workbench.writeClipboardText('wait');",
        )
        .unwrap();
    let request = pool.receive_request().unwrap();
    wait_for_state(&pool, runtime, ExtensionState::AwaitingHostWork);
    assert!(pool.termination_handle(runtime).unwrap().terminate());
    assert_eq!(
        execution.wait().unwrap_err().kind(),
        RuntimeErrorKind::Terminated
    );
    assert_eq!(
        pool.respond(HostResponse {
            extension: runtime.extension,
            lifecycle: runtime.lifecycle,
            id: request.id,
            result: Ok(clipboard_written()),
        }),
        Err(RuntimeResponseError::WrongExtension)
    );
    pool.shutdown();
}

#[test]
fn host_error_response_rejects_the_request_and_propagates_from_the_root() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(1);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    let execution = pool
        .execute_fixture_module(
            runtime,
            "file:///fixtures/request-error.js",
            "import * as knot from 'knot'; const { workbench } = knot; await workbench.writeClipboardText('wait');",
        )
        .unwrap();
    let request = pool.receive_request().unwrap();
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: request.id,
        result: Err(test_failure("RevisionConflict")),
    })
    .unwrap();
    let error = execution.wait().unwrap_err();
    assert_eq!(error.kind(), RuntimeErrorKind::Rejection);
    assert!(error.message().contains("RevisionConflict"));
    assert_eq!(error.source(), Some("file:///fixtures/request-error.js"));
    assert_eq!(
        &*pool
            .execute(runtime, "recover-after-host-error.js", "6 * 7")
            .unwrap()
            .wait()
            .unwrap()
            .value,
        "42"
    );
    pool.shutdown();
}

#[test]
fn a_host_error_reaches_javascript_with_a_stable_name_and_its_code() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(2);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    let execution = pool
        .execute_fixture_module(
            runtime,
            "file:///fixtures/host-error.js",
            r#"
                import { workbench } from "knot";
                try {
                    await workbench.readClipboardText();
                } catch (error) {
                    globalThis.hostError = `${error.name}:${error.code}`;
                }
            "#,
        )
        .unwrap();
    let request = pool.receive_request().unwrap();
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: request.id,
        result: Err(test_failure("ProbeFailed")),
    })
    .unwrap();
    execution.wait().unwrap();
    assert_eq!(
        run(&pool, runtime, "hostError"),
        "KnotHostError:ProbeFailed"
    );
    pool.shutdown();
}
