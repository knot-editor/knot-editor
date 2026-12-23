fn test_failure(code: &'static str) -> HostFailure {
    HostFailure {
        code,
        message: code.into(),
        details: serde_json::Value::Null,
    }
}

use crate::app::declared_host as declared;
use knot_protocol::declarations::{DeclaredRequest, Handler, Responder};
fn operation<H: Handler>(args: H::Arguments) -> DeclaredRequest {
    DeclaredRequest::new::<H>(args)
}
fn success<H: Handler>(value: H::Success) -> knot_protocol::declarations::DeclaredResponse {
    Responder::<H>::new().respond(Ok(value))
}

fn keybindings_applied(error: Option<String>) -> knot_protocol::declarations::DeclaredResponse {
    Responder::<declared::mutate_keybindings>::new().respond(error.map_or(Ok(()), |message| {
        Err(declared::KeymapError::invalid(message))
    }))
}

fn clipboard_operation(text: &str) -> DeclaredRequest {
    struct Reader(String);
    impl knot_protocol::declarations::ArgumentReader for Reader {
        fn optional_integer(
            &mut self,
            _: usize,
        ) -> Result<Option<u64>, knot_protocol::declarations::DecodeError> {
            unreachable!()
        }
        fn command_arguments(
            &mut self,
            _: usize,
        ) -> Result<CommandArgumentValue, knot_protocol::declarations::DecodeError> {
            unreachable!()
        }
        fn outcome(
            &mut self,
            _: usize,
        ) -> Result<CommandOutcome, knot_protocol::declarations::DecodeError> {
            unreachable!()
        }

        fn range(
            &mut self,
            _: usize,
        ) -> Result<Option<ByteRange>, knot_protocol::declarations::DecodeError> {
            unreachable!()
        }
        fn edits(
            &mut self,
            _: usize,
        ) -> Result<Vec<TextEdit>, knot_protocol::declarations::DecodeError> {
            unreachable!()
        }
        fn contributions(
            &mut self,
            _: usize,
        ) -> Result<Vec<EditorContribution>, knot_protocol::declarations::DecodeError> {
            unreachable!()
        }

        fn optional_text(
            &mut self,
            _: usize,
            _: &'static str,
        ) -> Result<Option<String>, knot_protocol::declarations::DecodeError> {
            unreachable!()
        }
        fn optional_boolean(
            &mut self,
            _: usize,
            _: &'static str,
        ) -> Result<Option<bool>, knot_protocol::declarations::DecodeError> {
            unreachable!()
        }
        fn text_list(
            &mut self,
            _: usize,
        ) -> Result<Vec<String>, knot_protocol::declarations::DecodeError> {
            unreachable!()
        }

        fn integer(&mut self, _: usize) -> Result<u64, knot_protocol::declarations::DecodeError> {
            unreachable!()
        }

        fn text(
            &mut self,
            _: usize,
            _: &'static str,
        ) -> Result<String, knot_protocol::declarations::DecodeError> {
            Ok(self.0.clone())
        }
        fn destination(
            &mut self,
            _: usize,
        ) -> Result<
            Option<knot_protocol::DocumentDestination>,
            knot_protocol::declarations::DecodeError,
        > {
            unreachable!()
        }
    }
    knot_protocol::declarations::registry()
        .get("writeClipboardText")
        .unwrap()
        .decode(&mut Reader(text.into()))
        .unwrap()
}

/// A native completion request of provider `registration` for `prefix`.
fn completion_call(
    registration: ProviderRegistrationId,
    prefix: &str,
) -> knot_protocol::ProviderCallRequest {
    knot_protocol::ProviderCallRequest {
        registration,
        method: "provideCompletions".into(),
        argument: serde_json::json!({
            "document": "document",
            "revision": 1,
            "cursorByteOffset": 0,
            "prefix": prefix,
            "languageId": null,
            "trigger": { "kind": "invoked" },
        })
        .to_string(),
        window: None,
    }
}

fn clipboard_written() -> knot_protocol::declarations::DeclaredResponse {
    knot_protocol::declarations::DeclaredResponse {
        operation: "writeClipboardText",
        result: Ok(Ok(knot_protocol::declarations::EncodedValue::Undefined)),
    }
}

use knot_host::{
    engine::*,
    lifecycle::ExtensionState,
    module_graph::{ConfigPhase, ModuleGraph},
    scheduler::PoolConfig,
};
use knot_protocol::{
    ApplicationChange, ApplicationEvent, BufferChange, BufferHandle, BufferSubscriptionId,
    ByteRange, CommandArgumentValue, CommandInvocation, CommandInvocationId, CommandInvokeDispatch,
    CommandOutcome, CommandRegistrationId, ContributionChange, Decoration, DecorationStyle,
    EditorContribution, ExtensionId, GutterMark, GutterStyle, HostResponse, KeybindingMutation,
    ProviderRegistrationId, RequestId, SnapshotText, TextEdit, TextSnapshot, TreeChildrenRequest,
    TreeProviderRegistrationId, WorkbenchSubscriptionId, declarations::HostFailure,
};
use knot_protocol::{ExtensionKey, ExtensionLifecycleId};
use knot_protocol::{FontFace, IconRef, StyledRange, TextStyle};
use std::{collections::BTreeMap, num::NonZeroUsize, process::Command, sync::mpsc};
use std::{
    pin::pin,
    sync::{Arc, atomic::Ordering},
    time::{Duration, Instant},
};

fn key(extension: u64) -> ExtensionKey {
    ExtensionKey::new(ExtensionId::new(extension), ExtensionLifecycleId::new(1))
}

fn package_graph(root: &str, entry: &str, files: &[(&str, &str)]) -> ModuleGraph {
    ModuleGraph::new(
        root,
        entry,
        files
            .iter()
            .map(|(path, source)| ((*path).into(), Arc::from(*source)))
            .collect(),
    )
    .unwrap()
}

fn config_graph(entries: &[&str], files: &[(&str, &str)]) -> ModuleGraph {
    ModuleGraph::with_entries(
        "file:///config/knot/",
        entries,
        files
            .iter()
            .map(|(path, source)| ((*path).into(), Arc::from(*source)))
            .collect(),
    )
    .unwrap()
}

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
        .arguments::<declared::mutate_keybindings>()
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
            .arguments::<declared::mutate_keybindings>()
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
        matches!(next.operation.arguments::<declared::mutate_keybindings>(), Some(declared::KeybindingArguments { mutations }) if matches!(&mutations[..], [KeybindingMutation::Set { key, .. }] if key == "cmd-b"))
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
        matches!(request.operation.arguments::<declared::mutate_keybindings>(), Some(declared::KeybindingArguments { mutations })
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
        matches!(request.operation.arguments::<declared::mutate_keybindings>(), Some(declared::KeybindingArguments { mutations })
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

#[test]
fn personal_config_phases_share_one_awaited_lifecycle() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let mut inbox = pool.take_event_inbox().unwrap();
    let runtime = key(90);
    let graph = config_graph(
        &["pre-init.js", "post-init.js"],
        &[
            (
                "counter.mjs",
                "export let count = 0; export function increment() { count++; }",
            ),
            (
                "pre-init.js",
                "import * as knot from 'knot'; const { commands } = knot; import { increment } from './counter.mjs'; globalThis.phaseOrder = ['pre']; increment(); await Promise.resolve(); globalThis.configCommand = await commands.register('knot.config.test', () => {});",
            ),
            (
                "post-init.js",
                "import { count, increment } from './counter.mjs'; if (count !== 1 || !globalThis.configCommand) throw new Error('lost pre-init state'); increment(); await Promise.resolve(); globalThis.phaseOrder.push('post');",
            ),
        ],
    );
    pool.load_personal_config(runtime, IsolateConfig::default(), graph)
        .unwrap();
    let pre = pool
        .evaluate_personal_config_phase(runtime, ConfigPhase::PreInit)
        .unwrap();
    let Some(EngineEvent::Request(request)) = inbox.receive_timeout(Duration::from_secs(1)) else {
        panic!("personal config registration request was not received");
    };
    assert_eq!(
        request.operation,
        operation::<declared::register_command>(declared::RegisterCommandArguments {
            name: "knot.config.test".into(),
            metadata: "knot.config.test".into(),
        })
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: request.id,
        result: Ok(success::<declared::register_command>(
            CommandRegistrationId::new(100),
        )),
    })
    .unwrap();
    pre.wait().unwrap();
    let extension = key(94);
    pool.load_package(
        extension,
        IsolateConfig::default(),
        package_graph(
            "file:///extensions/%40example/during-config/",
            "main.js",
            &[("main.js", "globalThis.extensionStarted = true;")],
        ),
    )
    .unwrap()
    .wait()
    .unwrap();
    pool.evaluate_personal_config_phase(runtime, ConfigPhase::PostInit)
        .unwrap()
        .wait()
        .unwrap();
    assert_eq!(
        pool.execute(runtime, "verify.js", "phaseOrder.join(',')")
            .unwrap()
            .wait()
            .unwrap()
            .value
            .as_ref(),
        "pre,post"
    );
    pool.unload(runtime).unwrap();
    assert!(matches!(
        inbox.receive_timeout(Duration::from_secs(1)),
        Some(EngineEvent::LifecycleEnded { key: ended, reason: LifecycleEnd::Unloaded }) if ended == runtime
    ));
    assert!(
        pool.evaluate_personal_config_phase(runtime, ConfigPhase::PostInit)
            .is_err()
    );
    pool.unload(extension).unwrap();
    pool.shutdown();
}

