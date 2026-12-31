use super::*;
use knot_protocol::IconRef;

#[test]
fn provider_self_disposal_acknowledges_without_waiting_for_its_callback() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(194);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    let setup = pool.execute_fixture_module(runtime, "file:///fixtures/self-disposal.js", r#"
      import { completionContract, editor, workbench } from "knot";
      globalThis.treeCalls = 0;
      globalThis.completionCalls = 0;
      globalThis.tree = await workbench.registerView({ id: "example.outline", title: "Outline", content: { kind: "tree", provider: {
        async getChildren() { treeCalls++; await tree[Symbol.asyncDispose](); globalThis.treeReleased = true; return []; },
      } } });
      globalThis.completion = await completionContract.serve({
        async provideCompletions() { completionCalls++; await completion[Symbol.asyncDispose](); globalThis.completionReleased = true; return { items: [] }; },
      });
    "#).unwrap();
    for value in [
        success::<operations::register_tree_provider>(TreeProviderRegistrationId::new(906)),
        success::<operations::serve_contract>(ProviderRegistrationId::new(907)),
    ] {
        let request = pool.receive_request().unwrap();
        pool.respond(HostResponse {
            extension: runtime.extension,
            lifecycle: runtime.lifecycle,
            id: request.id,
            result: Ok(value),
        })
        .unwrap();
    }
    setup.wait().unwrap();
    let tree = pool
        .request_tree_children(
            runtime,
            TreeChildrenRequest {
                registration: TreeProviderRegistrationId::new(906),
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
    let release = pool.receive_request().unwrap();
    assert!(
        release
            .operation
            .arguments::<operations::unregister_tree_provider>()
            .is_some()
    );
    let queued = pool
        .request_tree_children(
            runtime,
            TreeChildrenRequest {
                registration: TreeProviderRegistrationId::new(906),
                window: "1".into(),
                view: knot_protocol::ViewId::new(1),
                key: None,
                parent_id: None,
                after: None,
                count: 0,
                generation: 2,
            },
        )
        .unwrap();
    drop(queued);
    // Native unregistration drops its receiver before replying to self-disposal.
    drop(tree);
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: release.id,
        result: Ok(success::<operations::unregister_tree_provider>(())),
    })
    .unwrap();
    assert_eq!(
        &*pool
            .execute(
                runtime,
                "verify-tree-self-disposal.js",
                "`${treeReleased}:${treeCalls}`"
            )
            .unwrap()
            .wait()
            .unwrap()
            .value,
        "true:1"
    );
    let completion = pool
        .call_provider(
            runtime,
            completion_call(ProviderRegistrationId::new(907), ""),
        )
        .unwrap();
    let release = pool.receive_request().unwrap();
    assert!(
        release
            .operation
            .arguments::<operations::unregister_provider>()
            .is_some()
    );
    drop(completion);
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: release.id,
        result: Ok(success::<operations::unregister_provider>(())),
    })
    .unwrap();
    assert_eq!(
        &*pool
            .execute(
                runtime,
                "verify-completion-self-disposal.js",
                "`${completionReleased}:${completionCalls}`"
            )
            .unwrap()
            .wait()
            .unwrap()
            .value,
        "true:1"
    );
    assert!(
        pool.capsule(runtime)
            .unwrap()
            .local_state
            .pending
            .lock()
            .is_empty()
    );
    pool.shutdown();
}

