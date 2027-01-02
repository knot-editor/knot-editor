//! `onDidChangeSelection` and `treeSelection` tell a package which rows an
//! instance of its tree has selected.
use super::*;
use crate::app::tree_view::TreeView;
use crate::test_support::settle;
use knot_protocol::ExtensionKey;

/// The listener logs `<window>:<row>` for each call, and the log goes to the
/// clipboard after each entry.
const SOURCE: &str = r#"
import { commands, windows, workbench } from "knot";
let rows = ["a", "b", "c"];
let gate = null;
const instances = new Map();
const seen = [];
const log = [];
let asked = [];
const tree = (id, embedded, selection) => workbench.registerView({
  id, title: id, embedded,
  content: { kind: "tree", selection, provider: { getChildren: (parentId, { window, instance, key }) => {
    instances.set(instance, window);
    asked.push(key);
    if (parentId === "dir") return [{ id: "leaf", label: "leaf", collapsibleState: "none" }];
    return [
      ...rows.map((id) => ({ id, label: id, collapsibleState: "none" })),
      { id: "dir", label: "dir", collapsibleState: "collapsed" },
    ];
  } } },
});
const listener = async ({ window, instance, lead, ids }) => {
  if (instances.get(instance) !== window) throw new Error("another window's instance");
  if (!seen.includes(window)) seen.push(window);
  const rows = ids.length > 1 ? `${ids.join("+")}@${lead}` : ids[0] ?? null;
  log.push(`${seen.indexOf(window)}:${rows}`);
  await workbench.writeClipboardText(log.join(" "));
  if (gate !== null) await gate.promise;
};
const view = await tree("selection.tree", false);
const embedded = await tree("selection.embedded", true);
await tree("selection.single", false, "single");
const tool = await workbench.registerView({
  id: "selection.tool", title: "Tool", content: { kind: "layout" }, placement: { location: "rightTop" },
});
try {
  await tool.onDidChangeSelection(listener);
  throw new Error("a layout has no selection");
} catch (error) {
  if (error.code !== "ContentKindMismatch") throw error;
}
const listening = await view.onDidChangeSelection(listener);
await embedded.onDidChangeSelection(listener);
const command = (name, run) => commands.register(`selection.${name}`, run);
await command("embed", () => tool.update({
  layout: { type: "column", children: [{ type: "tree", key: "tree", view: embedded }] },
}));
// Two trees of one registration, told apart by their members' keys.
await command("twins", async () => {
  asked = [];
  await tool.update({ layout: { type: "row", children: [
    { type: "tree", key: "left", view: embedded },
    { type: "tree", key: "right", view: embedded },
  ] } });
  await embedded.onDidChangeSelection(({ key, ids }) => workbench.writeClipboardText(`${key}:${ids}`));
});
await command("refresh-right", async () => {
  if (!asked.includes("left") || !asked.includes("right")) throw new Error(`asked: ${asked}`);
  asked = [];
  await embedded.invalidate(null, undefined, "right");
  try {
    await embedded.invalidate(null, undefined, "gone");
  } catch (error) {
    if (error.code === "ViewNotFound") return;
    throw error;
  }
  throw new Error("no member has the key");
});
await command("expect-right", async () => {
  if (asked.join() !== "right") throw new Error(`asked: ${asked}`);
});
await command("reveal-right", () => embedded.reveal(["c"], undefined, "right"));
await command("hold", async () => { gate = Promise.withResolvers(); });
await command("release", async () => { gate.resolve(); gate = null; });
await command("without-b", async () => { rows = ["a", "c"]; await view.invalidate(); });
await command("with-b", async () => { rows = ["a", "b", "c"]; await view.invalidate(); });
await command("reveal", () => view.reveal(["dir", "leaf"]));
await command("stop-listening", () => listening[Symbol.asyncDispose]());
await command("query", () => commands.unavailable());
await commands.registerForView("selection.tree", "selection.query", async ({ target }) => {
  const selection = await workbench.treeSelection(target);
  if (!Object.isFrozen(selection) || !Object.isFrozen(selection.ids)) throw new Error("not frozen");
  await workbench.writeClipboardText(JSON.stringify(selection));
});
await command("dispose", () => view[Symbol.asyncDispose]());
"#;

