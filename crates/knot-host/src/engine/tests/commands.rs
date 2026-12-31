use super::*;
use knot_protocol::CommandInvokeDispatch;
use std::collections::BTreeMap;

#[test]
fn command_registration_delivers_arguments_and_captured_buffer() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(51);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    let registration = CommandRegistrationId::new(81);
    let setup = pool
        .execute_fixture_module(
            runtime,
            "file:///fixtures/command-registration.js",
            r#"
                import * as knot from "knot"; const { commands } = knot;
                globalThis.commandRegistration = await commands.register(
                  "knot.fixture.arguments",
                  async (context) => {
                    globalThis.commandArguments = context.arguments;
                    globalThis.commandSnapshot = await context.buffer.snapshot();
                  },
                );
            "#,
        )
        .unwrap();
    let request = pool
        .receive_request_timeout(Duration::from_secs(1))
        .unwrap();
    assert_eq!(request.invocation, None);
    assert_eq!(
        request.operation,
        operation::<operations::register_command>("knot.fixture.arguments".into())
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: request.id,
        result: Ok(success::<operations::register_command>(registration)),
    })
    .unwrap();
    setup.wait().unwrap();

    let arguments = CommandArgumentValue::Object(BTreeMap::from([
        ("enabled".into(), CommandArgumentValue::Boolean(true)),
        (
            "values".into(),
            CommandArgumentValue::Array(vec![
                CommandArgumentValue::Null,
                CommandArgumentValue::Number(3.5),
                CommandArgumentValue::String("lambda-λ".into()),
            ]),
        ),
    ]));
    let invocation = CommandInvocationId::new(901);
    let execution = pool
        .invoke_command(
            runtime,
            CommandInvocation {
                id: invocation,
                name: "test.command".into(),
                registration,
                extension: runtime.extension,
                lifecycle: runtime.lifecycle,
                arguments,
                capture: None,
            },
            Some(BufferHandle::new(17)),
        )
        .unwrap();
    let snapshot = pool
        .receive_request_timeout(Duration::from_secs(1))
        .unwrap();
    assert_eq!(snapshot.invocation, Some(invocation));
    assert_eq!(
        snapshot.operation,
        operation::<operations::snapshot>(operations::SnapshotArguments {
            buffer: BufferHandle::new(17),
            range: None,
        })
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: snapshot.id,
        result: Ok(success::<operations::snapshot>(TextSnapshot {
            text: SnapshotText::from_utf8("captured"),
            range: ByteRange {
                start_byte_offset: 0,
                end_byte_offset: 8,
            },
            revision: 4,
        })),
    })
    .unwrap();
    assert_eq!(execution.wait().unwrap(), CommandOutcome::Completed);
    pool.execute(
        runtime,
        "verify-command-registration.js",
        r#"
            if (!globalThis.commandArguments.enabled
                || globalThis.commandArguments.values[1] !== 3.5
                || globalThis.commandArguments.values[2] !== "lambda-λ") {
              throw new Error("command arguments were not preserved");
            }
            if (globalThis.commandSnapshot.text !== "captured"
                || globalThis.commandSnapshot.revision !== 4) {
              throw new Error("captured buffer was not used");
            }
        "#,
    )
    .unwrap()
    .wait()
    .unwrap();
    pool.shutdown();
}

#[test]
fn command_registration_errors_are_stable_and_disposal_removes_the_handler() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(52);
    pool.load(runtime, IsolateConfig::default()).unwrap();

    let duplicate = pool
        .execute_fixture_module(
            runtime,
            "file:///fixtures/duplicate-command.js",
            r#"
                import * as knot from "knot"; const { commands } = knot;
                await commands.register("fixture.copy", () => {});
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
        result: Err(test_failure("CommandNameInUse")),
    })
    .unwrap();
    let error = duplicate.wait().unwrap_err();
    assert_eq!(error.kind(), RuntimeErrorKind::Rejection);
    assert!(error.message().contains("CommandNameInUse"), "{error}");

    let registration = CommandRegistrationId::new(82);
    let setup = pool
        .execute_fixture_module(
            runtime,
            "file:///fixtures/disposable-command.js",
            r#"
                import * as knot from "knot"; const { commands } = knot;
                globalThis.disposableCommand = await commands.register(
                  "knot.fixture.disposable",
                  () => { globalThis.disposedHandlerRan = true; },
                );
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

    let disposal = pool
        .execute(
            runtime,
            "dispose-command.js",
            "globalThis.disposableCommand[Symbol.asyncDispose]()",
        )
        .unwrap();
    let request = pool
        .receive_request_timeout(Duration::from_secs(1))
        .unwrap();
    assert_eq!(
        request.operation,
        operation::<operations::unregister_command>(operations::CommandRegistrationArguments {
            registration
        })
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: request.id,
        result: Ok(success::<operations::unregister_command>(())),
    })
    .unwrap();
    disposal.wait().unwrap();

    let outcome = pool
        .invoke_command(
            runtime,
            CommandInvocation {
                id: CommandInvocationId::new(902),
                name: "test.command".into(),
                registration,
                extension: runtime.extension,
                lifecycle: runtime.lifecycle,
                arguments: CommandArgumentValue::Null,
                capture: None,
            },
            None,
        )
        .unwrap()
        .wait()
        .unwrap();
    assert!(matches!(outcome, CommandOutcome::HandlerFailure { .. }));
    pool.execute(
        runtime,
        "verify-disposed-command.js",
        "if (globalThis.disposedHandlerRan) throw new Error('disposed handler ran')",
    )
    .unwrap()
    .wait()
    .unwrap();
    pool.shutdown();
}