#[test]
fn a_dropped_completion_call_aborts_its_signal() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(196);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    let setup = pool
        .execute_fixture_module(
            runtime,
            "file:///fixtures/provider-signal.js",
            r#"
      import { completionContract } from "knot";
      globalThis.aborted = [];
      globalThis.started = 0;
      await completionContract.serve({
        provideCompletions(request, context) {
          started++;
          context.signal.addEventListener("abort", () => aborted.push(request.prefix));
          return new Promise(() => {});
        },
      });
    "#,
        )
        .unwrap();
    let request = pool.receive_request().unwrap();
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: request.id,
        result: Ok(success::<operations::serve_contract>(
            ProviderRegistrationId::new(908),
        )),
    })
    .unwrap();
    setup.wait().unwrap();

    let superseded = pool
        .call_provider(
            runtime,
            completion_call(ProviderRegistrationId::new(908), "old"),
        )
        .unwrap();
    let current = pool
        .call_provider(
            runtime,
            completion_call(ProviderRegistrationId::new(908), "new"),
        )
        .unwrap();
    // A call dropped before it starts never runs, so wait for both to start.
    while &*pool
        .execute(runtime, "read-started.js", "String(started)")
        .unwrap()
        .wait()
        .unwrap()
        .value
        != "2"
    {}
    drop(superseded);
    let aborted = || {
        pool.execute(runtime, "read-aborted.js", "aborted.join()")
            .unwrap()
            .wait()
            .unwrap()
            .value
            .to_string()
    };
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let observed = aborted();
        if observed == "old" {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the dropped call's signal never aborted\n  expected: old\n  observed: {observed}"
        );
    }
    // Only the dropped call aborted; the live one keeps running.
    assert_eq!(aborted(), "old");
    drop(current);
    pool.shutdown();
}

#[test]
fn semantic_provider_callbacks_preserve_typed_generations_and_recover_from_failures() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(61);
    let tree_registration = TreeProviderRegistrationId::new(91);
    let completion_registration = ProviderRegistrationId::new(92);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    install_semantic_providers(&pool, runtime, tree_registration, completion_registration);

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
                generation: 8,
            },
        )
        .unwrap()
        .wait()
        .unwrap();
    assert_eq!(tree.registration, tree_registration);
    assert_eq!(tree.generation, 8);
    let item = &tree.result.unwrap().items[0];
    assert_eq!(item.id, "root");
    assert_eq!(item.icon, Some(IconRef::Name("symbol".to_owned())));
    assert_eq!(
        item.actions[0].icon,
        Some(IconRef::Name("action.open".to_owned()))
    );
    assert_eq!(
        item.actions[1].icon,
        Some(IconRef::Folder {
            folder: "src".to_owned()
        })
    );
    assert_eq!(
        item.actions[2].icon,
        Some(IconRef::File {
            file: "main.rs".to_owned()
        })
    );
    assert_eq!(
        item.collapsible_state,
        knot_protocol::TreeCollapsibleState::Expanded
    );

    let tree_failure = pool
        .request_tree_children(
            runtime,
            TreeChildrenRequest {
                registration: tree_registration,
                window: "1".into(),
                view: knot_protocol::ViewId::new(1),
                key: None,
                parent_id: Some("failure".into()),
                after: None,
                count: 0,
                generation: 9,
            },
        )
        .unwrap()
        .wait()
        .unwrap();
    assert!(
        tree_failure
            .result
            .unwrap_err()
            .message
            .contains("expected tree failure")
    );

    let completion = pool
        .call_provider(runtime, completion_call(completion_registration, "pre"))
        .unwrap()
        .wait()
        .unwrap();
    let items: serde_json::Value = serde_json::from_str(&completion.unwrap()).unwrap();
    assert_eq!(items["items"][0]["label"], "preItem");

    let completion_failure = pool
        .call_provider(runtime, completion_call(completion_registration, "failure"))
        .unwrap()
        .wait()
        .unwrap();
    assert!(
        completion_failure
            .unwrap_err()
            .contains("expected completion failure")
    );

    let invalidate = pool
        .execute(
            runtime,
            "invalidate-tree.js",
            "globalThis.treeProvider.invalidate('root')",
        )
        .unwrap();
    let request = pool
        .receive_request_timeout(Duration::from_secs(1))
        .unwrap();
    assert_eq!(
        request.operation,
        operation::<operations::invalidate_tree_provider>(operations::TreeInvalidationArguments {
            registration: tree_registration,
            parent_id: Some("root".into()),
            window: None,
            key: None,
        })
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: request.id,
        result: Ok(success::<operations::invalidate_tree_provider>(())),
    })
    .unwrap();
    invalidate.wait().unwrap();
    pool.shutdown();
}