fn wait_for_state(pool: &RuntimePool, key: ExtensionKey, expected: ExtensionState) {
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        let state = pool.scheduler_handle.state(key).unwrap();
        if state == expected {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "the state never held\n  expected: {expected:?}\n  observed: {state:?}"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn execute_captured_fixture(
    pool: &RuntimePool,
    runtime: ExtensionKey,
    module: impl AsRef<str>,
    source: &str,
) -> RuntimeCommandExecution {
    let source = format!(
        "import * as knot from 'knot'; const {{ editor, commands }} = knot; await commands.register('fixture.setup', async () => {{\n{source}\n}});"
    );
    let setup = pool
        .execute_fixture_module(runtime, module.as_ref(), source.as_str())
        .unwrap();
    let registration_request = pool.receive_request().unwrap();
    let registration = CommandRegistrationId::new(900);
    assert!(
        registration_request
            .operation
            .arguments::<declared::register_command>()
            .is_some()
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: registration_request.id,
        result: Ok(success::<declared::register_command>(registration)),
    })
    .unwrap();
    setup.wait().unwrap();
    pool.invoke_command(
        runtime,
        CommandInvocation {
            id: CommandInvocationId::new(900),
            name: "test.command".into(),
            registration,
            extension: runtime.extension,
            lifecycle: runtime.lifecycle,
            arguments: CommandArgumentValue::Null,
            capture: Some(Box::new(knot_protocol::CommandCapture {
                authority: CommandInvocationId::new(900),
                window: "fixture-window".into(),
                view: None,
                view_target: None,
                tool: None,
                resource: None,
                editor: false,
                focused_view: None,
                view_chain: Vec::new(),
                active_editor: None,
            })),
        },
        Some(BufferHandle::new(3)),
    )
    .unwrap()
}

fn install_buffer_listener(
    pool: &RuntimePool,
    runtime: ExtensionKey,
    subscription: BufferSubscriptionId,
    module: &str,
) {
    let execution = execute_captured_fixture(
        pool,
        runtime,
        module,
        r#"
            const buffer = await editor.activeBuffer();
            globalThis.events = [];
            await buffer.onDidChange(globalThis.listener);
        "#,
    );
    let active = pool.receive_request().unwrap();
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: active.id,
        result: Ok(success::<declared::active_buffer>(Some(BufferHandle::new(
            3,
        )))),
    })
    .unwrap();
    let subscribe = pool.receive_request().unwrap();
    assert_eq!(
        subscribe.operation,
        operation::<declared::subscribe_buffer_changes>(declared::BufferArguments {
            buffer: BufferHandle::new(3)
        })
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: subscribe.id,
        result: Ok(success::<declared::subscribe_buffer_changes>(subscription)),
    })
    .unwrap();
    assert_eq!(execution.wait().unwrap(), CommandOutcome::Completed);
}

#[test]
fn facade_rejects_malformed_coordinates_revisions_and_json_before_transport() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(190);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    let execution = execute_captured_fixture(
        &pool,
        runtime,
        "file:///fixtures/validation.js",
        r#"
      const buffer = await editor.activeBuffer();
      async function expect(operation, name) {
        try { await operation(); } catch (error) { if (error.name === name) return; throw error; }
        throw new Error(`expected ${name}`);
      }
      for (const value of [undefined, null, "1", true, {}, 1n]) {
        await expect(() => buffer.applyEdits([], { ifRevision: value }), "TypeError");
        await expect(() => buffer.contributions.replace([], { ifRevision: value }), "TypeError");
      }
      for (const value of [-1, 1.5, Infinity, NaN, Number.MAX_SAFE_INTEGER + 1]) {
        await expect(() => buffer.applyEdits([], { ifRevision: value }), "RangeError");
        await expect(() => buffer.snapshot({ startByteOffset: 0, endByteOffset: value }), "RangeError");
      }
      await expect(() => buffer.applyEdits([]), "TypeError");
      await expect(() => buffer.contributions.replace([]), "TypeError");
      await expect(() => buffer.snapshot({ startByteOffset: 2, endByteOffset: 1 }), "RangeError");
      await expect(() => buffer.applyEdits([{ range: { startByteOffset: 0, endByteOffset: 0 }, text: 4 }], { ifRevision: 0 }), "TypeError");
      for (const decoration of [4, "error", { color: "error" }, { color: "error", style: "dotted" }, { color: "error", style: "bold" }, { color: 4, style: "wavy" }, { color: "error", style: "text", fontStyle: "oblique" }]) {
        await expect(() => buffer.contributions.replace([{ range: { startByteOffset: 0, endByteOffset: 0 }, decoration }], { ifRevision: 0 }), "TypeError");
      }
      for (const fontWeight of [50, 1000, 450.5]) {
        await expect(() => buffer.contributions.replace([{ range: { startByteOffset: 0, endByteOffset: 0 }, decoration: { color: "error", style: "text", fontWeight } }], { ifRevision: 0 }), "TypeError");
      }
      const cyclic = {}; cyclic.self = cyclic;
      const custom = { toJSON() { return {}; } };
      const sparse = new Array(2);
      const symbolKey = { [Symbol()]: 1 };
      const extra = []; extra.hidden = () => {};
      for (const value of [undefined, () => {}, Symbol(), 1n, NaN, Infinity, new Date(), cyclic, custom, sparse, symbolKey, extra]) {
        // Undefined at the root defaults to null, so use it in a record.
        await expect(() => commands.invoke("never", { value }), "TypeError");
      }
      await expect(() => commands.invalidArguments(4), "TypeError");
      const snapshot = await buffer.snapshot();
      for (const value of ["0", {}, true, undefined]) {
        await expect(() => snapshot.byteOffsetAtUtf16(value), "TypeError");
        await expect(() => snapshot.utf16OffsetAtByte(value), "TypeError");
      }
      for (const value of [-1, 0.5, Infinity, Number.MAX_SAFE_INTEGER + 1]) {
        await expect(() => snapshot.byteOffsetAtUtf16(value), "RangeError");
        await expect(() => snapshot.utf16OffsetAtByte(value), "RangeError");
      }
      Array.prototype[1] = 99;
      try { await expect(() => snapshot.byteOffsetAtUtf16(1), "RangeError"); }
      finally { delete Array.prototype[1]; }
      await expect(() => snapshot.utf16OffsetAtByte(1), "RangeError");
    "#,
    );
    let active = pool.receive_request().unwrap();
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: active.id,
        result: Ok(success::<declared::active_buffer>(Some(BufferHandle::new(
            3,
        )))),
    })
    .unwrap();
    let snapshot = pool.receive_request().unwrap();
    assert!(
        snapshot
            .operation
            .arguments::<declared::snapshot>()
            .is_some()
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: snapshot.id,
        result: Ok(success::<declared::snapshot>(TextSnapshot {
            text: SnapshotText::from_utf8("😀"),
            range: ByteRange {
                start_byte_offset: 0,
                end_byte_offset: 4,
            },
            revision: 0,
        })),
    })
    .unwrap();
    assert_eq!(execution.wait().unwrap(), CommandOutcome::Completed);
    assert!(
        pool.receive_request_timeout(Duration::from_millis(20))
            .is_none()
    );
    pool.shutdown();
}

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
            success::<declared::active_buffer>(Some(BufferHandle::new(3))),
            success::<declared::register_command>(CommandRegistrationId::new(901)),
            success::<declared::subscribe_buffer_changes>(BufferSubscriptionId::new(902)),
            success::<declared::register_tree_provider>(TreeProviderRegistrationId::new(903)),
            success::<declared::serve_contract>(ProviderRegistrationId::new(904)),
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
                success::<declared::unregister_command>(()),
                test_failure("CommandNotFound"),
            ),
            (
                success::<declared::unsubscribe_buffer_changes>(()),
                test_failure("OwnershipDisposed"),
            ),
            (
                success::<declared::dispose_editor_contributions>(()),
                test_failure("BufferClosed"),
            ),
            (
                success::<declared::unregister_tree_provider>(()),
                test_failure("TreeProviderNotFound"),
            ),
            (
                success::<declared::unregister_provider>(()),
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
        result: Ok(success::<declared::register_tree_provider>(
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
            .arguments::<declared::invalidate_tree_provider>()
            .is_some()
    );
    assert!(
        dispose
            .operation
            .arguments::<declared::unregister_tree_provider>()
            .is_some()
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: dispose.id,
        result: Ok(success::<declared::unregister_tree_provider>(())),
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
        result: Ok(success::<declared::invalidate_tree_provider>(())),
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
        result: Ok(success::<declared::register_tree_provider>(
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
            .arguments::<declared::unregister_tree_provider>()
            .is_some()
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: release.id,
        result: Ok(success::<declared::unregister_tree_provider>(())),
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
fn native_integers_are_checked_before_v8_conversion() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(193);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    let setup = execute_captured_fixture(
        &pool,
        runtime,
        "file:///fixtures/exact-number.js",
        r#"
      const buffer = await editor.activeBuffer();
      let rejected = false;
      try { await buffer.snapshot(); } catch (error) { if (error.code !== "UnsupportedOperation") throw error; rejected = true; }
      if (!rejected) throw new Error("rounded revision accepted");
    "#,
    );
    let request = pool.receive_request().unwrap();
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: request.id,
        result: Ok(success::<declared::active_buffer>(Some(BufferHandle::new(
            3,
        )))),
    })
    .unwrap();
    let request = pool.receive_request().unwrap();
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: request.id,
        result: Ok(success::<declared::snapshot>(TextSnapshot {
            text: SnapshotText::from_utf8(""),
            range: ByteRange {
                start_byte_offset: 0,
                end_byte_offset: 0,
            },
            revision: MAX_JS_INTEGER + 1,
        })),
    })
    .unwrap();
    assert_eq!(setup.wait().unwrap(), CommandOutcome::Completed);
    pool.shutdown();
}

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
        success::<declared::register_tree_provider>(TreeProviderRegistrationId::new(906)),
        success::<declared::serve_contract>(ProviderRegistrationId::new(907)),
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
            .arguments::<declared::unregister_tree_provider>()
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
        result: Ok(success::<declared::unregister_tree_provider>(())),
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
            .arguments::<declared::unregister_provider>()
            .is_some()
    );
    drop(completion);
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: release.id,
        result: Ok(success::<declared::unregister_provider>(())),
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
            .unwrap()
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
        result: Ok(success::<declared::serve_contract>(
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
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        let observed = aborted();
        if observed == "old" {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the dropped call's signal never aborted\n  expected: old\n  observed: {observed}"
        );
    }
    // Only the dropped call aborted; the live one keeps running.
    assert_eq!(aborted(), "old");
    drop(current);
    pool.shutdown();
}

