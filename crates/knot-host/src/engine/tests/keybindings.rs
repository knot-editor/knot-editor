use super::*;

#[test]
fn keybinding_calls_are_void_and_one_turn_sends_one_ordered_batch() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(180);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    let execution = pool
        .execute_fixture_module(
            runtime,
            "file:///fixtures/keybindings.js",
            r#"
                import * as knot from "knot";
                if (knot.keymaps.bind("Cmd-C", "copy") !== undefined) throw new Error("set returned a value");
                if (knot.keymaps.bind("Cmd-C", { name: "copy", arguments: { format: "plain" } }, { view: "editor" }) !== undefined) throw new Error("set returned a value");
                if (knot.keymaps.unbind("Cmd-C", { view: "editor" }) !== undefined) throw new Error("remove returned a value");
                knot.keymaps.bind("h", "left", { view: "editor", context: "modal" });
                knot.keymaps.unbind("h", { view: "editor", context: "modal" });
                knot.keymaps.bindText("modal.text", { view: "editor", context: "modal" });
                knot.keymaps.unbindText({ view: "editor", context: "modal" });
            "#,
        )
        .unwrap();
    let request = pool
        .receive_request_timeout(Duration::from_secs(1))
        .unwrap();
    let mutations = &request
        .operation
        .arguments::<operations::mutate_keybindings>()
        .expect("keybinding batch")
        .mutations;
    assert_eq!(mutations.len(), 7);
    assert!(
        matches!(&mutations[5], KeybindingMutation::SetText { view: Some(view), context: Some(context), command: Some(command) } if view == "editor" && context == "modal" && command.as_ref() == "modal.text")
    );
    assert!(
        matches!(&mutations[6], KeybindingMutation::RemoveText { context: Some(context), .. } if context == "modal")
    );
    assert!(
        matches!(&mutations[3], KeybindingMutation::Set { context: Some(context), .. } if context == "modal")
    );
    assert!(
        matches!(&mutations[4], KeybindingMutation::Remove { context: Some(context), .. } if context == "modal")
    );
    assert!(
        matches!(&mutations[0], KeybindingMutation::Set { key, view: None, context: None, command: Some(command) } if key == "Cmd-C" && command.name.as_ref() == "copy")
    );
    assert!(
        matches!(&mutations[1], KeybindingMutation::Set { view: Some(view), command: Some(command), .. } if view == "editor" && command.arguments != CommandArgumentValue::Null)
    );
    assert!(
        matches!(&mutations[2], KeybindingMutation::Remove { view: Some(view), .. } if view == "editor")
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: request.id,
        result: Ok(keybindings_applied(None)),
    })
    .unwrap();
    execution.wait().unwrap();
    assert!(
        pool.receive_request_timeout(Duration::from_millis(20))
            .is_none()
    );
    pool.shutdown();
}

#[test]
fn keybinding_batch_settles_before_await_continuation_and_rejects_turn_errors() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(181);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    let execution = pool
        .execute_fixture_module(
            runtime,
            "file:///fixtures/keybinding-await.js",
            r#"
                import * as knot from "knot";
                knot.keymaps.bind("cmd-a", "file.new");
                await knot.workbench.writeClipboardText("wait");
                knot.keymaps.bind("cmd-b", "file.open");
            "#,
        )
        .unwrap();
    let first = pool
        .receive_request_timeout(Duration::from_secs(1))
        .unwrap();
    let second = pool
        .receive_request_timeout(Duration::from_secs(1))
        .unwrap();
    let (host_request, batch) = if first.operation.descriptor.name == "writeClipboardText" {
        (first, second)
    } else {
        (second, first)
    };
    assert!(
        batch
            .operation
            .arguments::<operations::mutate_keybindings>()
            .is_some()
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: host_request.id,
        result: Ok(clipboard_written()),
    })
    .unwrap();
    assert!(
        pool.receive_request_timeout(Duration::from_millis(20))
            .is_none()
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: batch.id,
        result: Ok(keybindings_applied(None)),
    })
    .unwrap();
    let next = pool
        .receive_request_timeout(Duration::from_secs(1))
        .unwrap();
    assert!(
        matches!(next.operation.arguments::<operations::mutate_keybindings>(), Some(KeybindingArguments { mutations }) if matches!(&mutations[..], [KeybindingMutation::Set { key, .. }] if key == "cmd-b"))
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: next.id,
        result: Ok(keybindings_applied(Some("invalid view kind".into()))),
    })
    .unwrap();
    let error = execution.wait().unwrap_err();
    assert!(error.message().contains("invalid view kind"));
    pool.shutdown();
}

#[test]
fn invalid_keybinding_input_is_queued_for_batch_diagnostics() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(182);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    let execution = pool
        .execute_fixture_module(
            runtime,
            "file:///fixtures/invalid-keybinding.js",
            r#"
                import * as knot from "knot";
                knot.keymaps.bind("cmd-r", "file.open");
                if (knot.keymaps.bind("cmd-n", 42) !== undefined) throw new Error("invalid call returned a value");
            "#,
        )
        .unwrap();
    let request = pool
        .receive_request_timeout(Duration::from_secs(1))
        .unwrap();
    assert!(
        matches!(request.operation.arguments::<operations::mutate_keybindings>(), Some(KeybindingArguments { mutations })
        if matches!(&mutations[..], [KeybindingMutation::Set { .. }, KeybindingMutation::Invalid(message)]
            if message.contains("command must be a string or object")))
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: request.id,
        result: Ok(keybindings_applied(Some(
            "keybinding operation 2: command must be a string or object".into(),
        ))),
    })
    .unwrap();
    let error = execution.wait().unwrap_err();
    assert_eq!(
        error.source(),
        Some("file:///fixtures/invalid-keybinding.js")
    );
    assert!(error.message().contains("operation 2"));
    let execution = pool
        .execute_fixture_module(
            runtime,
            "file:///fixtures/invalid-binding-arguments.js",
            r#"
                import * as knot from "knot";
                knot.keymaps.bind("cmd-r", { name: "file.open", arguments: { marker: Infinity } });
            "#,
        )
        .unwrap();
    let request = pool
        .receive_request_timeout(Duration::from_secs(1))
        .unwrap();
    assert!(
        matches!(request.operation.arguments::<operations::mutate_keybindings>(), Some(KeybindingArguments { mutations })
        if matches!(&mutations[..], [KeybindingMutation::Invalid(message)]
            if message.contains("finite numbers")))
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: request.id,
        result: Ok(keybindings_applied(Some(
            "keybinding operation 1: command arguments require finite numbers".into(),
        ))),
    })
    .unwrap();
    assert!(
        execution
            .wait()
            .unwrap_err()
            .message()
            .contains("finite numbers")
    );
    pool.shutdown();
}