#[test]
fn a_waiting_provider_callback_does_not_hold_back_the_next_provider_call() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(62);
    let neighbor = key(63);
    let tree_registration = TreeProviderRegistrationId::new(93);
    let completion_registration = ProviderRegistrationId::new(94);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    pool.load(neighbor, IsolateConfig::default()).unwrap();
    install_semantic_providers(&pool, runtime, tree_registration, completion_registration);

    let tree = pool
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
    let suspended = pool
        .receive_request_timeout(Duration::from_secs(1))
        .unwrap();
    assert_eq!(suspended.operation, clipboard_operation("tree wait"));
    let completion = pool
        .call_provider(runtime, completion_call(completion_registration, "queued"))
        .unwrap();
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
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: suspended.id,
        result: Ok(clipboard_written()),
    })
    .unwrap();
    tree.wait().unwrap();
    completion.wait().unwrap().unwrap();
    assert_eq!(
        &*pool
            .execute(
                runtime,
                "provider-order.js",
                "globalThis.providerEvents.join(',')"
            )
            .unwrap()
            .wait()
            .unwrap()
            .value,
        "tree-await-start,completion-queued,tree-await-end"
    );
    pool.shutdown();
}

#[test]
fn dropped_removed_and_unloaded_provider_requests_release_runtime_state() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(64);
    let tree_registration = TreeProviderRegistrationId::new(95);
    let completion_registration = ProviderRegistrationId::new(96);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    install_semantic_providers(&pool, runtime, tree_registration, completion_registration);

    let parked = pool
        .call_provider(runtime, completion_call(completion_registration, "await"))
        .unwrap();
    let parked_request = pool
        .receive_request_timeout(Duration::from_secs(1))
        .unwrap();
    drop(parked);
    wait_for_state(&pool, runtime, ExtensionState::Idle);
    assert_eq!(
        pool.respond(HostResponse {
            extension: runtime.extension,
            lifecycle: runtime.lifecycle,
            id: parked_request.id,
            result: Ok(clipboard_written()),
        }),
        Err(RuntimeResponseError::UnknownRequest)
    );

    let dropped = pool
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
                generation: 4,
            },
        )
        .unwrap();
    let pending = pool
        .receive_request_timeout(Duration::from_secs(1))
        .unwrap();
    drop(dropped);
    wait_for_state(&pool, runtime, ExtensionState::Idle);
    assert_eq!(
        pool.respond(HostResponse {
            extension: runtime.extension,
            lifecycle: runtime.lifecycle,
            id: pending.id,
            result: Ok(clipboard_written()),
        }),
        Err(RuntimeResponseError::UnknownRequest)
    );

    let disposal = pool
        .execute(
            runtime,
            "dispose-providers.js",
            "Promise.all([globalThis.treeProvider[Symbol.asyncDispose](), globalThis.completionProvider[Symbol.asyncDispose]()])",
        )
        .unwrap();
    for expected in [
        operation::<operations::unregister_tree_provider>(operations::TreeRegistrationArguments {
            registration: tree_registration,
        }),
        operation::<operations::unregister_provider>(operations::ProviderRegistrationArguments {
            registration: completion_registration,
        }),
    ] {
        let request = pool
            .receive_request_timeout(Duration::from_secs(1))
            .unwrap();
        assert_eq!(request.operation, expected);
        let result = match request.operation {
            operation
                if operation
                    .arguments::<operations::unregister_tree_provider>()
                    .is_some() =>
            {
                success::<operations::unregister_tree_provider>(())
            }
            operation
                if operation
                    .arguments::<operations::unregister_provider>()
                    .is_some() =>
            {
                success::<operations::unregister_provider>(())
            }
            _ => unreachable!(),
        };
        pool.respond(HostResponse {
            extension: runtime.extension,
            lifecycle: runtime.lifecycle,
            id: request.id,
            result: Ok(result),
        })
        .unwrap();
    }
    disposal.wait().unwrap();
    let removed = pool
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
                generation: 5,
            },
        )
        .unwrap()
        .wait()
        .unwrap();
    assert!(removed.result.unwrap_err().message.contains("disposed"));

    let removed_completion = pool
        .call_provider(runtime, completion_call(completion_registration, "removed"))
        .unwrap()
        .wait()
        .unwrap();
    assert!(removed_completion.unwrap_err().contains("disposed"));

    let unload_runtime = key(65);
    let unload_tree = TreeProviderRegistrationId::new(97);
    let unload_completion = ProviderRegistrationId::new(98);
    pool.load(unload_runtime, IsolateConfig::default()).unwrap();
    install_semantic_providers(&pool, unload_runtime, unload_tree, unload_completion);
    let pending_unload = pool
        .call_provider(unload_runtime, completion_call(unload_completion, "await"))
        .unwrap();
    let unload_request = pool
        .receive_request_timeout(Duration::from_secs(1))
        .unwrap();
    wait_for_state(&pool, unload_runtime, ExtensionState::AwaitingHostWork);
    pool.unload(unload_runtime).unwrap();
    assert_eq!(
        pending_unload.wait().unwrap_err().kind(),
        RuntimeErrorKind::Cancelled
    );
    assert_eq!(
        pool.respond(HostResponse {
            extension: unload_runtime.extension,
            lifecycle: unload_runtime.lifecycle,
            id: unload_request.id,
            result: Ok(clipboard_written()),
        }),
        Err(RuntimeResponseError::WrongExtension)
    );
    pool.shutdown();
}