#[test]
fn tree_results_require_iterables_and_validate_only_recognized_item_fields() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(195);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    let setup = pool.execute_fixture_module(runtime, "file:///fixtures/provider-data.js", r#"
      import { editor, workbench } from "knot";
      await workbench.registerView({ id: "example.outline", title: "Outline", content: { kind: "tree", provider: {
        getChildren(parent) {
          if (parent === "prototype") { Object.prototype.error = "ambient error"; Object.prototype.toJSON = () => { throw new Error("ambient toJSON evaluated"); }; }
          if (parent === "arraylike") return { 0: {}, length: 1 };
          if (parent === "string") return "children";
          if (parent === "missing") return [{ id: "id", label: "label" }];
          if (parent === "null-state") return [{ id: "id", label: "label", collapsibleState: null }];
          if (parent === "wrong-description") return [{ id: "id", label: "label", collapsibleState: "none", description: 4 }];
          if (parent === "bad-token") return [{ id: "id", label: "label", collapsibleState: "none", icon: "bad icon" }];
          return new Set([{ id: "id", label: "label", collapsibleState: "none", unknown: () => {}, toJSON() { throw new Error("unknown item field evaluated"); } }]);
        },
      } } });
    "#).unwrap();
    let request = pool.receive_request().unwrap();
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: request.id,
        result: Ok(success::<declared::register_tree_provider>(
            TreeProviderRegistrationId::new(908),
        )),
    })
    .unwrap();
    setup.wait().unwrap();
    for parent in [
        "arraylike",
        "string",
        "missing",
        "null-state",
        "wrong-description",
        "bad-token",
        "valid",
        "prototype",
    ] {
        let result = pool
            .request_tree_children(
                runtime,
                TreeChildrenRequest {
                    registration: TreeProviderRegistrationId::new(908),
                    window: "1".into(),
                    view: knot_protocol::ViewId::new(1),
                    key: None,
                    parent_id: Some(parent.into()),
                    after: None,
                    count: 0,
                    generation: 1,
                },
            )
            .unwrap()
            .wait()
            .unwrap()
            .result;
        assert_eq!(
            result.is_ok(),
            matches!(parent, "valid" | "prototype"),
            "{parent}: {result:?}"
        );
    }
    pool.execute(
        runtime,
        "restore-prototype.js",
        "delete Object.prototype.toJSON; delete Object.prototype.error",
    )
    .unwrap()
    .wait()
    .unwrap();
    pool.shutdown();
}

#[test]
fn a_tree_provider_answers_in_pages() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(198);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    let setup = pool.execute_fixture_module(runtime, "file:///fixtures/pages.js", r#"
      import { workbench } from "knot";
      const row = (label) => ({ id: "id", label, collapsibleState: "none" });
      await workbench.registerView({ id: "example.outline", title: "Outline", content: { kind: "tree", provider: {
        getChildren(parent, { after, count }) {
          if (parent === "page") return { items: new Set([row(JSON.stringify([after, count]))]), more: true };
          if (parent === "last") return { items: [], more: false };
          if (parent === "no-more") return { items: [] };
          if (parent === "no-items") return { more: true };
          return [row("whole")];
        },
      } } });
    "#).unwrap();
    let request = pool.receive_request().unwrap();
    let registration = TreeProviderRegistrationId::new(911);
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: request.id,
        result: Ok(success::<declared::register_tree_provider>(registration)),
    })
    .unwrap();
    setup.wait().unwrap();
    let children = |parent: &str, after: Option<&str>, count| {
        let request = TreeChildrenRequest {
            registration,
            window: "1".into(),
            view: knot_protocol::ViewId::new(1),
            key: None,
            parent_id: Some(parent.into()),
            after: after.map(str::to_owned),
            count,
            generation: 1,
        };
        pool.request_tree_children(runtime, request)
            .unwrap()
            .wait()
            .unwrap()
            .result
    };
    let next = children("page", Some("r9"), 0).unwrap();
    assert_eq!(next.items[0].label, r#"["r9",0]"#);
    assert!(next.more);
    let refreshed = children("page", None, 120).unwrap();
    assert_eq!(refreshed.items[0].label, "[null,120]");
    assert_eq!(children("last", None, 0).unwrap(), Default::default());
    let whole = children("whole", None, 0).unwrap();
    assert_eq!((whole.items.len(), whole.more), (1, false));
    assert!(children("no-more", None, 0).is_err());
    assert!(children("no-items", None, 0).is_err());
    pool.shutdown();
}

#[test]
fn tree_item_tooltip_reaches_native_and_must_be_text() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(197);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    let setup = pool.execute_fixture_module(runtime, "file:///fixtures/tooltip.js", r#"
      import { workbench } from "knot";
      await workbench.registerView({ id: "example.outline", title: "Outline", content: { kind: "tree", provider: {
        getChildren(parent) {
          const tooltip = parent === "bad" ? 4 : "/work/app";
          return [{ id: "id", label: "label", collapsibleState: "none", tooltip }];
        },
      } } });
    "#).unwrap();
    let request = pool.receive_request().unwrap();
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: request.id,
        result: Ok(success::<declared::register_tree_provider>(
            TreeProviderRegistrationId::new(909),
        )),
    })
    .unwrap();
    setup.wait().unwrap();
    for (parent, expected) in [("good", Some("/work/app")), ("bad", None)] {
        let result = pool
            .request_tree_children(
                runtime,
                TreeChildrenRequest {
                    registration: TreeProviderRegistrationId::new(909),
                    window: "1".into(),
                    view: knot_protocol::ViewId::new(1),
                    key: None,
                    parent_id: Some(parent.into()),
                    after: None,
                    count: 0,
                    generation: 1,
                },
            )
            .unwrap()
            .wait()
            .unwrap()
            .result;
        match expected {
            Some(tooltip) => assert_eq!(result.unwrap().items[0].tooltip.as_deref(), Some(tooltip)),
            None => assert!(result.is_err()),
        }
    }
    pool.shutdown();
}

