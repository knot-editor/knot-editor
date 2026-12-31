use super::*;

#[test]
fn command_cancellation_rejects_suspended_host_work_and_prevents_late_resume() {
    assert_command_cancellation(false);
}

#[test]
fn command_cancellation_before_active_publication_is_not_lost() {
    assert_command_cancellation(true);
}

fn assert_command_cancellation(cancel_before_publication: bool) {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(54);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    let registration = CommandRegistrationId::new(85);
    let setup = pool
        .execute_fixture_module(
            runtime,
            "file:///fixtures/cancelled-command.js",
            r#"
                import * as knot from "knot"; const { commands } = knot;
                await commands.register("knot.fixture.cancelled", async (context) => {
                  if (!Object.isFrozen(context.signal) || "abort" in context.signal) throw new Error("unsupported signal interface");
                  let rejected = false;
                  try { context.signal.addEventListener("abort", null); } catch (error) { if (!(error instanceof TypeError)) throw error; rejected = true; }
                  if (!rejected) throw new Error("invalid listener accepted");
                  context.signal.addEventListener("abort", () => {
                    context.signal.addEventListener("abort", () => { globalThis.abortReplay = true; });
                    throw new Error("isolated abort listener failure");
                  });
                  context.signal.addEventListener("abort", (event) => {
                    if (!Object.isFrozen(event) || event.target !== context.signal || event.type !== "abort") throw new Error("invalid abort event");
                    globalThis.abortListenerRan = true;
                  });
                  await context.buffer.snapshot();
                  globalThis.cancelledCommandResumed = true;
                });
                globalThis.__knotCancelCommand = () => { throw new Error("untrusted dispatch replacement"); };
            "#,
        )
        .unwrap();
    let request = pool
        .receive_request_timeout(Duration::from_secs(1))
        .unwrap();
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: request.id,
        result: Ok(success::<operations::register_command>(registration)),
    })
    .unwrap();
    setup.wait().unwrap();

    let gate = Arc::new(std::sync::Barrier::new(2));
    if cancel_before_publication {
        *pool
            .capsule(runtime)
            .unwrap()
            .local_state
            .command_start_gate
            .lock() = Some(gate.clone());
    }
    let invocation = CommandInvocationId::new(905);
    let execution = pool
        .invoke_command(
            runtime,
            CommandInvocation {
                id: invocation,
                name: "test.command".into(),
                registration,
                extension: runtime.extension,
                lifecycle: runtime.lifecycle,
                arguments: CommandArgumentValue::Null,
                capture: None,
            },
            Some(BufferHandle::new(29)),
        )
        .unwrap();
    let suspended = pool
        .receive_request_timeout(Duration::from_secs(1))
        .unwrap();
    assert_eq!(suspended.invocation, Some(invocation));
    if cancel_before_publication {
        gate.wait();
    }
    pool.cancel_command(runtime, invocation).unwrap();
    if cancel_before_publication {
        gate.wait();
    }
    assert_eq!(execution.wait().unwrap(), CommandOutcome::Cancelled);
    assert_eq!(
        pool.respond(HostResponse {
            extension: runtime.extension,
            lifecycle: runtime.lifecycle,
            id: suspended.id,
            result: Ok(success::<operations::snapshot>(TextSnapshot {
                text: SnapshotText::from_utf8("late"),
                range: ByteRange {
                    start_byte_offset: 0,
                    end_byte_offset: 4,
                },
                revision: 1,
            })),
        }),
        Err(RuntimeResponseError::UnknownRequest)
    );
    pool.execute(
        runtime,
        "verify-command-cancellation.js",
        "if (globalThis.cancelledCommandResumed || !globalThis.abortListenerRan || globalThis.abortReplay) throw new Error('cancelled command or listener replay')",
    )
    .unwrap()
    .wait()
    .unwrap();
    pool.shutdown();
}