struct Fixture {
    host: Entity<crate::app::extensions::host::ProductExtensionHost>,
    key: ExtensionKey,
    window: Entity<KnotWindow>,
    native_window: gpui::AnyWindowHandle,
    tree: Entity<TreeView>,
}

impl Fixture {
    fn start(cx: &mut TestAppContext) -> Self {
        let documents = install_globals(cx);
        cx.update(super::super::bind_product_keys);
        let host = cx.update(install_host);
        let document = cx.update(|cx| create_untitled_document(&documents, cx));
        let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
        let (window, native_window) = product_window(document, model, cx);
        let key = ExtensionKey::new(ExtensionId::new(993), ExtensionLifecycleId::new(1));
        let loaded = Arc::new(Mutex::new(None));
        let result = loaded.clone();
        host.update(cx, |host, cx| {
            let execution = host.load_test_source(key, SOURCE).unwrap();
            cx.spawn(async move |_, _| {
                *result.lock().unwrap() = Some(execution.await.map(|_| ()));
            })
            .detach();
        });
        wait_for_api_condition(cx, |_| loaded.lock().unwrap().is_some());
        loaded.lock().unwrap().take().unwrap().unwrap();
        let tree = loaded_tree(&window, cx);
        focus(&tree, native_window, cx);
        Self {
            host,
            key,
            window,
            native_window,
            tree,
        }
    }

    fn press(&self, keys: &str, cx: &mut TestAppContext) {
        cx.simulate_keystrokes(self.native_window, keys);
        settle(cx);
    }

    fn run(&self, name: &'static str, cx: &mut TestAppContext) {
        let execution = dispatch_product_command(&self.window, self.native_window, name, cx);
        assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
        settle(cx);
    }
}

fn loaded_tree(window: &Entity<KnotWindow>, cx: &mut TestAppContext) -> Entity<TreeView> {
    let tree = wait_for_contributed_view(window, "selection.tree", cx);
    wait_for_api_condition(cx, |cx| tree.read(cx).root_labels().len() == 4);
    tree
}

/// The tree in the layout tool window, once its rows are loaded.
fn embedded_tree(window: &Entity<KnotWindow>, cx: &mut TestAppContext) -> Entity<TreeView> {
    let mut found = None;
    wait_for_api_condition(cx, |cx| {
        found = window
            .read(cx)
            .contributed_views
            .get("selection.tool")
            .and_then(|tool| tool.layout().read(cx).leaves().into_iter().next())
            .and_then(|leaf| match leaf {
                crate::app::view_layout::Leaf::Tree(tree) => Some(tree),
                _ => None,
            });
        found
            .as_ref()
            .is_some_and(|tree| tree.read(cx).root_labels().len() == 4)
    });
    found.unwrap()
}

fn focus(tree: &Entity<TreeView>, native_window: gpui::AnyWindowHandle, cx: &mut TestAppContext) {
    cx.update_window(native_window, |_, native_window, cx| {
        let handle = tree.focus_handle(cx);
        handle.focus(native_window, cx);
        focus_view(&handle, native_window, cx);
    })
    .unwrap();
    settle(cx);
}

fn logged(cx: &gpui::App) -> String {
    cx.read_from_clipboard()
        .and_then(|item| item.text())
        .unwrap_or_default()
}

fn wait_for_log(expected: &str, cx: &mut TestAppContext) {
    let mut last = String::new();
    wait_for_api_condition(cx, |cx| {
        let log = logged(cx);
        if log != last {
            eprintln!("logged {log:?}, expecting {expected:?}");
            last = log;
        }
        last == expected
    });
}