#[test]
fn tree_item_label_pieces_join_into_the_label_with_their_styles() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(198);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    let setup = pool.execute_fixture_module(runtime, "file:///fixtures/pieces.js", r#"
      import { workbench } from "knot";
      await workbench.registerView({ id: "example.outline", title: "Outline", content: { kind: "tree", provider: {
        getChildren(parent) {
          const label = parent === "bad"
            ? [{ text: "x", fontWeight: 50 }]
            : [{ text: "Fix " }, { text: "é", fontWeight: 700, color: "text.accent" }, { text: "", underline: true }, { text: " tag", fontStyle: "italic", underline: true, strikethrough: true }];
          const decoration = parent === "longBadge" ? { badge: { text: "ABC" } }
            : parent === "unknownField" ? { propagate: true }
            : { color: "project.color2", badge: { text: "D" }, tooltip: "Deleted" };
          return [{ id: "id", label, collapsibleState: "none", decoration, decorationColor: "badge", groupStyle: "bold", pills: [{ text: "AB", color: "project.color1" }] }];
        },
      } } });
    "#).unwrap();
    let request = pool.receive_request().unwrap();
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: request.id,
        result: Ok(success::<declared::register_tree_provider>(
            TreeProviderRegistrationId::new(910),
        )),
    })
    .unwrap();
    setup.wait().unwrap();
    let children = |parent: &str| {
        pool.request_tree_children(
            runtime,
            TreeChildrenRequest {
                registration: TreeProviderRegistrationId::new(910),
                window: "1".into(),
                view: knot_protocol::ViewId::new(1),
                key: None,
                parent_id: Some(parent.into()),
                after: None,
                count: 0,
                generation: 1,
            },
        )
        .unwrap()
        .wait()
        .unwrap()
        .result
    };
    let item = children("good").unwrap().items.remove(0);
    assert_eq!(item.label, "Fix é tag");
    assert_eq!(
        item.decoration,
        Some(knot_protocol::ResolvedDecoration {
            color: Some("project.color2".into()),
            badge: Some(knot_protocol::Badge::Text("D".into())),
            tooltip: Some("Deleted".into()),
        })
    );
    assert!(children("longBadge").is_err());
    assert!(children("unknownField").is_err());
    assert_eq!(
        item.decoration_color,
        knot_protocol::TreeDecorationColor::Badge
    );
    assert_eq!(item.group_style, knot_protocol::TreeGroupStyle::Bold);
    assert_eq!(
        item.pills,
        [knot_protocol::PickerBadge {
            text: "AB".into(),
            color: "project.color1".into(),
        }]
    );
    // Unstyled and empty pieces leave no range; ranges are in bytes.
    assert_eq!(
        item.label_styles,
        [
            StyledRange {
                range: 4..6,
                style: TextStyle {
                    color: Some("text.accent".into()),
                    font: FontFace {
                        weight: Some(700),
                        italic: false,
                    },
                    underline: false,
                    strikethrough: false,
                },
            },
            StyledRange {
                range: 6..10,
                style: TextStyle {
                    color: None,
                    font: FontFace {
                        weight: None,
                        italic: true,
                    },
                    underline: true,
                    strikethrough: true,
                },
            },
        ]
    );
    assert!(children("bad").is_err());
    pool.shutdown();
}