#[test]
fn cancelling_one_command_leaves_the_others_and_reaches_one_not_started_yet() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(215);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    let registration = CommandRegistrationId::new(86);
    let setup = pool
        .execute_fixture_module(
            runtime,
            "file:///fixtures/cancel-one.js",
            r#"
import { commands, workbench } from "knot";
globalThis.finished = 0;
globalThis.started = 0;
await commands.register("cancel-one", async () => {
  globalThis.started += 1;
  await workbench.writeClipboardText("waiting");
  globalThis.finished += 1;
});
"#,
        )
        .unwrap();
    let request = pool.receive_request().unwrap();
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: request.id,
        result: Ok(success::<operations::register_command>(registration)),
    })
    .unwrap();
    setup.wait().unwrap();

    // Two commands of the package await their host requests at once.
    let first = pool
        .invoke_command(runtime, command_invocation(runtime, 1, registration), None)
        .unwrap();
    let first_request = pool.receive_request().unwrap();
    let second = pool
        .invoke_command(runtime, command_invocation(runtime, 2, registration), None)
        .unwrap();
    let second_request = pool.receive_request().unwrap();
    assert_eq!(first_request.invocation, Some(CommandInvocationId::new(1)));
    assert_eq!(second_request.invocation, Some(CommandInvocationId::new(2)));

    // Cancelling the first ends it alone.
    pool.cancel_command(runtime, CommandInvocationId::new(1))
        .unwrap();
    assert_eq!(first.wait().unwrap(), CommandOutcome::Cancelled);

    // A cancellation that finds its command not started yet, while another
    // runs, holds until the command starts.
    pool.cancel_command(runtime, CommandInvocationId::new(3))
        .unwrap();
    let third = pool
        .invoke_command(runtime, command_invocation(runtime, 3, registration), None)
        .unwrap();
    assert_eq!(third.wait().unwrap(), CommandOutcome::Cancelled);

    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: second_request.id,
        result: Ok(clipboard_written()),
    })
    .unwrap();
    assert_eq!(second.wait().unwrap(), CommandOutcome::Completed);
    assert_eq!(
        &*pool
            .execute(
                runtime,
                "verify-cancel-one.js",
                "`${globalThis.started} ${globalThis.finished}`"
            )
            .unwrap()
            .wait()
            .unwrap()
            .value,
        "2 1"
    );
    pool.shutdown();
}

#[test]
fn command_cancellation_consumes_an_already_queued_response_without_ending_the_lifecycle() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(213);
    let blocker = key(214);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    pool.load(blocker, IsolateConfig::default()).unwrap();
    let registration = CommandRegistrationId::new(85);
    let setup = pool
        .execute_fixture_module(
            runtime,
            "file:///fixtures/cancellation-response.js",
            r#"
import { commands, documents, workbench } from "knot";
await commands.register("cancel-response", async () => {
  try { await workbench.writeClipboardText("pending"); }
  catch (error) { globalThis.cancelledCode = error.code; await documents.list(); }
});
"#,
        )
        .unwrap();
    let request = pool.receive_request().unwrap();
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: request.id,
        result: Ok(success::<operations::register_command>(registration)),
    })
    .unwrap();
    setup.wait().unwrap();
    let invocation = CommandInvocationId::new(905);
    let execution = pool
        .invoke_command(
            runtime,
            CommandInvocation {
                id: invocation,
                name: "test.command".into(),
                registration,
                extension: runtime.extension,
                lifecycle: runtime.lifecycle,
                arguments: CommandArgumentValue::Null,
                capture: None,
            },
            None,
        )
        .unwrap();
    let pending = pool.receive_request().unwrap();
    wait_for_state(&pool, runtime, ExtensionState::AwaitingHostWork);
    let gate = Arc::new(TestGate::default());
    pool.capsule(blocker)
        .unwrap()
        .install_test_barrier(gate.clone());
    let blocked = pool
        .execute(blocker, "block-worker.js", "__knotTestBarrier()")
        .unwrap();
    {
        let mut entered = gate.entered.lock();
        let timeout = gate.ready.wait_while_for(
            &mut entered,
            |entered| *entered == 0,
            Duration::from_secs(1),
        );
        assert!(!timeout.timed_out());
    }
    pool.cancel_command(runtime, invocation).unwrap();
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: pending.id,
        result: Ok(clipboard_written()),
    })
    .unwrap();
    gate.wait();
    blocked.wait().unwrap();
    let followup = pool.receive_request().unwrap();
    assert_eq!(
        followup.operation,
        operation::<operations::list_documents>(())
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: followup.id,
        result: Ok(success::<operations::list_documents>(vec![])),
    })
    .unwrap();
    assert_eq!(execution.wait().unwrap(), CommandOutcome::Cancelled);
    assert_eq!(
        &*pool
            .execute(runtime, "check-lifecycle.js", "cancelledCode")
            .unwrap()
            .wait()
            .unwrap()
            .value,
        "Cancelled"
    );
    pool.shutdown();
}

/// Starts a fixture invocation parked on a host request and a script parked
/// on a promise nothing settles, and waits until the isolate is idle.
fn park_two_invocations(
    pool: &RuntimePool,
    runtime: ExtensionKey,
) -> (RuntimeExecution, RuntimeExecution) {
    let waiting = pool
        .execute_fixture_module(
            runtime,
            "file:///fixtures/awaited.js",
            "import * as knot from 'knot'; const { workbench } = knot; await workbench.writeClipboardText('wait');",
        )
        .unwrap();
    pool.receive_request().unwrap();
    let parked = pool
        .execute(runtime, "parked.js", "new Promise(() => {})")
        .unwrap();
    wait_for_state(pool, runtime, ExtensionState::AwaitingHostWork);
    (waiting, parked)
}

