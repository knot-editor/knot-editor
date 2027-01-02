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
    let pool = runtime_pool(PoolConfig::single_worker());
    let runtime = key(54);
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
                  const snapshot = context.buffer.snapshot();
                  globalThis.__knotTestBarrier?.();
                  await snapshot;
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
        key: runtime,
        id: request.id,
        result: Ok(success::<operations::register_command>(registration)),
    })
    .unwrap();
    setup.wait().unwrap();

    // The command is published once its handler first awaits, so a handler held
    // before that has not been published.
    let gate = Arc::new(TestGate::default());
    if cancel_before_publication {
        pool.capsule(runtime)
            .unwrap()
            .install_test_barrier(Arc::clone(&gate));
    }
    let invocation = CommandInvocationId::new(905);
    let execution = pool
        .invoke_command(
            runtime,
            CommandInvocation {
                id: invocation,
                name: "test.command".into(),
                registration,
                key: runtime,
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
        gate.wait_until_entered();
    }
    pool.cancel_command(runtime, invocation).unwrap();
    if cancel_before_publication {
        gate.wait();
        assert!(!gate.timed_out.load(Ordering::Acquire));
    }
    assert_eq!(execution.wait().unwrap(), CommandOutcome::Cancelled);
    assert_eq!(
        pool.respond(HostResponse {
            key: runtime,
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
    inspect(
        &pool,
        runtime,
        "if (globalThis.cancelledCommandResumed || !globalThis.abortListenerRan || globalThis.abortReplay) throw new Error('cancelled command or listener replay')",
    );
    pool.shutdown();
}

#[test]
fn cancelling_one_command_leaves_the_others_and_reaches_one_not_started_yet() {
    let pool = runtime_pool(PoolConfig::single_worker());
    let runtime = key(215);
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
        key: runtime,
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
        key: runtime,
        id: second_request.id,
        result: Ok(clipboard_written()),
    })
    .unwrap();
    assert_eq!(second.wait().unwrap(), CommandOutcome::Completed);
    assert_eq!(
        inspect(
            &pool,
            runtime,
            "`${globalThis.started} ${globalThis.finished}`"
        ),
        "2 1"
    );
    pool.shutdown();
}

#[test]
fn command_cancellation_consumes_an_already_queued_response_without_ending_the_lifecycle() {
    let pool = runtime_pool(PoolConfig::single_worker());
    let runtime = key(213);
    let blocker = key(214);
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
        key: runtime,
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
                key: runtime,
                arguments: CommandArgumentValue::Null,
                capture: None,
            },
            None,
        )
        .unwrap();
    let pending = pool.receive_request().unwrap();
    wait_for_state(&pool, runtime, ExtensionState::AwaitingHostWork);
    let (gate, blocked) = block_the_worker(&pool, blocker);
    pool.cancel_command(runtime, invocation).unwrap();
    pool.respond(HostResponse {
        key: runtime,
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
        key: runtime,
        id: followup.id,
        result: Ok(success::<operations::list_documents>(vec![])),
    })
    .unwrap();
    assert_eq!(execution.wait().unwrap(), CommandOutcome::Cancelled);
    assert_eq!(inspect(&pool, runtime, "cancelledCode"), "Cancelled");
    pool.shutdown();
}

/// Loads an extension and parks the evaluation of its first module, `setup`,
/// on a host request, and that of its second on a promise nothing settles.
/// `answer` responds to what `setup` itself requests.
fn park_two_invocations(
    pool: &RuntimePool,
    runtime: ExtensionKey,
    setup: &str,
    answer: impl FnOnce(),
) -> (RuntimeExecution, RuntimeExecution) {
    let setup = format!(
        "{setup}\nimport {{ workbench as parking }} from 'knot'; await parking.writeClipboardText('wait');"
    );
    load_phases(pool, runtime, &[&setup, "await new Promise(() => {});"]);
    let waiting = evaluate(pool, runtime, ConfigPhase::PreInit);
    answer();
    assert_eq!(
        pool.receive_request().unwrap().operation,
        clipboard_operation("wait")
    );
    let parked = evaluate(pool, runtime, ConfigPhase::PostInit);
    wait_for_state(pool, runtime, ExtensionState::AwaitingHostWork);
    (waiting, parked)
}