#[test]
fn command_same_runtime_nesting_preserves_order_and_frame_attribution() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(53);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    let outer_registration = CommandRegistrationId::new(83);
    let inner_registration = CommandRegistrationId::new(84);
    let setup = pool
        .execute_fixture_module(
            runtime,
            "file:///fixtures/nested-commands.js",
            r#"
                import * as knot from "knot"; const { commands, editor } = knot;
                globalThis.commandEvents = [];
                await commands.register("knot.fixture.outer", async () => {
                  globalThis.commandEvents.push("outer-before");
                  const outcome = await commands.invoke("knot.fixture.inner", null);
                  globalThis.commandEvents.push(`inner-${outcome.kind}`);
                  await editor.activeBuffer();
                  globalThis.commandEvents.push("outer-after");
                });
                await commands.register("knot.fixture.inner", async (context) => {
                  globalThis.commandEvents.push("inner-before");
                  await context.buffer.snapshot();
                  globalThis.commandEvents.push("inner-after");
                });
            "#,
        )
        .unwrap();
    for registration in [outer_registration, inner_registration] {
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
    }
    setup.wait().unwrap();

    let outer = CommandInvocationId::new(903);
    let inner = CommandInvocationId::new(904);
    let execution = pool
        .invoke_command(
            runtime,
            CommandInvocation {
                id: outer,
                name: "test.command".into(),
                registration: outer_registration,
                extension: runtime.extension,
                lifecycle: runtime.lifecycle,
                arguments: CommandArgumentValue::Null,
                capture: None,
            },
            Some(BufferHandle::new(23)),
        )
        .unwrap();
    let invoke = pool
        .receive_request_timeout(Duration::from_secs(1))
        .unwrap();
    assert_eq!(invoke.invocation, Some(outer));
    assert!(
        invoke
            .operation
            .arguments::<operations::invoke_command>()
            .is_some()
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: invoke.id,
        result: Ok(success::<operations::invoke_command>(
            CommandInvokeDispatch::Inline {
                invocation: inner,
                registration: inner_registration,
            },
        )),
    })
    .unwrap();

    let snapshot = pool
        .receive_request_timeout(Duration::from_secs(1))
        .unwrap();
    assert_eq!(snapshot.invocation, Some(inner));
    assert_eq!(
        snapshot.operation,
        operation::<operations::snapshot>(operations::SnapshotArguments {
            buffer: BufferHandle::new(23),
            range: None,
        })
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: snapshot.id,
        result: Ok(success::<operations::snapshot>(TextSnapshot {
            text: SnapshotText::from_utf8("nested"),
            range: ByteRange {
                start_byte_offset: 0,
                end_byte_offset: 6,
            },
            revision: 1,
        })),
    })
    .unwrap();

    let completion = pool
        .receive_request_timeout(Duration::from_secs(1))
        .unwrap();
    assert_eq!(completion.invocation, Some(inner));
    assert_eq!(
        completion.operation,
        operation::<operations::complete_inline_command>(operations::InlineArguments {
            invocation: inner,
            outcome: CommandOutcome::Completed,
        })
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: completion.id,
        result: Ok(success::<operations::complete_inline_command>(())),
    })
    .unwrap();

    let active = pool
        .receive_request_timeout(Duration::from_secs(1))
        .unwrap();
    assert_eq!(active.invocation, Some(outer));
    assert_eq!(
        active.operation,
        operation::<operations::active_buffer>(operations::ContextArguments { target: None })
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: active.id,
        result: Ok(success::<operations::active_buffer>(Some(
            BufferHandle::new(23),
        ))),
    })
    .unwrap();
    assert_eq!(execution.wait().unwrap(), CommandOutcome::Completed);
    assert_eq!(
        &*pool
            .execute(
                runtime,
                "nested-order.js",
                "globalThis.commandEvents.join(',')"
            )
            .unwrap()
            .wait()
            .unwrap()
            .value,
        "outer-before,inner-before,inner-after,inner-completed,outer-after"
    );
    pool.shutdown();
}

