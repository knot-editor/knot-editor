mod arguments;
mod buffers;
mod cancellation;
mod commands;
mod config;
mod console;
mod disposal;
mod keybindings;
mod limits;
mod observation;
mod operations;
mod packages;
mod providers;
mod requests;
mod runtime;
mod timers;
mod trees;

use super::*;
use crate::scheduler::{TEST_WAIT, recv_bounded};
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

/// What a subscriber logged.
#[derive(Clone, Default)]
struct CapturedLog(Arc<Mutex<Vec<u8>>>);

impl CapturedLog {
    fn writer(&self) -> impl Fn() -> Self + use<> {
        let captured = self.clone();
        move || captured.clone()
    }

    /// Captures what every thread logs, pool workers included. The subscriber is
    /// global, so a process can install only one: nextest gives each test its own.
    fn install(&self) {
        let subscriber = tracing_subscriber::fmt()
            .with_writer(self.writer())
            .with_ansi(false)
            .finish();
        tracing::subscriber::set_global_default(subscriber).unwrap();
    }

    fn text(&self) -> String {
        String::from_utf8(self.0.lock().clone()).unwrap()
    }
}

impl std::io::Write for CapturedLog {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn wait_for_state(pool: &RuntimePool, key: ExtensionKey, expected: ExtensionState) {
    let deadline = Instant::now() + TEST_WAIT;
    loop {
        let state = pool.scheduler_handle.state(key).unwrap();
        if state == expected {
            return;
        }
        assert!(Instant::now() < deadline, "state remained {state:?}");
        std::thread::yield_now();
    }
}

/// Loads an extension of one or two modules, `pre-init.js` and `post-init.js`,
/// without evaluating them: each runs as a root of its own by [`evaluate`].
fn load_phases(pool: &RuntimePool, runtime: ExtensionKey, sources: &[&str]) {
    let entries = &["pre-init.js", "post-init.js"][..sources.len()];
    let files: Vec<_> = entries
        .iter()
        .copied()
        .zip(sources.iter().copied())
        .collect();
    let graph = config_graph(entries, &files);
    pool.load_personal_config(runtime, IsolateConfig::default(), graph)
        .unwrap();
}

/// Queues the evaluation of one module of [`load_phases`].
fn evaluate(pool: &RuntimePool, runtime: ExtensionKey, phase: ConfigPhase) -> RuntimeExecution {
    pool.evaluate_personal_config_phase(runtime, phase).unwrap()
}

/// Once every turn of `runtime` is over and nothing is outstanding, the value
/// of the expression `source`.
fn inspect(pool: &RuntimePool, runtime: ExtensionKey, source: &str) -> String {
    wait_for_state(pool, runtime, ExtensionState::Idle);
    eval(pool, runtime, source)
}

/// The value of the expression `source`, read between turns of `runtime`.
fn eval(pool: &RuntimePool, runtime: ExtensionKey, source: &str) -> String {
    let report = pool.capsule(runtime).unwrap().eval_script(source).unwrap();
    report.value.to_string()
}

/// Loads an extension that [`neighbor_answers`] then runs.
fn load_neighbor(pool: &RuntimePool, neighbor: ExtensionKey) {
    load_phases(pool, neighbor, &["globalThis.answer = 6 * 7;"]);
}

/// Whether a turn of `neighbor` runs to completion.
fn neighbor_answers(pool: &RuntimePool, neighbor: ExtensionKey) -> bool {
    evaluate(pool, neighbor, ConfigPhase::PreInit)
        .wait()
        .unwrap();
    inspect(pool, neighbor, "answer") == "42"
}

/// Registers the command that [`start`] and [`run`] invoke: it runs its
/// argument as a script, in the command's turn.
const SCRIPT_COMMAND: &str = r#"
    import { commands as scriptCommands } from "knot";
    await scriptCommands.register("fixture.script", async (context) => {
      globalThis.scriptResult = await (0, eval)(context.arguments);
    });
"#;

const SCRIPT_REGISTRATION: CommandRegistrationId = CommandRegistrationId::new(899);

/// Loads `source` after [`SCRIPT_COMMAND`], and returns its evaluation once
/// the command is registered.
fn load_with_script_command(
    pool: &RuntimePool,
    runtime: ExtensionKey,
    config: IsolateConfig,
    specifier: &str,
    source: &str,
) -> RuntimeExecution {
    let source = format!("{SCRIPT_COMMAND}{source}");
    let graph = fixture_graph(specifier, &source);
    let loading = pool.load_package(runtime, config, graph).unwrap();
    let request = pool.receive_request().unwrap();
    pool.respond(HostResponse {
        key: runtime,
        id: request.id,
        result: Ok(success::<operations::register_command>(SCRIPT_REGISTRATION)),
    })
    .unwrap();
    loading
}

/// Queues a command root that runs `source` as the script
/// `file:///fixtures/run.js`, and awaits its value.
fn start(pool: &RuntimePool, runtime: ExtensionKey, source: &str) -> RuntimeCommandExecution {
    let source = format!("{source}\n//# sourceURL=file:///fixtures/run.js");
    let invocation = CommandInvocation {
        arguments: CommandArgumentValue::String(source),
        ..command_invocation(runtime, 899, SCRIPT_REGISTRATION)
    };
    pool.invoke_command(runtime, invocation, None).unwrap()
}

/// The value of `source`, run by a command root queued after every expiry
/// delivered so far.
fn run(pool: &RuntimePool, runtime: ExtensionKey, source: &str) -> String {
    assert_eq!(
        start(pool, runtime, source).wait().unwrap(),
        CommandOutcome::Completed
    );
    eval(pool, runtime, "scriptResult")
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
    let setup = load_with_script_command(
        pool,
        runtime,
        IsolateConfig::default(),
        module.as_ref(),
        &source,
    );
    let registration_request = pool.receive_request().unwrap();
    let registration = CommandRegistrationId::new(900);
    assert!(
        registration_request
            .operation
            .arguments::<operations::register_command>()
            .is_some()
    );
    pool.respond(HostResponse {
        key: runtime,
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
            key: runtime,
            arguments: CommandArgumentValue::Null,
            capture: Some(Box::new(CommandCapture {
                authority: CommandInvocationId::new(900),
                window: "fixture-window".into(),
                view: None,
                view_target: None,
                tool: None,
                resource: None,
                resources: Vec::new(),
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

fn command_invocation(
    runtime: ExtensionKey,
    id: u64,
    registration: CommandRegistrationId,
) -> CommandInvocation {
    CommandInvocation {
        id: CommandInvocationId::new(id),
        name: "test.command".into(),
        registration,
        key: runtime,
        arguments: CommandArgumentValue::Null,
        capture: None,
    }
}

/// Registers a tree provider and a completion provider.
const SEMANTIC_PROVIDERS: &str = r#"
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
"#;

fn install_semantic_providers(
    pool: &RuntimePool,
    runtime: ExtensionKey,
    tree_registration: TreeProviderRegistrationId,
    completion_registration: ProviderRegistrationId,
) {
    let setup = load_with_script_command(
        pool,
        runtime,
        IsolateConfig::default(),
        "file:///fixtures/semantic-providers.js",
        SEMANTIC_PROVIDERS,
    );
    answer_semantic_providers(pool, runtime, tree_registration, completion_registration);
    setup.wait().unwrap();
}

/// Responds to the registrations [`SEMANTIC_PROVIDERS`] requests.
fn answer_semantic_providers(
    pool: &RuntimePool,
    runtime: ExtensionKey,
    tree_registration: TreeProviderRegistrationId,
    completion_registration: ProviderRegistrationId,
) {
    let tree = pool
        .receive_request_timeout(Duration::from_secs(1))
        .unwrap_or_else(|| panic!("no registerView request: {:?}", pool.diagnostics()));
    assert_eq!(
        tree.operation,
        operation::<operations::register_tree_provider>(operations::ViewArguments {
            id: "example.outline".into(),
            title: "Outline".into(),
            content: Some(operations::ViewContent::Tree(operations::TreeLook {
                density: Some("comfortable".into()),
                columns: [120., 80.5]
                    .map(|width| operations::TreeColumn { width })
                    .to_vec(),
                selection: None,
            })),
            placement: None,
            actions: Vec::new(),
            new_tab: None,
            drop: None,
            drop_files: None,
            open_selection: None,
            embedded: false,
        })
    );
    pool.respond(HostResponse {
        key: runtime,
        id: tree.id,
        result: Ok(success::<operations::register_tree_provider>(
            tree_registration,
        )),
    })
    .unwrap();
    let completion = pool
        .receive_request_timeout(Duration::from_secs(1))
        .unwrap();
    assert_eq!(
        completion.operation,
        operation::<operations::serve_contract>(operations::ServeArguments {
            owner: "knot".into(),
            name: "completion".into(),
            schema: r#"{"provideCompletions":{"kind":"fn","argument":{"kind":"object","fields":{"document":{"kind":"string"},"revision":{"kind":"int"},"cursorByteOffset":{"kind":"int"},"prefix":{"kind":"string"},"languageId":{"kind":"union","options":[{"kind":"string"},{"kind":"null"}]},"trigger":{"kind":"object","fields":{"kind":{"kind":"enum","values":["invoked","typed","character"]},"character":{"kind":"optional","schema":{"kind":"string"}}}}}},"result":{"kind":"object","fields":{"items":{"kind":"array","items":{"kind":"object","fields":{"label":{"kind":"string"},"insertText":{"kind":"string"},"kind":{"kind":"optional","schema":{"kind":"enum","values":["text","word","keyword","snippet","function","method","constructor","variable","constant","field","property","class","interface","struct","enum","module","type","unit","value","file","folder","color","event","operator","reference"]}},"detail":{"kind":"optional","schema":{"kind":"string"}},"filterText":{"kind":"optional","schema":{"kind":"string"}}}}},"incomplete":{"kind":"optional","schema":{"kind":"boolean"}}}}}}"#.into(),
            options: None,
        })
    );
    pool.respond(HostResponse {
        key: runtime,
        id: completion.id,
        result: Ok(success::<operations::serve_contract>(
            completion_registration,
        )),
    })
    .unwrap();
}