/// Holds the single worker in `blocker`'s turn until the returned gate is
/// released, so tasks queued on other isolates wait without starting.
fn block_the_worker(
    pool: &RuntimePool,
    blocker: ExtensionKey,
) -> (Arc<TestGate>, RuntimeExecution) {
    pool.load(blocker, IsolateConfig::default()).unwrap();
    let gate = Arc::new(TestGate::default());
    pool.capsule(blocker)
        .unwrap()
        .install_test_barrier(gate.clone());
    let blocked = pool
        .execute(blocker, "block-worker.js", "__knotTestBarrier()")
        .unwrap();
    {
        let mut entered = gate.entered.lock();
        let timeout = gate.ready.wait_while_for(
            &mut entered,
            |entered| *entered == 0,
            Duration::from_secs(1),
        );
        assert!(!timeout.timed_out());
    }
    (gate, blocked)
}

#[test]
fn queued_executions_that_never_started_report_unload_and_fatal_failure() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let unloaded = key(1);
    let terminated = key(2);
    pool.load(unloaded, IsolateConfig::default()).unwrap();
    pool.load(terminated, IsolateConfig::default()).unwrap();
    let (gate, blocked) = block_the_worker(&pool, key(3));
    let cancelled = pool.execute(unloaded, "queued-unload.js", "42").unwrap();
    let failed = pool.execute(terminated, "queued-fatal.js", "42").unwrap();
    pool.unload(unloaded).unwrap();
    assert!(pool.termination_handle(terminated).unwrap().terminate());
    gate.wait();
    blocked.wait().unwrap();
    assert_eq!(
        pollster::block_on(cancelled).unwrap_err().kind(),
        RuntimeErrorKind::Cancelled
    );
    assert_eq!(
        pollster::block_on(failed).unwrap_err().kind(),
        RuntimeErrorKind::Terminated
    );
    pool.shutdown();
}

#[test]
fn awaited_outstanding_executions_report_shutdown_and_fatal_failure() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(1);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    let (waiting, parked) = park_two_invocations(&pool, runtime);
    pool.shutdown();
    for execution in [waiting, parked] {
        assert_eq!(
            pollster::block_on(execution).unwrap_err().kind(),
            RuntimeErrorKind::Cancelled
        );
    }

    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(2);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    let (waiting, parked) = park_two_invocations(&pool, runtime);
    assert!(pool.termination_handle(runtime).unwrap().terminate());
    for execution in [waiting, parked] {
        assert_eq!(
            pollster::block_on(execution).unwrap_err().kind(),
            RuntimeErrorKind::Terminated
        );
    }
    pool.shutdown();
}

#[test]
fn awaited_outstanding_executions_report_unload_cancellation() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(1);
    let tree_registration = TreeProviderRegistrationId::new(1);
    let registration = CommandRegistrationId::new(2);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    install_semantic_providers(
        &pool,
        runtime,
        tree_registration,
        ProviderRegistrationId::new(3),
    );
    let setup = pool
        .execute_fixture_module(
            runtime,
            "file:///fixtures/awaited-command.js",
            r#"
import { commands, workbench } from "knot";
await commands.register("wait", async () => { await workbench.writeClipboardText("command wait"); });
"#,
        )
        .unwrap();
    let request = pool.receive_request().unwrap();
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: request.id,
        result: Ok(success::<operations::register_command>(registration)),
    })
    .unwrap();
    setup.wait().unwrap();

    let command = pool
        .invoke_command(runtime, command_invocation(runtime, 1, registration), None)
        .unwrap();
    assert_eq!(
        pool.receive_request().unwrap().operation,
        clipboard_operation("command wait")
    );
    let provider = pool
        .request_tree_children(
            runtime,
            TreeChildrenRequest {
                registration: tree_registration,
                window: "1".into(),
                view: knot_protocol::ViewId::new(1),
                key: None,
                parent_id: Some("await".into()),
                after: None,
                count: 0,
                generation: 1,
            },
        )
        .unwrap();
    assert_eq!(
        pool.receive_request().unwrap().operation,
        clipboard_operation("tree wait")
    );
    let (waiting, parked) = park_two_invocations(&pool, runtime);

    pool.unload(runtime).unwrap();
    for execution in [waiting, parked] {
        assert_eq!(
            pollster::block_on(execution).unwrap_err().kind(),
            RuntimeErrorKind::Cancelled
        );
    }
    assert_eq!(
        pollster::block_on(command).unwrap_err().kind(),
        RuntimeErrorKind::Cancelled
    );
    assert_eq!(
        pollster::block_on(provider).unwrap_err().kind(),
        RuntimeErrorKind::Cancelled
    );
    pool.shutdown();
}
