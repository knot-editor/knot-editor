mod arguments;
mod buffers;
mod config;
mod console;
mod disposal;
mod keybindings;
mod limits;
mod observation;
mod operations;
mod packages;
mod requests;
mod runtime;
mod timers;

use super::*;
use crate::scheduler::TEST_WAIT;
use crate::{
    lifecycle::ExtensionState,
    module_graph::{ConfigPhase, ModuleGraph},
};
use knot_protocol::ExtensionLifecycleId;
use knot_protocol::declarations::HostArguments;
use knot_protocol::{
    BufferChange, BufferHandle, BufferSubscriptionId, ByteRange, CommandCapture,
    CommandRegistrationId, ExtensionId, KeybindingArguments, ProviderRegistrationId, TextEdit,
    TreeProviderRegistrationId,
};
use operations::{clipboard_operation, clipboard_written, keybindings_applied, operation, success};
use std::{
    collections::HashSet,
    pin::pin,
    sync::{Arc, atomic::Ordering},
    time::{Duration, Instant},
};
use std::{num::NonZeroUsize, sync::mpsc, thread::ThreadId};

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

fn wait_for_state(pool: &RuntimePool, key: ExtensionKey, expected: ExtensionState) {
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        let state = pool.scheduler_handle.state(key).unwrap();
        if state == expected {
            return;
        }
        assert!(Instant::now() < deadline, "state remained {state:?}");
        std::thread::yield_now();
    }
}

/// Runs `source` as a root queued after every expiry delivered so far.
fn run(pool: &RuntimePool, runtime: ExtensionKey, source: &str) -> String {
    pool.execute(runtime, "file:///timers/run.js", source)
        .unwrap()
        .wait()
        .unwrap()
        .value
        .to_string()
}

fn test_failure(code: &'static str) -> HostFailure {
    HostFailure {
        code,
        message: code.into(),
        details: serde_json::Value::Null,
    }
}

/// A native completion request of provider `registration` for `prefix`.
fn completion_call(registration: ProviderRegistrationId, prefix: &str) -> ProviderCallRequest {
    ProviderCallRequest {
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
            .arguments::<operations::register_command>()
            .is_some()
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: registration_request.id,
        result: Ok(success::<operations::register_command>(registration)),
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
            capture: Some(Box::new(CommandCapture {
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
