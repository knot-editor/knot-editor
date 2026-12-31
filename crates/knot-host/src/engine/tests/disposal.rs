use super::*;

#[test]
fn every_disposer_shares_native_acknowledgement_and_retains_failure() {
    for failed in [false, true] {
        let pool = RuntimePool::new(PoolConfig::single_worker());
        let runtime = key(191);
        pool.load(runtime, IsolateConfig::default()).unwrap();
        let setup = execute_captured_fixture(
            &pool,
            runtime,
            "file:///fixtures/owned.js",
            r#"
          const { workbench } = knot;
          globalThis.buffer = await editor.activeBuffer();
          globalThis.owned = [
            await commands.register("owned", () => { throw new Error("disposed command ran"); }),
            await buffer.onDidChange(() => { throw new Error("disposed listener ran"); }),
            buffer.contributions,
            await workbench.registerView({ id: "example.outline", title: "Outline", content: { kind: "tree", provider: { getChildren() { throw new Error("disposed tree ran"); } } } }),
            await knot.completionContract.serve({ provideCompletions() { throw new Error("disposed completion ran"); } }),
          ];
        "#,
        );
        let responses = [
            success::<operations::active_buffer>(Some(BufferHandle::new(3))),
            success::<operations::register_command>(CommandRegistrationId::new(901)),
            success::<operations::subscribe_buffer_changes>(BufferSubscriptionId::new(902)),
            success::<operations::register_tree_provider>(TreeProviderRegistrationId::new(903)),
            success::<operations::serve_contract>(ProviderRegistrationId::new(904)),
        ];
        for value in responses {
            let request = pool.receive_request().unwrap();
            pool.respond(HostResponse {
                extension: runtime.extension,
                lifecycle: runtime.lifecycle,
                id: request.id,
                result: Ok(value),
            })
            .unwrap();
        }
        assert_eq!(setup.wait().unwrap(), CommandOutcome::Completed);
        let disposal = pool.execute(runtime, "dispose.js", r#"
          (async () => {
            globalThis.cleanup = owned.map((owner) => {
              const promise = owner[Symbol.asyncDispose]();
              if (promise !== owner[Symbol.asyncDispose]()) throw new Error("cleanup promise changed");
              return promise;
            });
            for (const mutation of [() => buffer.contributions.replace([], { ifRevision: 0 }), () => owned[3].invalidate()]) {
              let inactive = false;
              try { await mutation(); } catch (error) { if (error.code !== "OwnershipDisposed") throw error; inactive = true; }
              if (!inactive) throw new Error("ownership still active");
            }
            globalThis.cleanupResults = await Promise.allSettled(cleanup);
            for (let index = 0; index < owned.length; index++) {
              if (owned[index][Symbol.asyncDispose]() !== cleanup[index]) throw new Error("settled cleanup promise changed");
            }
          })()
        "#).unwrap();
        let operations = [
            (
                success::<operations::unregister_command>(()),
                test_failure("CommandNotFound"),
            ),
            (
                success::<operations::unsubscribe_buffer_changes>(()),
                test_failure("OwnershipDisposed"),
            ),
            (
                success::<operations::dispose_editor_contributions>(()),
                test_failure("BufferClosed"),
            ),
            (
                success::<operations::unregister_tree_provider>(()),
                test_failure("TreeProviderNotFound"),
            ),
            (
                success::<operations::unregister_provider>(()),
                test_failure("ProviderRegistrationNotFound"),
            ),
        ];
        for (value, error) in operations {
            let request = pool.receive_request().unwrap();
            pool.respond(HostResponse {
                extension: runtime.extension,
                lifecycle: runtime.lifecycle,
                id: request.id,
                result: if failed { Err(error) } else { Ok(value) },
            })
            .unwrap();
        }
        disposal.wait().unwrap();
        let expected = if failed {
            "rejected,rejected,rejected,rejected,rejected"
        } else {
            "fulfilled,fulfilled,fulfilled,fulfilled,fulfilled"
        };
        assert_eq!(
            &*pool
                .execute(
                    runtime,
                    "verify-cleanup.js",
                    "cleanupResults.map(result => result.status).join(',')"
                )
                .unwrap()
                .wait()
                .unwrap()
                .value,
            expected
        );
        assert!(
            pool.receive_request_timeout(Duration::from_millis(20))
                .is_none()
        );
        pool.dispatch_buffer_change(
            runtime,
            BufferSubscriptionId::new(902),
            BufferChange {
                buffer: BufferHandle::new(3),
                before_revision: 0,
                revision: 1,
                edits: vec![],
            },
        )
        .unwrap();
        pool.execute(runtime, "listener-drained.js", "42")
            .unwrap()
            .wait()
            .unwrap();
        let tree = pool
            .request_tree_children(
                runtime,
                TreeChildrenRequest {
                    registration: TreeProviderRegistrationId::new(903),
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
        assert!(tree.result.unwrap_err().message.contains("disposed"));
        let completion = pool
            .call_provider(
                runtime,
                completion_call(ProviderRegistrationId::new(904), ""),
            )
            .unwrap()
            .wait()
            .unwrap();
        assert!(completion.unwrap_err().contains("disposed"));
        pool.shutdown();
    }
}

#[test]
fn invalidation_cleanup_waits_for_earlier_native_acknowledgements() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(192);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    let setup = pool.execute_fixture_module(runtime, "file:///fixtures/ordering.js", r#"
      import { workbench } from "knot";
      globalThis.api = workbench;
      globalThis.tree = await workbench.registerView({ id: "example.outline", title: "Outline", content: { kind: "tree", provider: { getChildren() { return []; } } } });
    "#).unwrap();
    let request = pool.receive_request().unwrap();
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: request.id,
        result: Ok(success::<operations::register_tree_provider>(
            TreeProviderRegistrationId::new(905),
        )),
    })
    .unwrap();
    setup.wait().unwrap();
    let work = pool
        .execute(
            runtime,
            "ordered-disposal.js",
            r#"
      (async () => {
        const mutation = tree.invalidate("child");
        const cleanup = tree[Symbol.asyncDispose]();
        const acknowledged = cleanup.then(() => api.writeClipboardText("cleanup acknowledged"));
        await Promise.all([mutation, cleanup, acknowledged]);
      })()
    "#,
        )
        .unwrap();
    let invalidate = pool.receive_request().unwrap();
    let dispose = pool.receive_request().unwrap();
    assert!(
        invalidate
            .operation
            .arguments::<operations::invalidate_tree_provider>()
            .is_some()
    );
    assert!(
        dispose
            .operation
            .arguments::<operations::unregister_tree_provider>()
            .is_some()
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: dispose.id,
        result: Ok(success::<operations::unregister_tree_provider>(())),
    })
    .unwrap();
    assert!(
        pool.receive_request_timeout(Duration::from_millis(20))
            .is_none()
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: invalidate.id,
        result: Ok(success::<operations::invalidate_tree_provider>(())),
    })
    .unwrap();
    let acknowledgement = pool.receive_request().unwrap();
    assert_eq!(
        acknowledgement.operation,
        clipboard_operation("cleanup acknowledged")
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: acknowledgement.id,
        result: Ok(clipboard_written()),
    })
    .unwrap();
    work.wait().unwrap();
    pool.shutdown();
}