#[test]
fn failing_commands_tree_providers_and_provider_calls_are_logged_with_a_stack() {
    let captured = CapturedLog::default();
    captured.install();
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(310);
    pool.load(
        runtime,
        IsolateConfig::named("@scope/logged", "Logged Package"),
    )
    .unwrap();
    let setup = pool
        .execute_fixture_module(
            runtime,
            "file:///fixtures/logged-failures.js",
            r#"
              import { commands, completionContract, workbench } from "knot";
              await commands.register("example.explode", () => { throw new Error("command boom"); });
              await workbench.registerView({ id: "example.outline", title: "Outline", content: { kind: "tree", provider: {
                async getChildren() { throw new Error("tree boom"); },
              } } });
              await completionContract.serve({
                async provideCompletions() { throw new Error("call boom"); },
              });
            "#,
        )
        .unwrap();
    let values = [
        success::<operations::register_command>(CommandRegistrationId::new(910)),
        success::<operations::register_tree_provider>(TreeProviderRegistrationId::new(911)),
        success::<operations::serve_contract>(ProviderRegistrationId::new(912)),
    ];
    for value in values {
        let request = pool.receive_request().unwrap();
        pool.respond(HostResponse {
            extension: runtime.extension,
            lifecycle: runtime.lifecycle,
            id: request.id,
            result: Ok(value),
        })
        .unwrap();
    }
    setup.wait().unwrap();
    let outcome = pool
        .invoke_command(
            runtime,
            command_invocation(runtime, 910, CommandRegistrationId::new(910)),
            None,
        )
        .unwrap()
        .wait()
        .unwrap();
    assert!(matches!(outcome, CommandOutcome::HandlerFailure { .. }));
    let tree = pool
        .request_tree_children(
            runtime,
            TreeChildrenRequest {
                registration: TreeProviderRegistrationId::new(911),
                window: "1".into(),
                view: knot_protocol::ViewId::new(1),
                key: None,
                parent_id: None,
                after: None,
                count: 0,
                generation: 1,
            },
        )
        .unwrap()
        .wait()
        .unwrap();
    assert!(tree.result.is_err());
    let call = pool
        .call_provider(
            runtime,
            completion_call(ProviderRegistrationId::new(912), ""),
        )
        .unwrap()
        .wait()
        .unwrap();
    assert!(call.is_err());
    pool.shutdown();
    let text = captured.text();
    for failure in ["command boom", "tree boom", "call boom"] {
        let lines: Vec<_> = text
            .lines()
            .filter(|line| line.contains("ERROR knot::extensions") && line.contains(failure))
            .collect();
        assert_eq!(lines.len(), 1, "{failure}: {text:?}");
        assert!(
            lines[0].contains(r#"package="Logged Package (@scope/logged)""#),
            "{text}"
        );
        assert!(lines[0].contains("stack="), "{text}");
    }
}