#[gpui::test]
fn keys_clicks_speed_search_and_reveal_report_the_selected_row(cx: &mut TestAppContext) {
    let fixture = Fixture::start(cx);
    fixture.press("down", cx);
    wait_for_log("0:a", cx);
    fixture.press("down", cx);
    wait_for_log("0:a 0:b", cx);

    let mut visual = VisualTestContext::from_window(fixture.native_window, cx);
    let row = visual
        .debug_bounds("extension-tree-row-2")
        .expect("the row is laid out")
        .center();
    visual.simulate_click(row, Modifiers::default());
    wait_for_log("0:a 0:b 0:c", cx);

    // The best match is selected, and the selected row again says nothing.
    fixture.press("a", cx);
    wait_for_log("0:a 0:b 0:c 0:a", cx);
    fixture.press("escape", cx);
    fixture.press("home", cx);
    fixture.run("selection.reveal", cx);
    wait_for_log("0:a 0:b 0:c 0:a 0:leaf", cx);
}

#[gpui::test]
fn several_rows_are_reported_and_queried_in_display_order_with_their_lead(cx: &mut TestAppContext) {
    let fixture = Fixture::start(cx);
    fixture.run("selection.query", cx);
    wait_for_log(r#"{"lead":null,"ids":[]}"#, cx);
    fixture
        .tree
        .update(cx, |tree, cx| tree.select_items(&["c", "a"], cx));
    wait_for_log("0:a+c@a", cx);
    fixture.run("selection.query", cx);
    wait_for_log(r#"{"lead":"a","ids":["a","c"]}"#, cx);

    // A row that a refresh leaves out is not among them.
    fixture
        .tree
        .update(cx, |tree, cx| tree.select_items(&["a", "b"], cx));
    fixture.run("selection.without-b", cx);
    fixture.run("selection.query", cx);
    wait_for_log(r#"{"lead":null,"ids":["a"]}"#, cx);
}

#[gpui::test]
fn select_all_reaches_the_focused_tree(cx: &mut TestAppContext) {
    let fixture = Fixture::start(cx);
    fixture.press("secondary-a", cx);
    wait_for_log("0:a+b+c+dir@a", cx);
}

#[gpui::test]
fn a_tree_registered_for_single_selection_has_no_select_all(cx: &mut TestAppContext) {
    let fixture = Fixture::start(cx);
    let single = wait_for_contributed_view(&fixture.window, "selection.single", cx);
    wait_for_api_condition(cx, |cx| single.read(cx).root_labels().len() == 4);
    focus(&single, fixture.native_window, cx);
    fixture.press("down shift-down", cx);
    fixture.press("secondary-a", cx);
    cx.read(|cx| assert_eq!(single.read(cx).selection().ids, ["b"]));
}

#[gpui::test]
fn a_selected_row_that_disappears_reports_none_until_it_is_back(cx: &mut TestAppContext) {
    let fixture = Fixture::start(cx);
    fixture.press("end up up", cx);
    wait_for_api_condition(cx, |cx| logged(cx).ends_with("0:b"));
    let before = cx.read(logged);
    fixture.run("selection.without-b", cx);
    wait_for_log(&format!("{before} 0:null"), cx);
    fixture.run("selection.with-b", cx);
    wait_for_log(&format!("{before} 0:null 0:b"), cx);
}

#[gpui::test]
fn a_slow_listener_gets_only_the_latest_selection(cx: &mut TestAppContext) {
    let fixture = Fixture::start(cx);
    fixture.run("selection.hold", cx);
    fixture.press("down", cx);
    wait_for_log("0:a", cx);
    fixture.press("down", cx);
    fixture.press("down", cx);
    fixture.press("down", cx);
    fixture.run("selection.release", cx);
    wait_for_log("0:a 0:dir", cx);
}

#[gpui::test]
fn each_window_reports_its_own_selection(cx: &mut TestAppContext) {
    let fixture = Fixture::start(cx);
    fixture.press("down", cx);
    wait_for_log("0:a", cx);
    let documents = cx.read(|cx| cx.global::<ApplicationDocuments>().0.clone());
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    let (second, second_native) = product_window(document, model, cx);
    let tree = loaded_tree(&second, cx);
    focus(&tree, second_native, cx);
    cx.simulate_keystrokes(second_native, "down");
    wait_for_log("0:a 1:a", cx);
    focus(&fixture.tree, fixture.native_window, cx);
    fixture.press("down", cx);
    wait_for_log("0:a 1:a 0:b", cx);
}

#[gpui::test]
fn an_embedded_tree_reports_its_selection(cx: &mut TestAppContext) {
    let fixture = Fixture::start(cx);
    fixture.run("selection.embed", cx);
    let embedded = embedded_tree(&fixture.window, cx);
    embedded.update(cx, |tree, cx| assert!(tree.select_item("b", cx)));
    wait_for_log("0:b", cx);
}

#[gpui::test]
fn a_member_key_tells_apart_two_trees_of_one_registration(cx: &mut TestAppContext) {
    let fixture = Fixture::start(cx);
    fixture.run("selection.twins", cx);
    embedded_tree(&fixture.window, cx);
    let trees = cx.read(|cx| {
        let tool = &fixture.window.read(cx).contributed_views["selection.tool"];
        tool.layout()
            .read(cx)
            .leaves()
            .into_iter()
            .filter_map(|leaf| match leaf {
                crate::app::view_layout::Leaf::Tree(tree) => Some(tree),
                _ => None,
            })
            .collect::<Vec<_>>()
    });
    let [left, right] = &trees[..] else {
        panic!("two trees");
    };
    wait_for_api_condition(cx, |cx| right.read(cx).root_labels().len() == 4);

    left.update(cx, |tree, cx| assert!(tree.select_item("b", cx)));
    wait_for_log("left:b", cx);
    fixture.run("selection.reveal-right", cx);
    wait_for_log("right:c", cx);
    cx.read(|cx| assert_eq!(left.read(cx).selected_item_id().as_deref(), Some("b")));

    fixture.run("selection.refresh-right", cx);
    settle(cx);
    fixture.run("selection.expect-right", cx);
}

#[gpui::test]
fn nothing_is_reported_once_disposed_or_unloaded(cx: &mut TestAppContext) {
    let fixture = Fixture::start(cx);
    fixture.press("down", cx);
    wait_for_log("0:a", cx);
    fixture.run("selection.stop-listening", cx);
    fixture.press("down", cx);
    // The command's round trip follows any report of the key press.
    fixture.run("selection.hold", cx);
    assert_eq!(cx.read(logged), "0:a");

    // The command loses its target, the view it disposes of.
    let dispose = dispatch_product_command(
        &fixture.window,
        fixture.native_window,
        "selection.dispose",
        cx,
    );
    assert_eq!(wait_for_command(dispose, cx), CommandOutcome::InvalidTarget);
    settle(cx);
    cx.read(|cx| assert_eq!(fixture.tree.read(cx).selected_item_id(), None));
    assert_eq!(cx.read(logged), "0:a");

    fixture.run("selection.embed", cx);
    let embedded = embedded_tree(&fixture.window, cx);
    embedded.update(cx, |tree, cx| assert!(tree.select_item("b", cx)));
    wait_for_log("0:a 0:b", cx);
    let (host, key) = (fixture.host.clone(), fixture.key);
    host.update(cx, |host, cx| host.unload(key, cx).unwrap());
    settle(cx);
    cx.read(|cx| assert_eq!(embedded.read(cx).selected_item_id(), None));
    assert_eq!(cx.read(logged), "0:a 0:b");
}