#[test]
fn a_command_invoked_before_its_registration_reply_waits_for_its_handler() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(216);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    let outer = CommandRegistrationId::new(87);
    let inner = CommandRegistrationId::new(88);
    let setup = pool
        .execute_fixture_module(
            runtime,
            "file:///fixtures/early-call.js",
            r#"
import { commands } from "knot";
await commands.register("early.outer", async () => {
  await commands.register("early.inner", () => { globalThis.innerRan = true; });
});
"#,
        )
        .unwrap();
    let request = pool.receive_request().unwrap();
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: request.id,
        result: Ok(success::<operations::register_command>(outer)),
    })
    .unwrap();
    setup.wait().unwrap();

    // The application knows the inner registration once it handles the
    // request, so it may call it before the reply installs the handler.
    let registering = pool
        .invoke_command(runtime, command_invocation(runtime, 1, outer), None)
        .unwrap();
    let registration = pool.receive_request().unwrap();
    assert_eq!(
        registration.operation,
        operation::<operations::register_command>("early.inner".into())
    );
    let early = pool
        .invoke_command(runtime, command_invocation(runtime, 2, inner), None)
        .unwrap();
    wait_for_state(&pool, runtime, ExtensionState::AwaitingHostWork);
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: registration.id,
        result: Ok(success::<operations::register_command>(inner)),
    })
    .unwrap();
    assert_eq!(registering.wait().unwrap(), CommandOutcome::Completed);
    assert_eq!(early.wait().unwrap(), CommandOutcome::Completed);
    pool.execute(
        runtime,
        "verify-early-call.js",
        "if (!globalThis.innerRan) throw new Error('inner command did not run')",
    )
    .unwrap()
    .wait()
    .unwrap();
    pool.shutdown();
}

#[test]
fn an_early_call_runs_once_its_handler_is_installed_while_later_registrations_wait() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(217);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    let outer = CommandRegistrationId::new(89);
    let inner = CommandRegistrationId::new(90);
    let later = CommandRegistrationId::new(91);
    let setup = pool
        .execute_fixture_module(
            runtime,
            "file:///fixtures/early-call-chain.js",
            r#"
import { commands } from "knot";
await commands.register("early.outer", async () => {
  await commands.register("early.inner", () => { globalThis.innerRan = true; });
  await commands.register("early.later", () => {});
});
"#,
        )
        .unwrap();
    let request = pool.receive_request().unwrap();
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: request.id,
        result: Ok(success::<operations::register_command>(outer)),
    })
    .unwrap();
    setup.wait().unwrap();

    let registering = pool
        .invoke_command(runtime, command_invocation(runtime, 1, outer), None)
        .unwrap();
    let registration = pool.receive_request().unwrap();
    let early = pool
        .invoke_command(runtime, command_invocation(runtime, 2, inner), None)
        .unwrap();
    wait_for_state(&pool, runtime, ExtensionState::AwaitingHostWork);
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: registration.id,
        result: Ok(success::<operations::register_command>(inner)),
    })
    .unwrap();
    // The next registration is in flight; the early call runs anyway.
    let next = pool.receive_request().unwrap();
    assert_eq!(
        next.operation,
        operation::<operations::register_command>("early.later".into())
    );
    assert_eq!(early.wait().unwrap(), CommandOutcome::Completed);
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: next.id,
        result: Ok(success::<operations::register_command>(later)),
    })
    .unwrap();
    assert_eq!(registering.wait().unwrap(), CommandOutcome::Completed);
    pool.shutdown();
}