#[test]
fn tree_items_carry_a_graph_and_the_cells_their_view_has_columns_for() {
    use knot_protocol::{TreeGraph, TreeGraphDot, TreeGraphLine};

    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(197);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    let setup = pool.execute_fixture_module(runtime, "file:///fixtures/graph.js", r#"
      import { workbench } from "knot";
      const line = (from, to) => ({ from, to, color: "graph.color1" });
      const dot = { lane: 1, color: "graph.color0" };
      const parts = {
        good: { graph: { dot, above: [line(0, 0), line(1, 1)], below: [line(1, 0)] }, cells: ["Ada", "today"] },
        bare: { graph: { dot }, cells: null },
        negative: { graph: { dot: { ...dot, lane: -1 } } },
        fraction: { graph: { dot, above: [line(0, 0.5)] } },
        huge: { graph: { dot, below: [line(0, 65536)] } },
        text: { graph: { dot, below: [line("0", 0)] } },
        dotless: { graph: { above: [] } },
        cells: { cells: ["a", "b", "c"] },
        cell: { cells: [1] },
      };
      await workbench.registerView({ id: "example.log", title: "Log", content: {
        kind: "tree",
        columns: [{ width: 120 }, { width: 80 }],
        provider: { getChildren: (parent) => [{ id: "id", label: "l", collapsibleState: "none", ...parts[parent] }] },
      } });
    "#).unwrap();
    let request = pool.receive_request().unwrap();
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: request.id,
        result: Ok(success::<declared::register_tree_provider>(
            TreeProviderRegistrationId::new(911),
        )),
    })
    .unwrap();
    setup.wait().unwrap();
    let children = |parent: &str| {
        pool.request_tree_children(
            runtime,
            TreeChildrenRequest {
                registration: TreeProviderRegistrationId::new(911),
                window: "1".into(),
                view: knot_protocol::ViewId::new(1),
                key: None,
                parent_id: Some(parent.into()),
                after: None,
                count: 0,
                generation: 1,
            },
        )
        .unwrap()
        .wait()
        .unwrap()
        .result
    };
    let line = |from, to| TreeGraphLine {
        from,
        to,
        color: "graph.color1".into(),
    };
    let dot = TreeGraphDot {
        lane: 1,
        color: "graph.color0".into(),
    };
    let good = children("good").unwrap().items.remove(0);
    assert_eq!(
        good.graph,
        Some(TreeGraph {
            dot: dot.clone(),
            above: vec![line(0, 0), line(1, 1)],
            below: vec![line(1, 0)],
        })
    );
    assert_eq!(good.cells, ["Ada", "today"]);
    let bare = children("bare").unwrap().items.remove(0);
    assert_eq!(
        bare.graph,
        Some(TreeGraph {
            dot,
            above: Vec::new(),
            below: Vec::new(),
        })
    );
    assert!(bare.cells.is_empty());
    for invalid in [
        "negative", "fraction", "huge", "text", "dotless", "cells", "cell",
    ] {
        assert!(children(invalid).is_err(), "{invalid}");
    }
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
                    .arguments::<declared::register_command>()
                    .is_some() =>
            {
                success::<declared::register_command>(CommandRegistrationId::new(1))
            }
            operation if operation.arguments::<declared::serve_contract>().is_some() => {
                success::<declared::serve_contract>(ProviderRegistrationId::new(1))
            }
            operation
                if operation
                    .arguments::<declared::register_tree_provider>()
                    .is_some() =>
            {
                success::<declared::register_tree_provider>(TreeProviderRegistrationId::new(1))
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
fn editor_notifications_before_their_watch_reply_reach_the_new_listeners() {
    use knot_protocol::{
        ApplicationSnapshot, EditorEvent, PaneTarget, PresentationTarget, WindowTarget,
        WorkbenchObservation,
    };
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(210);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    let setup = pool
        .execute_fixture_module(
            runtime,
            "file:///fixtures/early-editor-events.js",
            r#"
import { workbench } from "knot";
globalThis.log = [];
const { snapshot } = await workbench.observe(() => {});
const handle = await workbench.editor(snapshot.windows[0].focusedView);
await handle.onDidChangeSelection(({ caret }) => { log.push(`selection ${caret}`); });
log.push("selection subscribed");
await handle.onDidEditBar(({ bar }) => { log.push(`bar ${bar}`); });
log.push("bars subscribed");
"#,
        )
        .unwrap();
    let respond = |request: &knot_protocol::HostRequest, result| {
        pool.respond(HostResponse {
            extension: runtime.extension,
            lifecycle: runtime.lifecycle,
            id: request.id,
            result: Ok(result),
        })
        .unwrap();
    };
    let observe = pool.receive_request().unwrap();
    let target = PresentationTarget {
        pane: PaneTarget {
            window: WindowTarget { window: "1".into() },
            workbench: "1".into(),
            pane: "1".into(),
        },
        tab: "1".into(),
        presentation: "1".into(),
    };
    respond(
        &observe,
        success::<declared::observe_workbench>(WorkbenchObservation {
            subscription: WorkbenchSubscriptionId::new(912),
            snapshot: ApplicationSnapshot {
                windows: vec![knot_protocol::WindowInfo {
                    target: target.pane.window.clone(),
                    panes: Vec::new(),
                    current_target: Some(target.clone()),
                    status_target: None,
                    focused_view: Some(knot_protocol::ViewNodeTarget {
                        window: target.pane.window.clone(),
                        view: "7".into(),
                    }),
                    status_view: None,
                    last_focused_document: None,
                    modal: None,
                    workspace: knot_protocol::WorkspaceInfo {
                        window: target.pane.window.clone(),
                        roots: Vec::new(),
                        generation: 0,
                    },
                }],
                active_target: Some(target),
                ..ApplicationSnapshot::default()
            },
            watermark: 0,
        }),
    );
    let open = pool.receive_request().unwrap();
    assert_eq!(open.operation.descriptor.name, "openEditor");
    respond(&open, success::<declared::open_editor>(5));

    // Each notification arrives before the reply that installs its listener.
    let watch = pool.receive_request().unwrap();
    assert_eq!(watch.operation.descriptor.name, "watchEditorSelection");
    pool.dispatch_editor_event(runtime, 5, EditorEvent::SelectionChanged)
        .unwrap();
    respond(&watch, success::<declared::watch_editor_selection>(()));
    let mut pending = 2;
    while pending > 0 {
        let request = pool.receive_request().unwrap();
        match request.operation.descriptor.name {
            "acknowledgeEditorSelection" => {
                respond(
                    &request,
                    success::<declared::acknowledge_editor_selection>(
                        declared::AcknowledgedSelection(Some(declared::EditorSelection {
                            anchor: 3,
                            caret: 3,
                            line: None,
                            lines: None,
                        })),
                    ),
                );
                pending -= 1;
            }
            "watchEditorBars" => {
                pool.dispatch_editor_event(runtime, 5, EditorEvent::BarsEdited)
                    .unwrap();
                respond(&request, success::<declared::watch_editor_bars>(()));
            }
            "acknowledgeEditorBars" => {
                respond(
                    &request,
                    success::<declared::acknowledge_editor_bars>(declared::EditedBars(vec![
                        declared::EditedBar {
                            id: "find".into(),
                            fields: Default::default(),
                        },
                    ])),
                );
                pending -= 1;
            }
            other => panic!("unexpected request {other}"),
        }
    }
    setup.wait().unwrap();
    assert_eq!(
        &*pool
            .execute(runtime, "verify-editor-events.js", "log.join(', ')")
            .unwrap()
            .wait()
            .unwrap()
            .value,
        "selection subscribed, bars subscribed, selection 3, bar find"
    );
    pool.shutdown();
}

#[test]
fn application_observation_installs_before_early_delivery_and_self_disposes() {
    use knot_protocol::{ApplicationSnapshot, WorkbenchObservation};
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(209);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    let setup = pool.execute_fixture_module(runtime, "file:///fixtures/application-admission.js", r#"
import { documents, workbench } from "knot";
globalThis.calls = 0;
const observation = await workbench.observe(async (event) => {
  if (!globalThis.activationFinished || event.sequence <= observation.watermark) throw new Error("startup observation gap");
  globalThis.calls++;
  await documents.list();
  await observation[Symbol.asyncDispose]();
  globalThis.disposed = true;
});
globalThis.activationFinished = true;
"#).unwrap();
    let admission = pool.receive_request().unwrap();
    assert_eq!(
        admission.operation,
        operation::<declared::observe_workbench>(())
    );
    let subscription = WorkbenchSubscriptionId::new(911);
    let event = |sequence| ApplicationEvent {
        sequence,
        change: ApplicationChange::DocumentClosed {
            document: "document".into(),
        },
    };
    pool.dispatch_application_change(runtime, subscription, event(8))
        .unwrap();
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: admission.id,
        result: Ok(success::<declared::observe_workbench>(
            WorkbenchObservation {
                subscription,
                snapshot: ApplicationSnapshot::default(),
                watermark: 7,
            },
        )),
    })
    .unwrap();
    setup.wait().unwrap();
    let query = pool.receive_request().unwrap();
    assert_eq!(query.operation, operation::<declared::list_documents>(()));
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: query.id,
        result: Ok(success::<declared::list_documents>(vec![])),
    })
    .unwrap();
    let disposal = pool.receive_request().unwrap();
    assert_eq!(
        disposal.operation,
        operation::<declared::unobserve_workbench>(declared::WorkbenchSubscription {
            subscription
        })
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: disposal.id,
        result: Ok(success::<declared::unobserve_workbench>(())),
    })
    .unwrap();
    // A delivery after the listener disposed itself reaches nothing.
    pool.dispatch_application_change(runtime, subscription, event(9))
        .unwrap();
    assert_eq!(
        &*pool
            .execute(
                runtime,
                "verify-observation.js",
                "`${activationFinished}:${disposed}:${calls}`"
            )
            .unwrap()
            .wait()
            .unwrap()
            .value,
        "true:true:1"
    );
    pool.shutdown();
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
        success::<declared::active_buffer>(Some(BufferHandle::new(3))),
        success::<declared::subscribe_buffer_changes>(BufferSubscriptionId::new(910)),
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
            .arguments::<declared::unsubscribe_buffer_changes>()
            .is_some()
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: release.id,
        result: Ok(success::<declared::unsubscribe_buffer_changes>(())),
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
            .unwrap()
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
        result: Ok(success::<declared::active_buffer>(Some(BufferHandle::new(
            3,
        )))),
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
            .arguments::<declared::replace_editor_contributions>()
            .is_some()
    );
    assert!(
        dispose
            .operation
            .arguments::<declared::dispose_editor_contributions>()
            .is_some()
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: dispose.id,
        result: Ok(success::<declared::dispose_editor_contributions>(())),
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
        result: Ok(success::<declared::replace_editor_contributions>(())),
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
      for (let index = 0; index < 300; index++) data = { next: data };
      if ((await commands.invoke("plain-child", data)).kind !== "completed") throw new Error("plain JSON failed");
    "#,
    );
    let request = pool.receive_request().unwrap();
    let command = &request
        .operation
        .arguments::<declared::invoke_command>()
        .expect("command invocation")
        .command;
    let mut data = &command.arguments;
    for _ in 0..300 {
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
        Some(&CommandArgumentValue::Object(
            std::collections::BTreeMap::from([(
                "enabled".into(),
                CommandArgumentValue::Boolean(true)
            )])
        ))
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: request.id,
        result: Ok(success::<declared::invoke_command>(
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
        let data = capsule.data.lock().unwrap();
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
        assert!(capsule.local_state.pending.lock().unwrap().is_empty());
    }
    capsule.dispose();
}

#[test]
fn buffer_requests_and_typed_responses_round_trip() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(40);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    let execution = execute_captured_fixture(
        &pool,
        runtime,
        "file:///fixtures/buffers.js",
        r#"
                    const buffer = await editor.activeBuffer();
                globalThis.snapshot = await buffer.snapshot({ startByteOffset: 1, endByteOffset: 7 });
                globalThis.edit = await buffer.applyEdits([{
                  range: { startByteOffset: 2, endByteOffset: 5 }, text: "λ",
                }], { ifRevision: 7 });
                await buffer.contributions.replace([{
                  range: { startByteOffset: 0, endByteOffset: 2 },
                  decoration: { color: "warning", style: "wavy", fontWeight: 300, fontStyle: "italic" }, gutter: { color: "error", style: "dot", hover: "Broken\nline" }, command: "fixture.command", change: "modified", virtualText: { text: [{ text: "a" }, { text: "b", color: "error" }], placement: "endOfLine", hover: "Why" },
                }], { ifRevision: 8 });
                const disposable = await buffer.onDidChange(() => {});
                await disposable[Symbol.asyncDispose]();
                await buffer.contributions[Symbol.asyncDispose]();
            "#,
    );

    let active = pool.receive_request().unwrap();
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: active.id,
        result: Ok(success::<declared::active_buffer>(Some(BufferHandle::new(
            3,
        )))),
    })
    .unwrap();

    let request = pool.receive_request().unwrap();
    assert_eq!(
        request.operation,
        operation::<declared::snapshot>(declared::SnapshotArguments {
            buffer: BufferHandle::new(3),
            range: Some(ByteRange {
                start_byte_offset: 1,
                end_byte_offset: 7
            }),
        })
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: request.id,
        result: Ok(success::<declared::snapshot>(TextSnapshot {
            text: SnapshotText::from_utf8("é中z"),
            range: ByteRange {
                start_byte_offset: 1,
                end_byte_offset: 7,
            },
            revision: 7,
        })),
    })
    .unwrap();

    let request = pool.receive_request().unwrap();
    assert_eq!(
        request.operation,
        operation::<declared::apply_edits>(declared::EditArguments {
            buffer: BufferHandle::new(3),
            edits: vec![TextEdit {
                range: ByteRange {
                    start_byte_offset: 2,
                    end_byte_offset: 5
                },
                text: "λ".into(),
            }],
            if_revision: 7,
        })
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: request.id,
        result: Ok(success::<declared::apply_edits>(8)),
    })
    .unwrap();

    let request = pool.receive_request().unwrap();
    assert_eq!(
        request.operation,
        operation::<declared::replace_editor_contributions>(declared::ContributionArguments {
            buffer: BufferHandle::new(3),
            contributions: vec![EditorContribution {
                range: ByteRange {
                    start_byte_offset: 0,
                    end_byte_offset: 2
                },
                decoration: Some(Decoration {
                    font: FontFace {
                        weight: Some(300),
                        italic: true,
                    },
                    ..Decoration::new("warning", DecorationStyle::Wavy)
                }),
                gutter: Some(GutterMark {
                    hover: Some("Broken\nline".into()),
                    ..GutterMark::new("error", GutterStyle::Dot)
                }),
                command: Some("fixture.command".into()),
                change: Some(ContributionChange::Modified),
                virtual_text: Some(knot_protocol::VirtualText {
                    text: "ab".into(),
                    styles: vec![StyledRange {
                        range: 1..2,
                        style: TextStyle {
                            color: Some("error".into()),
                            ..TextStyle::default()
                        },
                    }],
                    placement: knot_protocol::VirtualTextPlacement::EndOfLine,
                    hover: Some("Why".into()),
                }),
            }],
            if_revision: 8,
        })
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: request.id,
        result: Ok(success::<declared::replace_editor_contributions>(())),
    })
    .unwrap();

    let request = pool.receive_request().unwrap();
    assert_eq!(
        request.operation,
        operation::<declared::subscribe_buffer_changes>(declared::BufferArguments {
            buffer: BufferHandle::new(3)
        })
    );
    let subscription = BufferSubscriptionId::new(12);
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: request.id,
        result: Ok(success::<declared::subscribe_buffer_changes>(subscription)),
    })
    .unwrap();
    let request = pool.receive_request().unwrap();
    assert_eq!(
        request.operation,
        operation::<declared::unsubscribe_buffer_changes>(declared::SubscriptionArguments {
            subscription
        })
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: request.id,
        result: Ok(success::<declared::unsubscribe_buffer_changes>(())),
    })
    .unwrap();
    let request = pool.receive_request().unwrap();
    assert_eq!(
        request.operation,
        operation::<declared::dispose_editor_contributions>(declared::BufferArguments {
            buffer: BufferHandle::new(3)
        })
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: request.id,
        result: Ok(success::<declared::dispose_editor_contributions>(())),
    })
    .unwrap();
    assert_eq!(execution.wait().unwrap(), CommandOutcome::Completed);
    pool.execute(runtime, "verify-buffers.js", r#"
        if (snapshot.text !== "é中z" || snapshot.revision !== 7) throw new Error("snapshot");
        if (snapshot.byteOffsetAtUtf16(1) !== 2 || snapshot.utf16OffsetAtByte(5) !== 2) throw new Error("unicode");
        if (edit.revision !== 8) throw new Error("edit");
    "#).unwrap().wait().unwrap();
    pool.shutdown();
}

