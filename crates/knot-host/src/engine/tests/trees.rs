use super::*;
use knot_protocol::{FontFace, StyledRange, TextStyle};

#[test]
fn tree_results_require_iterables_and_validate_only_recognized_item_fields() {
    let pool = runtime_pool(PoolConfig::single_worker());
    let runtime = key(195);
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
        key: runtime,
        id: request.id,
        result: Ok(success::<operations::register_tree_provider>(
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
    inspect(
        &pool,
        runtime,
        "delete Object.prototype.toJSON; delete Object.prototype.error",
    );
    pool.shutdown();
}

#[test]
fn a_tree_provider_answers_in_pages() {
    let pool = runtime_pool(PoolConfig::single_worker());
    let runtime = key(198);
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
        key: runtime,
        id: request.id,
        result: Ok(success::<operations::register_tree_provider>(registration)),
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
    let pool = runtime_pool(PoolConfig::single_worker());
    let runtime = key(197);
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
        key: runtime,
        id: request.id,
        result: Ok(success::<operations::register_tree_provider>(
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
    let pool = runtime_pool(PoolConfig::single_worker());
    let runtime = key(198);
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
        key: runtime,
        id: request.id,
        result: Ok(success::<operations::register_tree_provider>(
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

    let pool = runtime_pool(PoolConfig::single_worker());
    let runtime = key(197);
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
        key: runtime,
        id: request.id,
        result: Ok(success::<operations::register_tree_provider>(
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
fn a_tree_selection_listener_gets_the_lead_and_the_rows_frozen() {
    let pool = runtime_pool(PoolConfig::single_worker());
    let runtime = key(199);
    let setup = pool
        .execute_fixture_module(
            runtime,
            "file:///fixtures/tree-selection.js",
            r#"
import { workbench } from "knot";
globalThis.log = [];
const content = { kind: "tree", selection: "single", provider: { getChildren: () => [] } };
const view = await workbench.registerView({ id: "example.tree", title: "Tree", content });
await view.onDidChangeSelection((change) => {
  const { key, lead, ids } = change;
  log.push(JSON.stringify({ key, lead, ids }), Object.isFrozen(change) && Object.isFrozen(ids));
});
"#,
        )
        .unwrap();
    let respond = |request: &HostRequest, result| {
        pool.respond(HostResponse {
            key: runtime,
            id: request.id,
            result: Ok(result),
        })
        .unwrap();
    };
    let register = pool.receive_request().unwrap();
    let arguments = register
        .operation
        .arguments::<operations::register_tree_provider>()
        .unwrap();
    let Some(operations::ViewContent::Tree(look)) = &arguments.content else {
        panic!("a tree");
    };
    assert_eq!(look.selection.as_deref(), Some("single"));
    respond(
        &register,
        success::<operations::register_tree_provider>(TreeProviderRegistrationId::new(912)),
    );
    let watch = pool.receive_request().unwrap();
    assert_eq!(watch.operation.descriptor.name, "watchTreeSelection");
    respond(&watch, success::<operations::watch_tree_selection>(()));
    setup.wait().unwrap();

    pool.dispatch_editor_event(runtime, 912, EditorEvent::TreeSelectionChanged)
        .unwrap();
    let acknowledge = pool.receive_request().unwrap();
    respond(
        &acknowledge,
        success::<operations::acknowledge_tree_selection>(vec![operations::TreeSelectionChange {
            window: "1".into(),
            instance: "4".into(),
            key: Some("left".into()),
            lead: Some("b".into()),
            ids: vec!["a".into(), "b".into()],
        }]),
    );
    assert_eq!(
        inspect(&pool, runtime, "log.join(' ')"),
        r#"{"key":"left","lead":"b","ids":["a","b"]} true"#
    );
    pool.shutdown();
}