#[test]
fn command_handlers_classify_invalid_arguments_and_failures() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(55);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    let invalid_registration = CommandRegistrationId::new(86);
    let failing_registration = CommandRegistrationId::new(87);
    let setup = pool
        .execute_fixture_module(
            runtime,
            "file:///fixtures/command-failures.js",
            r#"
                import * as knot from "knot"; const { commands } = knot;
                await commands.register("knot.fixture.invalid", () => {
                  commands.invalidArguments("expected object argument");
                });
                await commands.register("knot.fixture.failure", () => {
                  throw new Error("expected handler failure");
                });
            "#,
        )
        .unwrap();
    for registration in [invalid_registration, failing_registration] {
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
    }
    setup.wait().unwrap();

    let invalid = pool
        .invoke_command(
            runtime,
            CommandInvocation {
                id: CommandInvocationId::new(906),
                name: "test.command".into(),
                registration: invalid_registration,
                extension: runtime.extension,
                lifecycle: runtime.lifecycle,
                arguments: CommandArgumentValue::String("wrong".into()),
                capture: None,
            },
            None,
        )
        .unwrap()
        .wait()
        .unwrap();
    assert!(matches!(
        invalid,
        CommandOutcome::InvalidArgument { ref message }
            if message.contains("expected object argument")
    ));

    let failure = pool
        .invoke_command(
            runtime,
            CommandInvocation {
                id: CommandInvocationId::new(907),
                name: "test.command".into(),
                registration: failing_registration,
                extension: runtime.extension,
                lifecycle: runtime.lifecycle,
                arguments: CommandArgumentValue::Null,
                capture: None,
            },
            None,
        )
        .unwrap()
        .wait()
        .unwrap();
    assert!(matches!(
        failure,
        CommandOutcome::HandlerFailure { ref message }
            if message.contains("expected handler failure")
    ));
    pool.shutdown();
}

#[test]
fn command_forced_termination_is_fatal_and_does_not_poison_a_neighbor() {
    let pool = RuntimePool::new(PoolConfig::with_manual_timers(
        NonZeroUsize::new(2).unwrap(),
    ));
    let runaway = key(56);
    let neighbor = key(57);
    pool.load(runaway, IsolateConfig::default()).unwrap();
    pool.load(neighbor, IsolateConfig::default()).unwrap();
    let registration = CommandRegistrationId::new(88);
    let setup = pool
        .execute_fixture_module(
            runaway,
            "file:///fixtures/runaway-command.js",
            r#"
                import * as knot from "knot"; const { commands } = knot;
                await commands.register("knot.fixture.runaway", () => {
                  __knotTestEntered();
                  while (true) {}
                });
            "#,
        )
        .unwrap();
    let request = pool
        .receive_request_timeout(Duration::from_secs(1))
        .unwrap();
    pool.respond(HostResponse {
        extension: runaway.extension,
        lifecycle: runaway.lifecycle,
        id: request.id,
        result: Ok(success::<operations::register_command>(registration)),
    })
    .unwrap();
    setup.wait().unwrap();

    let (entered_sender, entered) = mpsc::channel();
    pool.capsule(runaway)
        .unwrap()
        .install_test_entered_signal(entered_sender);
    let termination = pool.termination_handle(runaway).unwrap();
    let execution = pool
        .invoke_command(
            runaway,
            CommandInvocation {
                id: CommandInvocationId::new(908),
                name: "test.command".into(),
                registration,
                extension: runaway.extension,
                lifecycle: runaway.lifecycle,
                arguments: CommandArgumentValue::Null,
                capture: None,
            },
            None,
        )
        .unwrap();
    entered.recv_timeout(Duration::from_secs(1)).unwrap();
    assert!(termination.terminate());
    assert_eq!(
        execution.wait().unwrap_err().kind(),
        RuntimeErrorKind::Terminated
    );
    assert_eq!(
        &*pool
            .execute(neighbor, "neighbor-after-command.js", "6 * 7")
            .unwrap()
            .wait()
            .unwrap()
            .value,
        "42"
    );
    assert!(pool.execute(runaway, "late-command.js", "1").is_err());
    pool.shutdown();
}

#[test]
fn invalid_command_arguments_have_a_stable_javascript_name() {
    let capsule = RuntimeCapsule::new(key(1), IsolateConfig::default()).unwrap();
    capsule
        .execute_fixture_module(
            "file:///fixtures/invalid-arguments.js",
            r#"
                import * as knot from "knot"; const { commands } = knot;
                try { commands.invalidArguments("expected"); }
                catch (error) { globalThis.hostErrorName = error.name; }
            "#,
        )
        .unwrap();
    assert_eq!(
        &*capsule
            .execute("invalid-arguments-name.js", "hostErrorName")
            .unwrap()
            .value,
        "InvalidCommandArgumentsError"
    );
}