#[test]
fn external_utf16_snapshot_storage_is_shared_and_released_on_unload() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtimes = [key(41), key(42)];
    let text: Arc<[u16]> = "héllo".encode_utf16().collect::<Vec<_>>().into();
    let weak = Arc::downgrade(&text);
    for runtime in runtimes {
        pool.load(runtime, IsolateConfig::default()).unwrap();
        let execution = execute_captured_fixture(
            &pool,
            runtime,
            format!("file:///fixtures/external-{}.js", runtime.extension.value()),
            r#"
                            const buffer = await editor.activeBuffer();
                    globalThis.heldSnapshot = await buffer.snapshot();
                "#,
        );
        let active = pool.receive_request().unwrap();
        pool.respond(HostResponse {
            extension: runtime.extension,
            lifecycle: runtime.lifecycle,
            id: active.id,
            result: Ok(success::<declared::active_buffer>(Some(BufferHandle::new(
                1,
            )))),
        })
        .unwrap();
        let request = pool.receive_request().unwrap();
        pool.respond(HostResponse {
            extension: runtime.extension,
            lifecycle: runtime.lifecycle,
            id: request.id,
            result: Ok(success::<declared::snapshot>(TextSnapshot {
                text: SnapshotText(Arc::clone(&text)),
                range: ByteRange {
                    start_byte_offset: 0,
                    end_byte_offset: 6,
                },
                revision: 0,
            })),
        })
        .unwrap();
        assert_eq!(execution.wait().unwrap(), CommandOutcome::Completed);
    }
    drop(text);
    assert_eq!(weak.strong_count(), 2);
    pool.unload(runtimes[0]).unwrap();
    assert_eq!(weak.strong_count(), 1);
    pool.unload(runtimes[1]).unwrap();
    assert_eq!(weak.strong_count(), 0);
    pool.shutdown();
}

#[test]
fn buffer_change_callbacks_are_serial_and_survive_listener_failure() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(44);
    let subscription = BufferSubscriptionId::new(9);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    pool.execute(
        runtime,
        "listener.js",
        r#"
        globalThis.listener = async (event) => {
          events.push(event.revision);
          if (event.revision === 1) throw new Error("expected listener failure");
        };
    "#,
    )
    .unwrap()
    .wait()
    .unwrap();
    install_buffer_listener(&pool, runtime, subscription, "file:///fixtures/listener.js");
    for revision in 1..=2 {
        pool.dispatch_buffer_change(
            runtime,
            subscription,
            BufferChange {
                buffer: BufferHandle::new(3),
                before_revision: revision - 1,
                revision,
                edits: vec![TextEdit {
                    range: ByteRange {
                        start_byte_offset: 0,
                        end_byte_offset: 0,
                    },
                    text: revision.to_string(),
                }],
            },
        )
        .unwrap();
    }
    pool.execute(
        runtime,
        "verify-events.js",
        r#"
        if (events.join(",") !== "1,2") throw new Error("events reordered");
    "#,
    )
    .unwrap()
    .wait()
    .unwrap();
    let metrics = pool.buffer_change_queue_metrics(runtime).unwrap();
    assert!(metrics.max_depth >= 1);
    assert!(metrics.max_enqueue_to_start_lag > Duration::ZERO);
    pool.shutdown();
}

#[test]
fn finite_slow_buffer_change_burst_is_lossless_and_measured() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(45);
    let subscription = BufferSubscriptionId::new(10);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    pool.execute(
        runtime,
        "slow-listener.js",
        r#"
        globalThis.listener = async (event) => {
          if (event.revision === 1) await event.buffer.snapshot();
          events.push(event.revision);
        };
    "#,
    )
    .unwrap()
    .wait()
    .unwrap();
    install_buffer_listener(
        &pool,
        runtime,
        subscription,
        "file:///fixtures/slow-listener.js",
    );
    for revision in 1..=8 {
        pool.dispatch_buffer_change(
            runtime,
            subscription,
            BufferChange {
                buffer: BufferHandle::new(3),
                before_revision: revision - 1,
                revision,
                edits: vec![],
            },
        )
        .unwrap();
    }
    let request = pool
        .receive_request_timeout(Duration::from_secs(1))
        .unwrap();
    wait_for_state(&pool, runtime, ExtensionState::AwaitingHostWork);
    let queued = pool.buffer_change_queue_metrics(runtime).unwrap();
    assert!(queued.max_depth >= 1, "metrics: {queued:?}");
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: request.id,
        result: Ok(success::<declared::snapshot>(TextSnapshot {
            text: SnapshotText::from_utf8(""),
            range: ByteRange {
                start_byte_offset: 0,
                end_byte_offset: 0,
            },
            revision: 1,
        })),
    })
    .unwrap();
    pool.execute(
        runtime,
        "verify-burst.js",
        r#"
        if (events.join(",") !== "1,2,3,4,5,6,7,8") throw new Error("events lost");
    "#,
    )
    .unwrap()
    .wait()
    .unwrap();
    let metrics = pool.buffer_change_queue_metrics(runtime).unwrap();
    assert!(metrics.max_depth >= 1, "metrics: {metrics:?}");
    assert!(metrics.max_enqueue_to_start_lag > Duration::ZERO);
    pool.shutdown();
}

#[test]
fn awaiting_buffer_listener_yields_single_worker_to_another_extension() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let waiting = key(46);
    let neighbor = key(47);
    let subscription = BufferSubscriptionId::new(11);
    pool.load(waiting, IsolateConfig::default()).unwrap();
    pool.load(neighbor, IsolateConfig::default()).unwrap();
    pool.execute(
        waiting,
        "async-listener.js",
        r#"
        globalThis.listener = async (event) => {
          await event.buffer.snapshot();
          events.push(event.revision);
        };
    "#,
    )
    .unwrap()
    .wait()
    .unwrap();
    install_buffer_listener(
        &pool,
        waiting,
        subscription,
        "file:///fixtures/async-listener.js",
    );
    pool.dispatch_buffer_change(
        waiting,
        subscription,
        BufferChange {
            buffer: BufferHandle::new(3),
            before_revision: 0,
            revision: 1,
            edits: vec![],
        },
    )
    .unwrap();
    let request = pool.receive_request().unwrap();
    wait_for_state(&pool, waiting, ExtensionState::AwaitingHostWork);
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
        result: Ok(success::<declared::snapshot>(TextSnapshot {
            text: SnapshotText::from_utf8(""),
            range: ByteRange {
                start_byte_offset: 0,
                end_byte_offset: 0,
            },
            revision: 1,
        })),
    })
    .unwrap();
    pool.execute(
        waiting,
        "verify-async-event.js",
        r#"
        if (events.join(",") !== "1") throw new Error("listener did not resume");
    "#,
    )
    .unwrap()
    .wait()
    .unwrap();
    pool.shutdown();
}