#[test]
fn await_using_releases_a_handle_when_its_scope_exits() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(194);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    let setup = pool.execute_fixture_module(runtime, "file:///fixtures/using.js", r#"
      import { workbench } from "knot";
      globalThis.api = workbench;
      globalThis.tree = await workbench.registerView({ id: "example.outline", title: "Outline", content: { kind: "tree", provider: { getChildren() { return []; } } } });
    "#).unwrap();
    let request = pool.receive_request().unwrap();
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: request.id,
        result: Ok(success::<operations::register_tree_provider>(
            TreeProviderRegistrationId::new(906),
        )),
    })
    .unwrap();
    setup.wait().unwrap();
    let work = pool
        .execute(
            runtime,
            "using-scope.js",
            r#"
      (async () => {
        {
          await using scoped = tree;
          if (typeof SuppressedError !== "function") throw new Error("no SuppressedError");
        }
        await api.writeClipboardText("released at scope exit");
      })()
    "#,
        )
        .unwrap();
    let release = pool.receive_request().unwrap();
    assert!(
        release
            .operation
            .arguments::<operations::unregister_tree_provider>()
            .is_some()
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: release.id,
        result: Ok(success::<operations::unregister_tree_provider>(())),
    })
    .unwrap();
    let after = pool.receive_request().unwrap();
    assert_eq!(
        after.operation,
        clipboard_operation("released at scope exit")
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: after.id,
        result: Ok(clipboard_written()),
    })
    .unwrap();
    work.wait().unwrap();
    pool.shutdown();
}