/// Holds the single worker in `blocker`'s turn until the returned gate is
/// released, so tasks queued on other isolates wait without starting.
fn block_the_worker(
    pool: &RuntimePool,
    blocker: ExtensionKey,
) -> (Arc<TestGate>, RuntimeExecution) {
    load_phases(pool, blocker, &["__knotTestBarrier()"]);
    let gate = Arc::new(TestGate::default());
    pool.capsule(blocker)
        .unwrap()
        .install_test_barrier(Arc::clone(&gate));
    let blocked = evaluate(pool, blocker, ConfigPhase::PreInit);
    gate.wait_until_entered();
    (gate, blocked)
}

#[test]
fn queued_executions_that_never_started_report_unload_and_fatal_failure() {
    let pool = runtime_pool(PoolConfig::single_worker());
    let unloaded = key(1);
    let terminated = key(2);
    load_phases(&pool, unloaded, &["42"]);
    load_phases(&pool, terminated, &["42"]);
    let (gate, blocked) = block_the_worker(&pool, key(3));
    let cancelled = evaluate(&pool, unloaded, ConfigPhase::PreInit);
    let failed = evaluate(&pool, terminated, ConfigPhase::PreInit);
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
    let pool = runtime_pool(PoolConfig::single_worker());
    let runtime = key(1);
    let (waiting, parked) = park_two_invocations(&pool, runtime, "", || {});
    pool.shutdown();
    for execution in [waiting, parked] {
        assert_eq!(
            pollster::block_on(execution).unwrap_err().kind(),
            RuntimeErrorKind::Cancelled
        );
    }

    let pool = runtime_pool(PoolConfig::single_worker());
    let runtime = key(2);
    let (waiting, parked) = park_two_invocations(&pool, runtime, "", || {});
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
    let pool = runtime_pool(PoolConfig::single_worker());
    let runtime = key(1);
    let tree_registration = TreeProviderRegistrationId::new(1);
    let registration = CommandRegistrationId::new(2);
    let setup = format!(
        r#"{SEMANTIC_PROVIDERS}
import {{ commands }} from "knot";
await commands.register("wait", async () => {{ await workbench.writeClipboardText("command wait"); }});
"#
    );
    let (waiting, parked) = park_two_invocations(&pool, runtime, &setup, || {
        answer_semantic_providers(
            &pool,
            runtime,
            tree_registration,
            ProviderRegistrationId::new(3),
        );
        let request = pool.receive_request().unwrap();
        pool.respond(HostResponse {
            key: runtime,
            id: request.id,
            result: Ok(success::<operations::register_command>(registration)),
        })
        .unwrap();
    });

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
    wait_for_state(&pool, runtime, ExtensionState::AwaitingHostWork);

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

const DROPPED_PROVIDER: ProviderRegistrationId = ProviderRegistrationId::new(908);

/// Loads a package that serves completions with `provider`, the body of
/// `provideCompletions(request, context)`, beside [`SCRIPT_COMMAND`].
fn load_completion_provider(pool: &RuntimePool, runtime: ExtensionKey, provider: &str) {
    let source = format!(
        r#"
import {{ completionContract, documents, keymaps, workbench }} from "knot";
globalThis.workbench = workbench;
await completionContract.serve({{
  async provideCompletions(request, context) {{ {provider} }},
}});
"#
    );
    let setup = load_with_script_command(
        pool,
        runtime,
        IsolateConfig::default(),
        "file:///fixtures/dropped-provider.js",
        &source,
    );
    let request = pool.receive_request().unwrap();
    respond(
        pool,
        &request,
        success::<operations::serve_contract>(DROPPED_PROVIDER),
    );
    setup.wait().unwrap();
}

fn respond(
    pool: &RuntimePool,
    request: &HostRequest,
    response: knot_protocol::declarations::DeclaredResponse,
) {
    pool.respond(HostResponse {
        key: request.key,
        id: request.id,
        result: Ok(response),
    })
    .unwrap();
}

#[test]
fn a_dropped_provider_call_consumes_its_already_queued_response() {
    let pool = runtime_pool(PoolConfig::single_worker());
    let runtime = key(216);
    load_completion_provider(
        &pool,
        runtime,
        r#"
try { await workbench.writeClipboardText("pending"); }
catch (error) { globalThis.cancelledCode = error.code; }
return new Promise(() => {});
"#,
    );
    let call = pool
        .call_provider(runtime, completion_call(DROPPED_PROVIDER, ""))
        .unwrap();
    let pending = pool.receive_request().unwrap();
    wait_for_state(&pool, runtime, ExtensionState::AwaitingHostWork);
    let (gate, blocked) = block_the_worker(&pool, key(217));
    drop(call);
    respond(&pool, &pending, clipboard_written());
    gate.wait();
    blocked.wait().unwrap();
    assert_eq!(inspect(&pool, runtime, "cancelledCode"), "Cancelled");
    pool.shutdown();
}

#[test]
fn a_provider_call_dropped_during_its_keybinding_batch_releases_later_responses() {
    let pool = runtime_pool(PoolConfig::single_worker());
    let runtime = key(218);
    load_completion_provider(
        &pool,
        runtime,
        r#"keymaps.bind("cmd-a", "file.new"); return new Promise(() => {});"#,
    );
    let call = pool
        .call_provider(runtime, completion_call(DROPPED_PROVIDER, ""))
        .unwrap();
    let batch = pool.receive_request().unwrap();
    wait_for_state(&pool, runtime, ExtensionState::AwaitingHostWork);
    drop(call);
    let other = start(&pool, runtime, "workbench.writeClipboardText('other')");
    let request = pool.receive_request().unwrap();
    respond(&pool, &request, clipboard_written());
    respond(&pool, &batch, keybindings_applied(None));
    assert_eq!(other.wait().unwrap(), CommandOutcome::Completed);
    pool.shutdown();
}

#[test]
fn a_dropped_provider_call_logs_only_its_abort_listeners_rejections() {
    let captured = CapturedLog::default();
    captured.install();
    let pool = runtime_pool(PoolConfig::single_worker());
    let runtime = key(219);
    let setup = pool
        .execute_fixture_module(
            runtime,
            "file:///fixtures/dropped-tree.js",
            r#"
import { completionContract, workbench } from "knot";
await workbench.registerView({ id: "example.tree", title: "Tree", content: { kind: "tree", provider: {
  async getChildren() { await workbench.writeClipboardText("tree"); return []; },
} } });
await completionContract.serve({
  provideCompletions(request, context) {
    context.signal.addEventListener("abort", async () => { throw new Error("listener boom"); });
    return new Promise(() => {});
  },
});
"#,
        )
        .unwrap();
    let tree_registration = TreeProviderRegistrationId::new(911);
    for value in [
        success::<operations::register_tree_provider>(tree_registration),
        success::<operations::serve_contract>(DROPPED_PROVIDER),
    ] {
        let request = pool.receive_request().unwrap();
        respond(&pool, &request, value);
    }
    setup.wait().unwrap();
    let tree = pool
        .request_tree_children(
            runtime,
            TreeChildrenRequest {
                registration: tree_registration,
                window: "1".into(),
                view: knot_protocol::ViewId::new(1),
                key: None,
                parent_id: None,
                after: None,
                count: 0,
                generation: 1,
            },
        )
        .unwrap();
    pool.receive_request().unwrap();
    wait_for_state(&pool, runtime, ExtensionState::AwaitingHostWork);
    drop(tree);
    wait_for_state(&pool, runtime, ExtensionState::Idle);
    assert!(!captured.text().contains("ERROR"), "{}", captured.text());

    let call = pool
        .call_provider(runtime, completion_call(DROPPED_PROVIDER, ""))
        .unwrap();
    wait_for_state(&pool, runtime, ExtensionState::AwaitingHostWork);
    drop(call);
    wait_for_state(&pool, runtime, ExtensionState::Idle);
    let text = captured.text();
    let errors: Vec<_> = text.lines().filter(|line| line.contains("ERROR")).collect();
    assert_eq!(errors.len(), 1, "{text}");
    assert!(errors[0].contains("listener boom"), "{text}");
    pool.shutdown();
}