#[test]
fn unloading_a_buffer_listener_awaiting_host_work_rejects_its_late_response() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(49);
    let subscription = BufferSubscriptionId::new(12);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    pool.execute(
        runtime,
        "unload-listener.js",
        "globalThis.listener = async (event) => { await event.buffer.snapshot(); };",
    )
    .unwrap()
    .wait()
    .unwrap();
    install_buffer_listener(
        &pool,
        runtime,
        subscription,
        "file:///fixtures/unload-listener.js",
    );
    pool.dispatch_buffer_change(
        runtime,
        subscription,
        BufferChange {
            buffer: BufferHandle::new(3),
            before_revision: 0,
            revision: 1,
            edits: vec![],
        },
    )
    .unwrap();
    let request = pool.receive_request().unwrap();
    wait_for_state(&pool, runtime, ExtensionState::AwaitingHostWork);

    pool.unload(runtime).unwrap();
    assert_eq!(
        pool.respond(HostResponse {
            extension: runtime.extension,
            lifecycle: runtime.lifecycle,
            id: request.id,
            result: Ok(success::<declared::snapshot>(TextSnapshot {
                text: SnapshotText::from_utf8(""),
                range: ByteRange {
                    start_byte_offset: 0,
                    end_byte_offset: 0
                },
                revision: 1
            })),
        }),
        Err(RuntimeResponseError::WrongExtension)
    );
    pool.shutdown();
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
    #[derive(knot_handler_macros::HostError)]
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
                result: Err(knot_protocol::declarations::HostFailure {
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
        result: Ok(success::<declared::dispose_editor_contributions>(())),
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
fn facade_maps_every_host_error_to_a_stable_javascript_name() {
    let capsule = RuntimeCapsule::new(key(1), IsolateConfig::default()).unwrap();
    for (index, wire_name) in knot_protocol::declarations::registry()
        .error_codes()
        .into_iter()
        .enumerate()
    {
        let expected_name = "KnotHostError";
        capsule.set_test_host_error(test_failure(wire_name));
        let report = capsule
            .execute_fixture_module(
                &format!("file:///fixtures/host-error-{index}.js"),
                r#"
                    import * as knot from "knot"; const { workbench } = knot;
                    try {
                        await workbench.writeClipboardText("wait");
                    } catch (error) {
                        globalThis.hostErrorName = error.name;
                        globalThis.hostErrorCode = error.code;
                    }
                "#,
            )
            .unwrap();
        assert_eq!(&*report.value, "undefined");
        assert_eq!(
            &*capsule
                .execute("host-error-name.js", "hostErrorName")
                .unwrap()
                .value,
            expected_name
        );
        assert_eq!(
            &*capsule
                .execute("host-error-code.js", "hostErrorCode")
                .unwrap()
                .value,
            wire_name
        );
    }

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

fn install_semantic_providers(
    pool: &RuntimePool,
    runtime: ExtensionKey,
    tree_registration: TreeProviderRegistrationId,
    completion_registration: ProviderRegistrationId,
) {
    let setup = pool
        .execute_fixture_module(
            runtime,
            "file:///fixtures/semantic-providers.js",
            r#"
                import * as knot from "knot"; const { editor, workbench } = knot;
                for (const name of ["__knotRequestTreeChildren", "__knotRequestCompletions"]) {
                  if (Object.hasOwn(globalThis, name)) throw new Error("private provider dispatch exposed");
                  globalThis[name] = () => { throw new Error("untrusted provider dispatch replacement"); };
                }
                globalThis.providerEvents = [];
                globalThis.treeProvider = await workbench.registerView({
                  id: "example.outline",
                  title: "Outline",
                  content: { kind: "tree", provider: {
                    async getChildren(parentId) {
                      globalThis.providerEvents.push(`tree-${parentId ?? "root"}-start`);
                      if (parentId === "await") await workbench.writeClipboardText("tree wait");
                      if (parentId === "failure") throw new Error("expected tree failure");
                      globalThis.providerEvents.push(`tree-${parentId ?? "root"}-end`);
                      return [{
                        id: parentId === null ? "root" : `${parentId}.child`,
                        label: "Tree item",
                        description: "fixture",
                        icon: "symbol",
                        actions: [
                          { label: "Open", icon: "action.open", command: "example.open" },
                          { label: "Source", icon: { folder: "src" }, command: "example.open" },
                          { label: "Main", icon: { file: "main.rs" }, command: "example.open" },
                        ],
                        collapsibleState: parentId === null ? "expanded" : "none",
                      }];
                    },
                  }, density: "comfortable", columns: [{ width: 120 }, { width: 80.5 }] },
                });
                globalThis.completionProvider = await knot.completionContract.serve(
                  {
                    async provideCompletions(request) {
                      globalThis.providerEvents.push(`completion-${request.prefix}`);
                      if (request.prefix === "await") await workbench.writeClipboardText("completion wait");
                      if (request.prefix === "failure") {
                        throw new Error("expected completion failure");
                      }
                      return { items: [{ label: `${request.prefix}Item`, insertText: "inserted" }] };
                    },
                  },
                );
            "#,
        )
        .unwrap();
    let tree = pool
        .receive_request_timeout(Duration::from_secs(1))
        .unwrap_or_else(|| panic!("no registerView request: {:?}", pool.diagnostics()));
    assert_eq!(
        tree.operation,
        operation::<declared::register_tree_provider>(declared::TreeArguments {
            id: "example.outline".into(),
            title: "Outline".into(),
            content: knot_protocol::ViewContentKind::Tree,
            actions: Vec::new(),
            location: crate::app::workbench::Slot::LeftTop,
            order: None,
            visible: true,
            new_tab: None,
            drop: None,
            embedded: false,
            empty_center: false,
            density: crate::app::tree_view::TreeDensity::Comfortable,
            columns: vec![120., 80.5],
            resource_menu: true,
        })
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: tree.id,
        result: Ok(success::<declared::register_tree_provider>(
            tree_registration,
        )),
    })
    .unwrap();
    let completion = pool
        .receive_request_timeout(Duration::from_secs(1))
        .unwrap();
    assert_eq!(
        completion.operation,
        operation::<declared::serve_contract>(declared::ContractArguments {
            owner: "knot".into(),
            name: "completion".into(),
            schema: knot_model::contracts::ContractSchema::parse(
                r#"{"provideCompletions":{"kind":"fn","argument":{"kind":"object","fields":{"document":{"kind":"string"},"revision":{"kind":"int"},"cursorByteOffset":{"kind":"int"},"prefix":{"kind":"string"},"languageId":{"kind":"union","options":[{"kind":"string"},{"kind":"null"}]},"trigger":{"kind":"object","fields":{"kind":{"kind":"enum","values":["invoked","typed","character"]},"character":{"kind":"optional","schema":{"kind":"string"}}}}}},"result":{"kind":"object","fields":{"items":{"kind":"array","items":{"kind":"object","fields":{"label":{"kind":"string"},"insertText":{"kind":"string"},"kind":{"kind":"optional","schema":{"kind":"enum","values":["text","word","keyword","snippet","function","method","constructor","variable","constant","field","property","class","interface","struct","enum","module","type","unit","value","file","folder","color","event","operator","reference"]}},"detail":{"kind":"optional","schema":{"kind":"string"}},"filterText":{"kind":"optional","schema":{"kind":"string"}}}}},"incomplete":{"kind":"optional","schema":{"kind":"boolean"}}}}}}"#
            )
            .unwrap(),
            trigger_characters: Vec::new(),
        })
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: completion.id,
        result: Ok(success::<declared::serve_contract>(completion_registration)),
    })
    .unwrap();
    setup.wait().unwrap();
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
        operation::<declared::invalidate_tree_provider>(declared::TreeInvalidationArguments {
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
        result: Ok(success::<declared::invalidate_tree_provider>(())),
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
        operation::<declared::unregister_tree_provider>(declared::TreeRegistrationArguments {
            registration: tree_registration,
        }),
        operation::<declared::unregister_provider>(declared::ProviderRegistrationArguments {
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
                    .arguments::<declared::unregister_tree_provider>()
                    .is_some() =>
            {
                success::<declared::unregister_tree_provider>(())
            }
            operation
                if operation
                    .arguments::<declared::unregister_provider>()
                    .is_some() =>
            {
                success::<declared::unregister_provider>(())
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
        operation::<declared::register_command>(declared::RegisterCommandArguments {
            name: "knot.fixture.arguments".into(),
            metadata: "knot.fixture.arguments".into(),
        })
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: request.id,
        result: Ok(success::<declared::register_command>(registration)),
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
        operation::<declared::snapshot>(declared::SnapshotArguments {
            buffer: BufferHandle::new(17),
            range: None,
        })
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: snapshot.id,
        result: Ok(success::<declared::snapshot>(TextSnapshot {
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
        result: Ok(success::<declared::register_command>(registration)),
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
        operation::<declared::unregister_command>(declared::CommandRegistrationArguments {
            registration
        })
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: request.id,
        result: Ok(success::<declared::unregister_command>(())),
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
            result: Ok(success::<declared::register_command>(registration)),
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
            .arguments::<declared::invoke_command>()
            .is_some()
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: invoke.id,
        result: Ok(success::<declared::invoke_command>(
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
        operation::<declared::snapshot>(declared::SnapshotArguments {
            buffer: BufferHandle::new(23),
            range: None,
        })
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: snapshot.id,
        result: Ok(success::<declared::snapshot>(TextSnapshot {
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
        operation::<declared::complete_inline_command>(declared::InlineArguments {
            invocation: inner,
            outcome: CommandOutcome::Completed,
        })
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: completion.id,
        result: Ok(success::<declared::complete_inline_command>(())),
    })
    .unwrap();

    let active = pool
        .receive_request_timeout(Duration::from_secs(1))
        .unwrap();
    assert_eq!(active.invocation, Some(outer));
    assert_eq!(
        active.operation,
        operation::<declared::active_buffer>(declared::ContextArguments { target: None })
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: active.id,
        result: Ok(success::<declared::active_buffer>(Some(BufferHandle::new(
            23,
        )))),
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
        result: Ok(success::<declared::register_command>(registration)),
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
            .lock()
            .unwrap() = Some(gate.clone());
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
            result: Ok(success::<declared::snapshot>(TextSnapshot {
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

fn command_invocation(
    runtime: ExtensionKey,
    id: u64,
    registration: CommandRegistrationId,
) -> CommandInvocation {
    CommandInvocation {
        id: CommandInvocationId::new(id),
        name: "test.command".into(),
        registration,
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        arguments: CommandArgumentValue::Null,
        capture: None,
    }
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
        result: Ok(success::<declared::register_command>(registration)),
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
        result: Ok(success::<declared::register_command>(outer)),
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
        operation::<declared::register_command>(declared::RegisterCommandArguments {
            name: "early.inner".into(),
            metadata: "early.inner".into(),
        })
    );
    let early = pool
        .invoke_command(runtime, command_invocation(runtime, 2, inner), None)
        .unwrap();
    wait_for_state(&pool, runtime, ExtensionState::AwaitingHostWork);
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: registration.id,
        result: Ok(success::<declared::register_command>(inner)),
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
        result: Ok(success::<declared::register_command>(outer)),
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
        result: Ok(success::<declared::register_command>(inner)),
    })
    .unwrap();
    // The next registration is in flight; the early call runs anyway.
    let next = pool.receive_request().unwrap();
    assert_eq!(
        next.operation,
        operation::<declared::register_command>(declared::RegisterCommandArguments {
            name: "early.later".into(),
            metadata: "early.later".into(),
        })
    );
    assert_eq!(early.wait().unwrap(), CommandOutcome::Completed);
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: next.id,
        result: Ok(success::<declared::register_command>(later)),
    })
    .unwrap();
    assert_eq!(registering.wait().unwrap(), CommandOutcome::Completed);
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
        result: Ok(success::<declared::register_command>(registration)),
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
        let entered = gate.entered.lock().unwrap();
        let (_entered, timeout) = gate
            .ready
            .wait_timeout_while(entered, Duration::from_secs(1), |entered| *entered == 0)
            .unwrap();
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
        operation::<declared::list_documents>(())
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: followup.id,
        result: Ok(success::<declared::list_documents>(vec![])),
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
            result: Ok(success::<declared::register_command>(registration)),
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
        result: Ok(success::<declared::register_command>(registration)),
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
        result: Ok(success::<declared::register_command>(registration)),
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
                && failure.cause() == knot_host::lifecycle::FailureCause::OutOfMemory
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
                && failure.cause() == knot_host::lifecycle::FailureCause::OutOfMemory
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
    let output = Command::new(std::env::current_exe().unwrap())
        .arg("--exact")
        .arg("app::extensions::host::engine_tests::heap_exhaustion_probe_child")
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
        let entered = gate.entered.lock().unwrap();
        let (_entered, timeout) = gate
            .ready
            .wait_timeout_while(entered, Duration::from_secs(1), |entered| *entered == 0)
            .unwrap();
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
        result: Ok(success::<declared::register_command>(registration)),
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

#[test]
fn public_facade_is_semantic_and_private_bindings_are_hidden() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(1);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    pool.execute_fixture_module(
        runtime,
        "file:///fixtures/facade.js",
        r#"
            import * as knot from "knot";
            if (typeof Deno !== "undefined") throw new Error("Deno is exposed");
            if (typeof globalThis.__knotNativeBindings !== "undefined") {
                throw new Error("private native bindings are exposed");
            }
            if (Object.keys(knot).sort().join(",") !== "buffers,commands,completion,completionContract,decorations,diff,documents,editor,files,folderConfig,history,homeUri,icons,keymaps,languages,menus,pasteContract,platform,processes,recovery,settings,storage,terminals,themes,web,windows,workbench,workspaces") {
                throw new Error("unexpected public exports");
            }
            if (!Object.isFrozen(knot.editor) || !Object.isFrozen(knot.commands) || !Object.isFrozen(knot.workbench) || !Object.isFrozen(knot.storage)) {
                throw new Error("facade objects are mutable");
            }
            if (!Object.isFrozen(knot.files) || Object.keys(knot.files).sort().join(",") !== "copy,createDirectory,createFile,delete,isIgnored,list,onIndexChanged,readText,rename,reveal,search,searchText,stat,watch,writeText") {
                throw new Error("unexpected files facade");
            }
            if (Object.keys(knot.storage).sort().join(",") !== "delete,list,read,write") {
                throw new Error("storage facade is incomplete");
            }
            if (!Object.isFrozen(knot.recovery) || Object.keys(knot.recovery).sort().join(",") !== "list,release,restore,retain") {
                throw new Error("recovery facade is incomplete");
            }
            if (!Object.isFrozen(knot.settings) || Object.keys(knot.settings).sort().join(",") !== "define,get,observe,reset,set") {
                throw new Error("settings facade is incomplete");
            }
            if (!Object.isFrozen(knot.themes) || Object.keys(knot.themes).sort().join(",") !== "defineColor,get,list,register") {
                throw new Error("themes facade is incomplete");
            }
            if (!Object.isFrozen(knot.icons) || Object.keys(knot.icons).sort().join(",") !== "associate,define,listPacks,override,registerPack") {
                throw new Error("icons facade is incomplete");
            }
            if (!Object.isFrozen(knot.decorations) || Object.keys(knot.decorations).join(",") !== "createSource") {
                throw new Error("decorations facade is incomplete");
            }
            if (!Object.isFrozen(knot.menus) || Object.keys(knot.menus).join(",") !== "add") {
                throw new Error("menus facade is incomplete");
            }
            if (!Object.isFrozen(knot.keymaps) || Object.keys(knot.keymaps).sort().join(",") !== "bind,bindText,getPreset,listPresets,registerPreset,unbind,unbindText") {
                throw new Error("keymaps facade is incomplete");
            }
            if (!["macos", "windows", "linux"].includes(knot.platform)) {
                throw new Error("platform is missing");
            }
            if (knot.homeUri !== null && !(typeof knot.homeUri === "string" && knot.homeUri.startsWith("file:"))) {
                throw new Error("homeUri is neither a file URI nor null");
            }
            if (typeof knot.editor.activeBuffer !== "function"
                || typeof knot.commands.invalidArguments !== "function"
                || typeof knot.commands.invoke !== "function"
                || typeof knot.commands.register !== "function"
                || typeof knot.workbench.registerView !== "function") {
                throw new Error("facade shape is incomplete");
            }
        "#,
    )
    .unwrap()
    .wait()
    .unwrap();

    let unsupported = pool
        .execute_fixture_module(
            runtime,
            "file:///fixtures/unsupported.js",
            r#"
                import * as knot from "knot"; const { workbench } = knot;
                await workbench.writeClipboardText("wait");
            "#,
        )
        .unwrap();
    let request = pool.receive_request().unwrap();
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: request.id,
        result: Err(test_failure("UnsupportedOperation")),
    })
    .unwrap();
    let unsupported = unsupported.wait().unwrap_err();
    assert_eq!(unsupported.kind(), RuntimeErrorKind::Rejection);
    assert!(unsupported.message().contains("UnsupportedOperation"));
    pool.shutdown();
}

#[test]
fn failing_commands_tree_providers_and_provider_calls_are_logged_with_a_stack() {
    #[derive(Clone, Default)]
    struct Captured(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);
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
    // Pool workers run on their own threads, so the subscriber is global; no
    // other test in this binary installs one.
    tracing::subscriber::set_global_default(crate::app::logging::subscriber(
        {
            let captured = captured.clone();
            move || captured.clone()
        },
        None,
    ))
    .unwrap();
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
        success::<declared::register_command>(CommandRegistrationId::new(910)),
        success::<declared::register_tree_provider>(TreeProviderRegistrationId::new(911)),
        success::<declared::serve_contract>(ProviderRegistrationId::new(912)),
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
    let text = String::from_utf8(captured.0.lock().unwrap().clone()).unwrap();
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
