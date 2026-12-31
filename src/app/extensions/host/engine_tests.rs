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

fn clipboard_operation(text: &str) -> DeclaredRequest {
    operation::<declared::write_clipboard>(declared::ClipboardArguments { text: text.into() })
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

use knot_host::{engine::*, lifecycle::ExtensionState, scheduler::PoolConfig};
use knot_protocol::{
    BufferHandle, ByteRange, CommandArgumentValue, CommandInvocation, CommandInvocationId,
    CommandInvokeDispatch, CommandOutcome, CommandRegistrationId, ExtensionId, HostResponse,
    ProviderRegistrationId, SnapshotText, TextSnapshot, TreeChildrenRequest,
    TreeProviderRegistrationId, declarations::HostFailure,
};
use knot_protocol::{ExtensionKey, ExtensionLifecycleId};
use knot_protocol::{FontFace, IconRef, StyledRange, TextStyle};
use std::{collections::BTreeMap, num::NonZeroUsize, process::Command, sync::mpsc};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

fn key(extension: u64) -> ExtensionKey {
    ExtensionKey::new(ExtensionId::new(extension), ExtensionLifecycleId::new(1))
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
          if (parent === "waiting") return new Promise((resolve) => { globalThis.answerWaiting = () => resolve([row("late")]); });
          if (parent === "releasing") { answerWaiting(); return [row("early")]; }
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
    assert_eq!(next.items[0].label.text, r#"["r9",0]"#);
    assert!(next.more);
    let refreshed = children("page", None, 120).unwrap();
    assert_eq!(refreshed.items[0].label.text, "[null,120]");
    assert_eq!(children("last", None, 0).unwrap(), Default::default());
    let whole = children("whole", None, 0).unwrap();
    assert_eq!((whole.items.len(), whole.more), (1, false));
    assert!(children("no-more", None, 0).is_err());
    assert!(children("no-items", None, 0).is_err());
    // Each of two requests served at once gets its own page.
    let start = |parent: &str| {
        let request = TreeChildrenRequest {
            registration,
            window: "1".into(),
            view: knot_protocol::ViewId::new(1),
            key: None,
            parent_id: Some(parent.into()),
            after: None,
            count: 0,
            generation: 1,
        };
        pool.request_tree_children(runtime, request).unwrap()
    };
    let (waiting, releasing) = (start("waiting"), start("releasing"));
    for (request, label) in [(releasing, "early"), (waiting, "late")] {
        let page = request.wait().unwrap().result.unwrap();
        assert_eq!(page.items[0].label.text, label);
    }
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
            None => {
                let message = result.unwrap_err().message;
                assert!(
                    message.starts_with("TypeError: items[0].tooltip must be text"),
                    "{message}"
                );
            }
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
    assert_eq!(item.label.text, "Fix é tag");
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
        item.label.styles,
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
        operation::<declared::register_tree_provider>(declared::ViewArguments {
            id: "example.outline".into(),
            title: "Outline".into(),
            content: Some(declared::ViewContent::Tree(declared::TreeLook {
                density: crate::app::tree_view::TreeDensity::Comfortable,
                columns: [120., 80.5]
                    .map(|width| declared::TreeColumn { width })
                    .to_vec(),
                resource_menu: true,
            })),
            placement: Default::default(),
            actions: Vec::new(),
            new_tab: None,
            drop: None,
            embedded: false,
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
        operation::<declared::serve_contract>(declared::ServeArguments {
            owner: "knot".into(),
            name: "completion".into(),
            schema: knot_model::contracts::ContractSchema::parse(
                r#"{"provideCompletions":{"kind":"fn","argument":{"kind":"object","fields":{"document":{"kind":"string"},"revision":{"kind":"int"},"cursorByteOffset":{"kind":"int"},"prefix":{"kind":"string"},"languageId":{"kind":"union","options":[{"kind":"string"},{"kind":"null"}]},"trigger":{"kind":"object","fields":{"kind":{"kind":"enum","values":["invoked","typed","character"]},"character":{"kind":"optional","schema":{"kind":"string"}}}}}},"result":{"kind":"object","fields":{"items":{"kind":"array","items":{"kind":"object","fields":{"label":{"kind":"string"},"insertText":{"kind":"string"},"kind":{"kind":"optional","schema":{"kind":"enum","values":["text","word","keyword","snippet","function","method","constructor","variable","constant","field","property","class","interface","struct","enum","module","type","unit","value","file","folder","color","event","operator","reference"]}},"detail":{"kind":"optional","schema":{"kind":"string"}},"filterText":{"kind":"optional","schema":{"kind":"string"}}}}},"incomplete":{"kind":"optional","schema":{"kind":"boolean"}}}}}}"#
            )
            .unwrap(),
            options: None,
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
        operation::<declared::register_command>("knot.fixture.arguments".into())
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
        operation::<declared::register_command>("early.inner".into())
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
        operation::<declared::register_command>("early.later".into())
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
    struct Captured(Arc<std::sync::Mutex<Vec<u8>>>);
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