#[test]
fn registration_response_racing_unload_cannot_publish_late_ownership() {
    for operation in [
        "commands.register('late', () => {})",
        "knot.completionContract.serve({ provideCompletions() { return { items: [] }; } })",
        "workbench.registerView({ id: 'example.outline', title: 'Outline', content: { kind: 'tree', provider: { getChildren() { return []; } } } })",
    ] {
        let pool = RuntimePool::new(PoolConfig::single_worker());
        let runtime = key(196);
        pool.load(runtime, IsolateConfig::default()).unwrap();
        let source = format!(
            "import * as knot from 'knot'; const {{commands, editor, workbench}} = knot; await {operation}; globalThis.published = true;"
        );
        let registration = pool
            .execute_fixture_module(runtime, "file:///fixtures/late-registration.js", source)
            .unwrap();
        let request = pool.receive_request().unwrap();
        // Request delivery precedes the worker yielding; unload cancels a
        // parked root but can terminate JavaScript that is still running.
        wait_for_state(&pool, runtime, ExtensionState::AwaitingHostWork);
        pool.unload(runtime).unwrap();
        assert_eq!(
            registration.wait().unwrap_err().kind(),
            RuntimeErrorKind::Cancelled
        );
        let value = match request.operation {
            operation
                if operation
                    .arguments::<operations::register_command>()
                    .is_some() =>
            {
                success::<operations::register_command>(CommandRegistrationId::new(1))
            }
            operation
                if operation
                    .arguments::<operations::serve_contract>()
                    .is_some() =>
            {
                success::<operations::serve_contract>(ProviderRegistrationId::new(1))
            }
            operation
                if operation
                    .arguments::<operations::register_tree_provider>()
                    .is_some() =>
            {
                success::<operations::register_tree_provider>(TreeProviderRegistrationId::new(1))
            }
            _ => unreachable!(),
        };
        assert_eq!(
            pool.respond(HostResponse {
                extension: runtime.extension,
                lifecycle: runtime.lifecycle,
                id: request.id,
                result: Ok(value)
            }),
            Err(RuntimeResponseError::WrongExtension)
        );
        pool.shutdown();
    }
}

#[test]
fn buffer_listener_self_disposal_rejects_queued_deliveries_without_deadlock() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(197);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    let setup = execute_captured_fixture(
        &pool,
        runtime,
        "file:///fixtures/listener-self-disposal.js",
        r#"
      const buffer = await editor.activeBuffer();
      globalThis.listenerCalls = 0;
      globalThis.subscription = await buffer.onDidChange(async () => {
        listenerCalls++;
        await subscription[Symbol.asyncDispose]();
        globalThis.listenerReleased = true;
      });
    "#,
    );
    for value in [
        success::<operations::active_buffer>(Some(BufferHandle::new(3))),
        success::<operations::subscribe_buffer_changes>(BufferSubscriptionId::new(910)),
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
    assert_eq!(setup.wait().unwrap(), CommandOutcome::Completed);
    for revision in 1..=2 {
        pool.dispatch_buffer_change(
            runtime,
            BufferSubscriptionId::new(910),
            BufferChange {
                buffer: BufferHandle::new(3),
                before_revision: revision - 1,
                revision,
                edits: vec![],
            },
        )
        .unwrap();
    }
    let release = pool.receive_request().unwrap();
    assert!(
        release
            .operation
            .arguments::<operations::unsubscribe_buffer_changes>()
            .is_some()
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: release.id,
        result: Ok(success::<operations::unsubscribe_buffer_changes>(())),
    })
    .unwrap();
    assert_eq!(
        &*pool
            .execute(
                runtime,
                "verify-listener-disposal.js",
                "`${listenerReleased}:${listenerCalls}`"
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
fn contribution_cleanup_waits_for_its_accepted_replacement_acknowledgement() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(198);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    let setup = execute_captured_fixture(
        &pool,
        runtime,
        "file:///fixtures/contribution-order.js",
        r#"
      globalThis.buffer = await editor.activeBuffer();
      globalThis.api = knot.workbench;
    "#,
    );
    let request = pool.receive_request().unwrap();
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: request.id,
        result: Ok(success::<operations::active_buffer>(Some(
            BufferHandle::new(3),
        ))),
    })
    .unwrap();
    assert_eq!(setup.wait().unwrap(), CommandOutcome::Completed);
    let work = pool
        .execute(
            runtime,
            "ordered-contribution-disposal.js",
            r#"
      (async () => {
        const replacement = buffer.contributions.replace([], { ifRevision: 0 });
        const cleanup = buffer.contributions[Symbol.asyncDispose]();
        const acknowledged = cleanup.then(() => api.writeClipboardText("contribution cleanup"));
        await Promise.all([replacement, cleanup, acknowledged]);
      })()
    "#,
        )
        .unwrap();
    let replace = pool.receive_request().unwrap();
    let dispose = pool.receive_request().unwrap();
    assert!(
        replace
            .operation
            .arguments::<operations::replace_editor_contributions>()
            .is_some()
    );
    assert!(
        dispose
            .operation
            .arguments::<operations::dispose_editor_contributions>()
            .is_some()
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: dispose.id,
        result: Ok(success::<operations::dispose_editor_contributions>(())),
    })
    .unwrap();
    assert!(
        pool.receive_request_timeout(Duration::from_millis(20))
            .is_none()
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: replace.id,
        result: Ok(success::<operations::replace_editor_contributions>(())),
    })
    .unwrap();
    let acknowledged = pool.receive_request().unwrap();
    assert_eq!(
        acknowledged.operation,
        clipboard_operation("contribution cleanup")
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: acknowledged.id,
        result: Ok(clipboard_written()),
    })
    .unwrap();
    work.wait().unwrap();
    pool.shutdown();
}
