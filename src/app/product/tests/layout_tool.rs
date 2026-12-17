//! Layout tool windows: an embedded tree, an editor with a placeholder, and
//! controls that run commands, which the package replaces per window.

use crate::test_support::settle;

use super::*;
use crate::app::layout_view::LayoutView;
use knot_protocol::ExtensionKey;

const SOURCE: &str = r#"
import { buffers, commands, settings, windows, workbench } from "knot";
const check = (condition, message) => { if (!condition) throw new Error(message); };
const rejected = async (operation, message) => {
  try { await operation(); } catch (error) {
    check(error instanceof TypeError, `${message}: ${error}`);
    return;
  }
  throw new Error(message);
};
const expectCode = async (operation, code) => {
  try { await operation(); } catch (error) { if (error.code === code) return; throw error; }
  throw new Error(`expected ${code}`);
};
const files = await workbench.registerView({
  id: "layout.files", title: "Files", embedded: true,
  content: { kind: "tree", provider: { getChildren: () => [{ id: "a", label: "Alpha", collapsibleState: "none" }] } },
});
const tool = await workbench.registerView({
  id: "layout.tool", title: "Layout", content: { kind: "layout" },
  placement: { location: "rightTop" },
});
await settings.set("editor.gutter", false, { view: "layout.tool" });
await settings.set("editor.rulers", [72], { view: "layout.tool" });
const plain = await workbench.registerView({
  id: "layout.plain", title: "Plain",
  content: { kind: "tree", provider: { getChildren: () => [] } },
  placement: { location: "bottomLeft" },
});
let message;
let clicks = [];
const layoutOf = (checked, placeholder) => ({ type: "column", children: [
  { type: "tree", key: "files", view: files },
  { type: "editor", key: "message", buffer: message, placeholder,
    frame: placeholder !== "Message",
    size: { pixels: 96 }, resize: "layout-message" },
  { type: "controls", items: [
    { type: "checkbox", label: "Amend", checked, command: "layout.click", arguments: "amend" },
    { type: "button", label: "Commit", primary: true, command: "layout.click", arguments: "commit" },
    { type: "button", label: "Off", disabled: true, command: "layout.click", arguments: "off" },
  ] },
] });
const button = { label: "Output", icon: "file", command: "layout.click", arguments: "output" };
await commands.register("layout.click", async (context) => {
  clicks.push(context.target.focusedView !== null ? context.arguments : "unfocused");
});
await commands.register("layout.expect-none", async () => {
  check(clicks.length === 0, `no click: ${JSON.stringify(clicks)}`);
});
await commands.register("layout.expect-amend-commit", async () => {
  check(JSON.stringify(clicks) === '["amend","commit"]', `clicks: ${JSON.stringify(clicks)}`);
});
await commands.register("layout.expect-amend-commit-output", async () => {
  check(JSON.stringify(clicks) === '["amend","commit","output"]', `clicks: ${JSON.stringify(clicks)}`);
});
let gate = null;
let slowCalls = 0;
const slow = (fail) => async () => {
  slowCalls++;
  await new Promise((resolve) => { gate = resolve; });
  if (fail) throw new Error("slow failure");
};
await commands.register("layout.slow", slow(false));
await commands.register("layout.slow-fail", slow(true));
await commands.register("layout.release", async () => { gate(); });
await commands.register("layout.expect-one-slow", async () => {
  check(slowCalls === 1, `slow calls: ${slowCalls}`);
  slowCalls = 0;
});
await commands.register("layout.show-slow", async () => {
  await tool.update({
    layout: { type: "column", children: [
      { type: "tree", key: "files", view: files },
      { type: "controls", items: [
        { type: "checkbox", label: "Amend", command: "layout.slow" },
        { type: "button", label: "Commit", command: "layout.slow" },
        { type: "button", label: "Fail", command: "layout.slow-fail" },
      ] },
    ] },
    toolbar: [
      { label: "Slow", icon: "file", command: "layout.slow" },
      { label: "Other", icon: "file", command: "layout.click", arguments: "other" },
    ],
  });
});
await commands.register("layout.show-toggled", async () => {
  await tool.update({ toolbar: [{ ...button, toggled: { view: "layout.plain" } }] });
});
await commands.register("layout.show-plain", async () => { await plain.show(); });
await commands.register("layout.hide-plain", async () => { await plain.hide(); });
await commands.register("layout.show", async () => {
  message = await buffers.create();
  await tool.update({ layout: layoutOf(false, "Message"), toolbar: [button] });
});
let logs = [];
await commands.register("layout.logs", async () => {
  logs = [await buffers.create({ readOnly: true }), await buffers.create({ readOnly: true })];
  await tool.update({ layout: { type: "column", children: [
    { type: "editor", key: "following", buffer: logs[0], follow: true },
    { type: "editor", key: "still", buffer: logs[1] },
  ] } });
});
await commands.register("layout.log", async () => {
  for (const log of logs) await log.setText("one\ntwo\nthree\n");
});
await commands.register("layout.relayout", async () => {
  await tool.update({ layout: layoutOf(true, "Changed") });
});
await commands.register("layout.show-pieces", async () => {
  await tool.update({
    layout: { type: "column", children: [
      { type: "tree", key: "files", view: files },
      { type: "controls", items: [
        { type: "label", text: [{ text: "Commit to " }, { text: "knot", fontWeight: 700, color: "text" }, { text: " on main" }] },
        { type: "button", label: "Switch", icon: "file", command: "layout.click", arguments: "switch" },
      ] },
    ] },
  });
});
await commands.register("layout.show-icons", async () => {
  await tool.update({
    layout: { type: "column", children: [
      { type: "tree", key: "files", view: files },
      { type: "controls", items: [
        { type: "label", text: "Commit to knot" },
        { type: "button", label: "One", icon: "file", command: "layout.click" },
        { type: "button", label: "Two", icon: "file", command: "layout.click" },
      ] },
    ] },
    toolbar: [
      { label: "Spacer", spacer: true, command: "layout.click" },
      { label: "One", icon: "file", command: "layout.click" },
      { label: "Two", icon: "file", command: "layout.click" },
    ],
  });
});
await commands.register("layout.show-link", async () => {
  await tool.update({
    layout: { type: "column", children: [
      { type: "tree", key: "files", view: files },
      { type: "controls", items: [
        { type: "label", text: [{ text: "repository-name", command: "layout.click", arguments: "link" }] },
      ] },
    ] },
  });
});
await commands.register("layout.show-selectable", async () => {
  await tool.update({
    layout: { type: "column", children: [
      { type: "tree", key: "files", view: files },
      { type: "controls", items: [
        { type: "label", text: "Commit 1a2b3c", selectable: true },
        { type: "icon", icon: "knot", size: 48 },
      ] },
    ] },
  });
});
await commands.register("layout.show-centered", async () => {
  await tool.update({
    layout: { type: "column", children: [
      { type: "tree", key: "files", view: files },
      { type: "controls", align: "center", items: [
        { type: "label", text: "Knot" },
        { type: "button", label: "Close", command: "layout.click", arguments: "close" },
      ] },
    ] },
  });
});
await commands.register("layout.show-choice-link", async () => {
  await tool.update({
    layout: { type: "column", children: [
      { type: "tree", key: "files", view: files },
      { type: "controls", items: [
        { type: "label", text: [{ text: "repository-name", command: "layout.choose", arguments: { from: "test" },
          options: [{ id: "knot", label: "knot" }, { id: "docs", label: "docs" }] }] },
      ] },
    ] },
  });
});
await commands.register("layout.expect-first", async () => {
  const [chosen] = clicks;
  check(clicks.length === 1 && chosen.choice === "knot" && chosen.from === "test", `clicks: ${JSON.stringify(clicks)}`);
});
await commands.register("layout.expect-link", async () => {
  check(JSON.stringify(clicks) === '["link"]', `clicks: ${JSON.stringify(clicks)}`);
});
await commands.register("layout.expect-switch", async () => {
  check(JSON.stringify(clicks) === '["switch"]', `clicks: ${JSON.stringify(clicks)}`);
});
await commands.register("layout.show-dropdown", async () => {
  await tool.update({ layout: { type: "column", children: [
    { type: "tree", key: "files", view: files },
    { type: "controls", items: [
      { type: "label", text: "Commit to knot" },
      { type: "dropdown", label: "Choose", icon: "file", command: "layout.choose", arguments: { from: "test" }, options: [
        { id: "knot", label: "knot", description: "main", detail: "/src/knot" },
        { id: "vendor", label: "vendor", description: "dev", selected: true },
        { id: "docs", label: "docs" },
      ] },
    ] },
  ] } });
});
await commands.register("layout.choose", async (context) => { clicks.push(context.arguments); });
await commands.register("layout.expect-docs", async () => {
  const [chosen] = clicks;
  check(clicks.length === 1 && chosen.choice === "docs" && chosen.from === "test", `clicks: ${JSON.stringify(clicks)}`);
});
// Controls and a toolbar button whose command needs an application key.
await commands.register("layout.gated", async () => { clicks.push("gated"); }, { when: ["layout.on"] });
await commands.register("layout.gate", () => workbench.setKeyContext("layout.on", true));
await commands.register("layout.show-gated", async () => {
  await tool.update({
    layout: { type: "column", children: [
      { type: "tree", key: "files", view: files },
      { type: "controls", items: [{ type: "button", label: "Go", command: "layout.gated" }] },
    ] },
    toolbar: [{ label: "Gated", icon: "file", command: "layout.gated" }],
  });
});
await commands.register("layout.expect-two-gated", async () => {
  check(JSON.stringify(clicks) === '["gated","gated"]', `clicks: ${JSON.stringify(clicks)}`);
});
await commands.register("layout.clear-toolbar", async () => {
  await tool.update({ toolbar: [] });
});
await commands.register("layout.show-here", async () => {
  message = await buffers.create();
  const [window] = await windows.list();
  await tool.update({ layout: layoutOf(false, "Here"), toolbar: [] }, { window: window.target });
});
await commands.register("layout.invalid", async () => {
  message = await buffers.create();
  await rejected(() => tool.update(), "no changes");
  await rejected(() => tool.update({ layout: { type: "row", children: [] } }), "no view");
  await rejected(() => tool.update({ layout: { type: "row", children: [{ type: "editor", buffer: {} }] } }), "foreign buffer");
  await rejected(() => tool.update({ toolbar: "x" }), "toolbar not a list");
  await rejected(() => tool.update({ layout: { type: "column", children: [
    { type: "tree", view: files }, { type: "controls", items: [{ type: "label", text: [{ fontWeight: 700 }] }] },
  ] } }), "label piece without text");
  await rejected(() => tool.update({ layout: { type: "column", children: [
    { type: "tree", view: files }, { type: "controls", items: [{ type: "checkbox", label: "x", icon: "file", command: "x" }] },
  ] } }), "checkbox with an icon");
  const dropdown = { type: "dropdown", label: "x", icon: "file", command: "x", options: [{ id: "a", label: "A" }] };
  await rejected(() => tool.update({ layout: { type: "column", children: [
    { type: "tree", view: files }, { type: "controls", items: [{ ...dropdown, arguments: "a" }] },
  ] } }), "dropdown arguments not an object");
  await rejected(() => tool.update({ layout: { type: "column", children: [
    { type: "tree", view: files }, { type: "controls", items: [{ ...dropdown, options: [{ label: "A" }] }] },
  ] } }), "dropdown option without id");
  await rejected(() => tool.update({ layout: { type: "column", children: [
    { type: "tree", view: files }, { type: "controls", items: [{ ...dropdown, primary: true }] },
  ] } }), "dropdown primary");
  await rejected(() => tool.update({ layout: { type: "column", children: [
    { type: "tree", view: files }, { type: "controls", align: "end", items: [] },
  ] } }), "controls aligned to the end");
  for (const [item, what] of [
    [{ type: "label", text: "x", selectable: "yes" }, "selectable not a boolean"],
    [{ type: "label", text: [{ text: "x", command: "x" }], selectable: true }, "selectable with a link"],
    [{ type: "icon", icon: "knot", size: 4 }, "icon too small"],
    [{ type: "icon", size: 16 }, "icon without an icon"],
    [{ type: "icon", icon: "knot", size: 16, label: "x" }, "unknown icon field"],
  ]) {
    await rejected(() => tool.update({ layout: { type: "column", children: [
      { type: "tree", view: files }, { type: "controls", items: [item] },
    ] } }), what);
  }
  await rejected(() => tool.update({ layout: { type: "column", children: [
    { type: "editor", buffer: message, resize: "x" },
  ] } }), "resize without pixels");
  await rejected(() => tool.update({ layout: { type: "row", children: [
    { type: "tree", view: plain },
  ] } }), "view not embedded");
  await rejected(() => workbench.registerView({
    id: "layout.bad", title: "Bad", content: { kind: "layout" }, embedded: true,
  }), "embedded layout");
  await expectCode(() => plain.update({ layout: layoutOf(false) }), "ContentKindMismatch");
});
"#;

fn load(
    host: &Entity<crate::app::extensions::host::ProductExtensionHost>,
    cx: &mut TestAppContext,
) -> ExtensionKey {
    let key = ExtensionKey::new(ExtensionId::new(971), ExtensionLifecycleId::new(1));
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
    key
}

fn window_with_layout_tool(cx: &mut TestAppContext) -> (Entity<KnotWindow>, gpui::AnyWindowHandle) {
    let documents = install_globals(cx);
    let host = cx.update(crate::app::extensions::host::install);
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    let (window, native_window) = product_window(document, model, cx);
    load(&host, cx);
    cx.refresh().unwrap();
    settle(cx);
    wait_for_api_condition(cx, |cx| {
        window
            .read(cx)
            .contributed_views
            .contains_key("layout.tool")
    });
    settle(cx);
    (window, native_window)
}

fn run(
    window: &Entity<KnotWindow>,
    native_window: gpui::AnyWindowHandle,
    name: &'static str,
    cx: &mut TestAppContext,
) {
    let execution = dispatch_product_command(window, native_window, name, cx);
    assert_eq!(
        wait_for_command(execution, cx),
        CommandOutcome::Completed,
        "{name}"
    );
    settle(cx);
}

fn tool(window: &Entity<KnotWindow>, cx: &TestAppContext) -> Entity<LayoutView> {
    cx.read(|cx| {
        window.read(cx).contributed_views["layout.tool"]
            .layout()
            .clone()
    })
}

/// The ids of the views of the tool window's layout.
fn leaf_ids(window: &Entity<KnotWindow>, cx: &TestAppContext) -> Vec<gpui::EntityId> {
    let view = tool(window, cx);
    cx.read(|cx| {
        view.read(cx)
            .leaves()
            .iter()
            .map(crate::app::view_layout::Leaf::entity_id)
            .collect()
    })
}

fn shows_gutter(window: &Entity<KnotWindow>, cx: &TestAppContext) -> bool {
    let view = tool(window, cx);
    cx.read(|cx| {
        view.read(cx).leaves()[1]
            .editor()
            .unwrap()
            .read(cx)
            .shows_gutter(cx)
    })
}

fn framed(window: &Entity<KnotWindow>, cx: &TestAppContext) -> bool {
    let view = tool(window, cx);
    cx.read(|cx| {
        view.read(cx).leaves()[1]
            .editor()
            .unwrap()
            .read(cx)
            .is_framed()
    })
}

fn ruler_columns(window: &Entity<KnotWindow>, cx: &TestAppContext) -> Vec<usize> {
    let view = tool(window, cx);
    cx.read(|cx| {
        let leaves = view.read(cx).leaves();
        let editor = leaves[1].editor().unwrap().read(cx);
        editor.ruler_columns(cx)
    })
}

fn placeholder(window: &Entity<KnotWindow>, cx: &TestAppContext) -> Option<String> {
    let view = tool(window, cx);
    cx.read(|cx| {
        let leaves = view.read(cx).leaves();
        leaves[1]
            .editor()
            .unwrap()
            .read(cx)
            .placeholder()
            .map(str::to_owned)
    })
}

#[gpui::test]
fn a_layout_tool_window_is_empty_until_updated_and_then_hosts_its_views(cx: &mut TestAppContext) {
    let (window, native_window) = window_with_layout_tool(cx);
    assert!(leaf_ids(&window, cx).is_empty());

    run(&window, native_window, "layout.show", cx);
    assert_eq!(leaf_ids(&window, cx).len(), 3);
    assert_eq!(placeholder(&window, cx).as_deref(), Some("Message"));
    assert!(!shows_gutter(&window, cx));
    assert!(!framed(&window, cx));
    assert_eq!(ruler_columns(&window, cx), [72]);
    let view = tool(&window, cx);
    cx.read(|cx| {
        let view = view.read(cx);
        assert_eq!(view.toolbar().len(), 1);
        // The embedded tree is bound to its definition in this window.
        let hosted = view.hosted_views();
        assert_eq!(hosted.len(), 1);
        assert_eq!(hosted[0].kind(cx), "layout.files");
    });
}

#[gpui::test]
fn an_update_keeps_the_views_of_keyed_members_and_changes_the_rest(cx: &mut TestAppContext) {
    let (window, native_window) = window_with_layout_tool(cx);
    run(&window, native_window, "layout.show", cx);
    let before = leaf_ids(&window, cx);
    run(&window, native_window, "layout.relayout", cx);
    assert_eq!(leaf_ids(&window, cx), before);
    assert_eq!(placeholder(&window, cx).as_deref(), Some("Changed"));
    assert!(!shows_gutter(&window, cx));
    assert!(framed(&window, cx));
    assert_eq!(ruler_columns(&window, cx), [72]);
    // A toolbar left out of an update stays; `[]` removes it.
    let view = tool(&window, cx);
    cx.read(|cx| assert_eq!(view.read(cx).toolbar().len(), 1));
    run(&window, native_window, "layout.clear-toolbar", cx);
    cx.read(|cx| assert!(view.read(cx).toolbar().is_empty()));
}

#[gpui::test]
fn controls_and_toolbar_buttons_ignore_clicks_while_their_commands_condition_is_false(
    cx: &mut TestAppContext,
) {
    use super::composite::click_toolbar_button;

    let (window, native_window) = window_with_layout_tool(cx);
    run(&window, native_window, "layout.show-gated", cx);
    click_toolbar_button(native_window, "control-0", cx);
    click_toolbar_button(native_window, "layout-toolbar-0", cx);
    run(&window, native_window, "layout.expect-none", cx);

    run(&window, native_window, "layout.gate", cx);
    click_toolbar_button(native_window, "control-0", cx);
    click_toolbar_button(native_window, "layout-toolbar-0", cx);
    run(&window, native_window, "layout.expect-two-gated", cx);
}

#[gpui::test]
fn controls_and_toolbar_buttons_run_their_commands_with_the_tool_window_as_target(
    cx: &mut TestAppContext,
) {
    use super::composite::click_toolbar_button;

    let (window, native_window) = window_with_layout_tool(cx);
    run(&window, native_window, "layout.show", cx);
    // A disabled button does nothing.
    click_toolbar_button(native_window, "control-2", cx);
    run(&window, native_window, "layout.expect-none", cx);
    click_toolbar_button(native_window, "control-0", cx);
    click_toolbar_button(native_window, "control-1", cx);
    click_toolbar_button(native_window, "layout-toolbar-0", cx);
    run(
        &window,
        native_window,
        "layout.expect-amend-commit-output",
        cx,
    );
}

#[gpui::test]
fn a_label_joins_its_pieces_and_an_icon_button_runs_its_command(cx: &mut TestAppContext) {
    use super::composite::click_toolbar_button;

    let (window, native_window) = window_with_layout_tool(cx);
    run(&window, native_window, "layout.show-pieces", cx);
    let view = tool(&window, cx);
    cx.read(|cx| {
        let view = view.read(cx);
        assert_eq!(view.control_labels(cx), ["Commit to knot on main"]);
        assert_eq!(view.control_buttons(cx), [("Switch".to_owned(), false)]);
    });
    click_toolbar_button(native_window, "control-1", cx);
    run(&window, native_window, "layout.expect-switch", cx);
}

#[gpui::test]
fn clicking_a_label_piece_with_a_command_runs_it(cx: &mut TestAppContext) {
    let (window, native_window) = window_with_layout_tool(cx);
    run(&window, native_window, "layout.show-link", cx);
    cx.refresh().unwrap();
    let mut visual = gpui::VisualTestContext::from_window(native_window, cx);
    let link = visual.debug_bounds("control-0").unwrap().center();
    visual.simulate_mouse_move(link, None, gpui::Modifiers::default());
    visual.simulate_mouse_down(link, gpui::MouseButton::Left, gpui::Modifiers::default());
    cx.refresh().unwrap();
    let mut visual = gpui::VisualTestContext::from_window(native_window, cx);
    visual.simulate_mouse_up(link, gpui::MouseButton::Left, gpui::Modifiers::default());
    settle(cx);
    run(&window, native_window, "layout.expect-link", cx);
}

/// Press the left button at `position` as the `count`th click of a series.
fn mouse_down(
    native_window: gpui::AnyWindowHandle,
    position: gpui::Point<gpui::Pixels>,
    count: usize,
    cx: &mut TestAppContext,
) {
    cx.refresh().unwrap();
    let mut visual = gpui::VisualTestContext::from_window(native_window, cx);
    visual.simulate_mouse_move(position, None, gpui::Modifiers::default());
    visual.simulate_event(gpui::MouseDownEvent {
        position,
        modifiers: gpui::Modifiers::default(),
        button: gpui::MouseButton::Left,
        click_count: count,
        first_mouse: false,
    });
}

fn mouse_up(
    native_window: gpui::AnyWindowHandle,
    position: gpui::Point<gpui::Pixels>,
    cx: &mut TestAppContext,
) {
    cx.refresh().unwrap();
    let mut visual = gpui::VisualTestContext::from_window(native_window, cx);
    visual.simulate_mouse_up(
        position,
        gpui::MouseButton::Left,
        gpui::Modifiers::default(),
    );
    settle(cx);
}

fn clipboard(cx: &TestAppContext) -> Option<String> {
    cx.read(|cx| cx.read_from_clipboard().and_then(|item| item.text()))
}

#[gpui::test]
fn a_centered_row_gathers_its_label_and_button_at_its_center(cx: &mut TestAppContext) {
    let (window, native_window) = window_with_layout_tool(cx);
    run(&window, native_window, "layout.show-centered", cx);
    cx.refresh().unwrap();
    let mut visual = gpui::VisualTestContext::from_window(native_window, cx);
    let label = visual.debug_bounds("control-0").unwrap();
    let button = visual.debug_bounds("control-1").unwrap();
    let row = visual.debug_bounds("controls").unwrap();
    let (left, right) = (label.left() - row.left(), row.right() - button.right());
    assert!((left - right).abs() <= gpui::px(1.), "{left:?} {right:?}");
    // The button stays beside the label rather than at the row's end.
    assert!(
        button.left() - label.right() < gpui::px(20.),
        "{label:?} {button:?}"
    );
}

#[gpui::test]
fn a_selectable_label_selects_by_drag_and_double_click_and_copy_copies_it(cx: &mut TestAppContext) {
    let (window, native_window) = window_with_layout_tool(cx);
    cx.update(crate::app::commands::keymaps::install);
    run(&window, native_window, "layout.show-selectable", cx);
    // Focus events reach an active window only.
    cx.update_window(native_window, |_, window, _| window.activate_window())
        .unwrap();
    cx.refresh().unwrap();
    let mut visual = gpui::VisualTestContext::from_window(native_window, cx);
    let label = visual.debug_bounds("control-0").unwrap();
    let icon = visual.debug_bounds("control-1").unwrap();
    assert_eq!(icon.size, gpui::size(gpui::px(48.), gpui::px(48.)));
    let (left, right) = (
        gpui::point(label.left() + gpui::px(0.5), label.center().y),
        gpui::point(label.right() - gpui::px(0.5), label.center().y),
    );

    // A drag across the label selects it all, and the row takes focus.
    mouse_down(native_window, left, 1, cx);
    let mut visual = gpui::VisualTestContext::from_window(native_window, cx);
    visual.simulate_mouse_move(
        right,
        Some(gpui::MouseButton::Left),
        gpui::Modifiers::default(),
    );
    mouse_up(native_window, right, cx);
    cx.refresh().unwrap();
    assert_eq!(focused_stop(&window, cx), "control-0");
    press(&window, native_window, "secondary-c", cx);
    assert_eq!(clipboard(cx).as_deref(), Some("Commit 1a2b3c"));

    // A double click selects the word under it.
    mouse_down(native_window, left, 1, cx);
    mouse_up(native_window, left, cx);
    mouse_down(native_window, left, 2, cx);
    mouse_up(native_window, left, cx);
    press(&window, native_window, "secondary-c", cx);
    assert_eq!(clipboard(cx).as_deref(), Some("Commit"));

    // A click leaves nothing selected, so Copy is not the label's.
    mouse_down(native_window, right, 1, cx);
    mouse_up(native_window, right, cx);
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("kept".to_owned()));
    press(&window, native_window, "secondary-c", cx);
    assert_eq!(clipboard(cx).as_deref(), Some("kept"));
}

#[gpui::test]
fn a_label_piece_with_options_lists_them_like_a_dropdown(cx: &mut TestAppContext) {
    let (window, native_window) = window_with_layout_tool(cx);
    run(&window, native_window, "layout.show-choice-link", cx);
    cx.refresh().unwrap();
    let mut visual = gpui::VisualTestContext::from_window(native_window, cx);
    let link = visual.debug_bounds("control-0").unwrap().center();
    visual.simulate_mouse_move(link, None, gpui::Modifiers::default());
    visual.simulate_mouse_down(link, gpui::MouseButton::Left, gpui::Modifiers::default());
    cx.refresh().unwrap();
    let mut visual = gpui::VisualTestContext::from_window(native_window, cx);
    visual.simulate_mouse_up(link, gpui::MouseButton::Left, gpui::Modifiers::default());
    settle(cx);
    assert_eq!(
        dropdown_rows(&window, cx).map(|(rows, _)| rows),
        Some(vec!["knot".into(), "docs".into()])
    );
    press(&window, native_window, "enter", cx);
    settle(cx);
    run(&window, native_window, "layout.expect-first", cx);
}

#[gpui::test]
fn a_controls_rows_icon_buttons_are_spaced_as_a_toolbars(cx: &mut TestAppContext) {
    let (window, native_window) = window_with_layout_tool(cx);
    run(&window, native_window, "layout.show-icons", cx);
    cx.refresh().unwrap();
    let mut visual = gpui::VisualTestContext::from_window(native_window, cx);
    let mut bounds = |selector| visual.debug_bounds(selector).unwrap();
    let (tool_one, tool_two) = (bounds("layout-toolbar-1"), bounds("layout-toolbar-2"));
    let (row_one, row_two) = (bounds("control-1"), bounds("control-2"));
    let hide = cx.read(|cx| {
        let workbench = window.read(cx).workbench.read(cx);
        let tool = workbench.tool_by_stable_id("layout.tool").unwrap();
        workbench.area_panes(crate::app::workbench::Area::Tool(tool))[0]
    });
    let mut visual = gpui::VisualTestContext::from_window(native_window, cx);
    let hide = visual
        .debug_bounds(Box::leak(
            format!("hide-pane-{}", hide.value()).into_boxed_str(),
        ))
        .unwrap();
    assert_eq!(
        tool_two.left() - tool_one.right(),
        row_two.left() - row_one.right()
    );
    assert_eq!(tool_one.size, row_one.size);
    // The header's last button and the row's end at the same edge.
    assert_eq!(hide.right(), row_two.right());
}

/// The rows of the open dropdown and the selected one.
fn dropdown_rows(
    window: &Entity<KnotWindow>,
    cx: &TestAppContext,
) -> Option<(Vec<String>, Option<String>)> {
    cx.read(|cx| {
        let list = window.read(cx).list_dropdown.as_ref()?.list.innermost();
        let names = (0..list.visible().len())
            .map(|index| list.entry(index).unwrap().name().to_owned())
            .collect();
        let selected = list.selected_entry().map(|entry| entry.name().to_owned());
        Some((names, selected))
    })
}

fn press(
    window: &Entity<KnotWindow>,
    native_window: gpui::AnyWindowHandle,
    keys: &str,
    cx: &mut TestAppContext,
) {
    cx.refresh().unwrap();
    cx.simulate_keystrokes(native_window, keys);
    crate::app::product::driver::settle_window(window, cx);
}

#[gpui::test]
fn a_dropdown_lists_its_options_under_it_filters_them_and_runs_its_command_with_the_choice(
    cx: &mut TestAppContext,
) {
    use super::composite::click_toolbar_button;

    let (window, native_window) = window_with_layout_tool(cx);
    run(&window, native_window, "layout.show-dropdown", cx);
    cx.refresh().unwrap();
    let button = gpui::VisualTestContext::from_window(native_window, cx)
        .debug_bounds("control-1")
        .unwrap();
    click_toolbar_button(native_window, "control-1", cx);
    settle(cx);
    assert_eq!(
        dropdown_rows(&window, cx),
        Some((
            vec!["knot".into(), "vendor".into(), "docs".into()],
            Some("vendor".into())
        ))
    );
    assert_eq!(
        cx.read(|cx| window.read(cx).focus),
        crate::app::product::Focus::Popup
    );
    // With no room below, the list rises from the button's top right.
    cx.refresh().unwrap();
    let card = gpui::VisualTestContext::from_window(native_window, cx)
        .debug_bounds("breadcrumb-dropdown-0")
        .unwrap();
    assert!(card.bottom() <= button.top(), "{card:?} {button:?}");
    assert!(card.right() <= button.right());

    // Escape closes it, and nothing runs.
    press(&window, native_window, "escape", cx);
    assert_eq!(dropdown_rows(&window, cx), None);
    assert_ne!(
        cx.read(|cx| window.read(cx).focus),
        crate::app::product::Focus::Popup
    );

    click_toolbar_button(native_window, "control-1", cx);
    settle(cx);
    press(&window, native_window, "d o c", cx);
    assert_eq!(
        dropdown_rows(&window, cx),
        Some((vec!["docs".into()], Some("docs".into())))
    );
    press(&window, native_window, "enter", cx);
    assert_eq!(dropdown_rows(&window, cx), None);
    assert_ne!(
        cx.read(|cx| window.read(cx).focus),
        crate::app::product::Focus::Popup
    );
    settle(cx);
    run(&window, native_window, "layout.expect-docs", cx);
}

#[gpui::test]
fn a_started_control_runs_until_its_command_completes_and_the_others_wait(cx: &mut TestAppContext) {
    use super::composite::click_toolbar_button;

    let (window, native_window) = window_with_layout_tool(cx);
    run(&window, native_window, "layout.show-slow", cx);
    let view = tool(&window, cx);
    let running = |cx: &mut TestAppContext| cx.read(|cx| view.read(cx).running_for_test(cx));

    // A button runs until its command finishes; clicks on the others and on
    // itself start nothing.
    click_toolbar_button(native_window, "control-1", cx);
    wait_for_api_condition(cx, |cx| view.read(cx).running_for_test(cx).1 == [Some(1)]);
    click_toolbar_button(native_window, "control-0", cx);
    click_toolbar_button(native_window, "control-1", cx);
    run(&window, native_window, "layout.expect-one-slow", cx);
    // The running button shows a spinner beside its label.
    cx.refresh().unwrap();
    let spinner = |cx: &mut TestAppContext| {
        gpui::VisualTestContext::from_window(native_window, cx)
            .debug_bounds("control-spinner-1")
            .is_some()
    };
    assert!(spinner(cx));
    run(&window, native_window, "layout.release", cx);
    wait_for_api_condition(cx, |cx| view.read(cx).running_for_test(cx).1 == [None]);
    cx.refresh().unwrap();
    assert!(!spinner(cx));

    // A checkbox is a control like the buttons.
    click_toolbar_button(native_window, "control-0", cx);
    wait_for_api_condition(cx, |cx| view.read(cx).running_for_test(cx).1 == [Some(0)]);
    run(&window, native_window, "layout.release", cx);
    wait_for_api_condition(cx, |cx| view.read(cx).running_for_test(cx).1 == [None]);

    // A failing command ends the state too.
    click_toolbar_button(native_window, "control-2", cx);
    wait_for_api_condition(cx, |cx| view.read(cx).running_for_test(cx).1 == [Some(2)]);
    run(&window, native_window, "layout.release", cx);
    wait_for_api_condition(cx, |cx| view.read(cx).running_for_test(cx).1 == [None]);

    // The toolbar is an owner of its own.
    click_toolbar_button(native_window, "layout-toolbar-0", cx);
    wait_for_api_condition(cx, |cx| view.read(cx).running_for_test(cx).0 == Some(0));
    assert_eq!(running(cx).1, [None]);
    click_toolbar_button(native_window, "layout-toolbar-1", cx);
    run(&window, native_window, "layout.expect-none", cx);
    run(&window, native_window, "layout.release", cx);
    wait_for_api_condition(cx, |cx| view.read(cx).running_for_test(cx).0.is_none());
}

#[gpui::test]
fn an_update_without_a_window_is_retained_for_windows_created_later(cx: &mut TestAppContext) {
    let (window, native_window) = window_with_layout_tool(cx);
    run(&window, native_window, "layout.show-here", cx);
    assert_eq!(placeholder(&window, cx).as_deref(), Some("Here"));
    run(&window, native_window, "layout.show", cx);

    let documents = cx.read(|cx| {
        cx.global::<crate::app::documents::ApplicationDocuments>()
            .0
            .clone()
    });
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    let (second, _) = product_window(document, model, cx);
    wait_for_api_condition(cx, |cx| {
        second
            .read(cx)
            .contributed_views
            .contains_key("layout.tool")
    });
    settle(cx);
    assert_eq!(leaf_ids(&second, cx).len(), 3);
    assert_eq!(placeholder(&second, cx).as_deref(), Some("Message"));
}

#[gpui::test]
fn an_update_to_one_window_is_not_retained_for_others(cx: &mut TestAppContext) {
    let (window, native_window) = window_with_layout_tool(cx);
    run(&window, native_window, "layout.show-here", cx);

    let documents = cx.read(|cx| {
        cx.global::<crate::app::documents::ApplicationDocuments>()
            .0
            .clone()
    });
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    let (second, _) = product_window(document, model, cx);
    wait_for_api_condition(cx, |cx| {
        second
            .read(cx)
            .contributed_views
            .contains_key("layout.tool")
    });
    settle(cx);
    assert!(leaf_ids(&second, cx).is_empty());
    assert_eq!(leaf_ids(&window, cx).len(), 3);
}

#[gpui::test]
fn invalid_updates_and_registrations_are_rejected(cx: &mut TestAppContext) {
    let (window, native_window) = window_with_layout_tool(cx);
    run(&window, native_window, "layout.invalid", cx);
    assert!(leaf_ids(&window, cx).is_empty());
}

#[gpui::test]
fn dragging_a_resizable_members_handle_sets_and_remembers_its_height(cx: &mut TestAppContext) {
    let (window, native_window) = window_with_layout_tool(cx);
    run(&window, native_window, "layout.show", cx);
    window.update(cx, |window, cx| window.toggle_tool("layout.tool", cx));
    settle(cx);
    let mut visual = VisualTestContext::from_window(native_window, cx);
    settle(&mut visual);
    let view = tool(&window, cx);
    let height = |visual: &VisualTestContext| {
        let editor = visual.read(|cx| {
            view.read(cx).leaves()[1]
                .editor()
                .unwrap()
                .read(cx)
                .interaction_bounds()
        });
        f32::from(editor.size.height)
    };
    let before = height(&visual);
    let handle = visual
        .debug_bounds("layout-resize-layout-message")
        .expect("a handle on the member's top edge")
        .center();
    visual.simulate_mouse_down(handle, MouseButton::Left, Modifiers::default());
    visual.simulate_mouse_move(handle, MouseButton::Left, Modifiers::default());
    for step in [20., 40.] {
        visual.simulate_mouse_move(
            handle - point(gpui::px(0.), gpui::px(step)),
            MouseButton::Left,
            Modifiers::default(),
        );
    }
    visual.simulate_mouse_up(
        handle - point(gpui::px(0.), gpui::px(40.)),
        MouseButton::Left,
        Modifiers::default(),
    );
    settle(&mut visual);
    let remembered = visual.read(|cx| crate::app::layout_sizes::remembered("layout-message", cx));
    assert!(
        remembered.is_some_and(|size| size >= 116.),
        "{remembered:?}"
    );
    let after = height(&visual);
    assert!(after >= before + 20., "{before} -> {after}");
}

#[gpui::test]
fn the_toolbar_of_a_layout_tool_window_sits_in_its_dock_header(cx: &mut TestAppContext) {
    let (window, native_window) = window_with_layout_tool(cx);
    run(&window, native_window, "layout.show", cx);
    cx.refresh().unwrap();
    let mut visual = gpui::VisualTestContext::from_window(native_window, cx);
    let button = visual.debug_bounds("layout-toolbar-0").unwrap();
    let in_header = (0..64u64).any(|pane| {
        let selector: &'static str = Box::leak(format!("tab-bar-{pane}").into_boxed_str());
        visual
            .debug_bounds(selector)
            .is_some_and(|header| header.contains(&button.center()))
    });
    assert!(in_header);
}

#[gpui::test]
fn a_toolbar_button_toggled_by_a_view_follows_whether_it_is_shown(cx: &mut TestAppContext) {
    let (window, native_window) = window_with_layout_tool(cx);
    run(&window, native_window, "layout.show-toggled", cx);
    let pressed = |cx: &TestAppContext| {
        let layout = tool(&window, cx);
        cx.read(|cx| {
            let toggled = layout.read(cx).toolbar()[0].toggled.clone();
            let shown = window.read(cx).shown_tools(cx);
            toggled.pressed(&shown)
        })
    };
    run(&window, native_window, "layout.hide-plain", cx);
    assert!(!pressed(cx));
    run(&window, native_window, "layout.show-plain", cx);
    assert!(pressed(cx));
}

#[gpui::test]
fn a_following_editor_shows_the_end_after_each_replacement_and_others_keep_their_place(
    cx: &mut TestAppContext,
) {
    let (window, native_window) = window_with_layout_tool(cx);
    run(&window, native_window, "layout.logs", cx);
    run(&window, native_window, "layout.log", cx);
    let view = tool(&window, cx);
    let carets = cx.read(|cx| {
        view.read(cx)
            .leaves()
            .iter()
            .map(|leaf| {
                leaf.editor()
                    .unwrap()
                    .read(cx)
                    .editor()
                    .read(cx)
                    .view_state(cx)
                    .caret
            })
            .collect::<Vec<_>>()
    });
    assert_eq!(carets, [14, 0]);
}

/// What has focus in the window: an editor, a tree, or the index of the
/// focused control.
fn focused_stop(window: &Entity<KnotWindow>, cx: &TestAppContext) -> String {
    use crate::app::workbench::{CommandView, ExtensionView};
    cx.read(
        |cx| match window.read(cx).focused_command_view(cx).unwrap() {
            CommandView::Editor(_) => "editor".to_owned(),
            CommandView::Extension(ExtensionView::Tree(_)) => "tree".to_owned(),
            CommandView::Controls(view) => format!("control-{}", view.read(cx).selected()),
            _ => "other".to_owned(),
        },
    )
}

/// The ids of the rows of controls of the tool window's layout.
fn controls_ids(window: &Entity<KnotWindow>, cx: &TestAppContext) -> Vec<gpui::EntityId> {
    let view = tool(window, cx);
    cx.read(|cx| {
        view.read(cx)
            .leaves()
            .iter()
            .filter(|leaf| matches!(leaf, crate::app::view_layout::Leaf::Controls(_)))
            .map(crate::app::view_layout::Leaf::entity_id)
            .collect()
    })
}

#[gpui::test]
fn tab_reaches_the_checkbox_and_button_past_the_text_field_and_focus_survives_an_update(
    cx: &mut TestAppContext,
) {
    let (window, native_window) = window_with_layout_tool(cx);
    cx.update(crate::app::commands::keymaps::install);
    run(&window, native_window, "layout.show", cx);
    // The message editor draws as a text field from here on.
    run(&window, native_window, "layout.relayout", cx);
    window.update(cx, |window, cx| {
        window.focus_contributed_view("layout.tool", Some("message"), cx);
    });
    settle(cx);
    assert_eq!(focused_stop(&window, cx), "editor");

    // The disabled button is no stop, so Tab wraps to the tree.
    press(&window, native_window, "tab", cx);
    assert_eq!(focused_stop(&window, cx), "control-0");
    press(&window, native_window, "tab", cx);
    assert_eq!(focused_stop(&window, cx), "control-1");
    press(&window, native_window, "tab", cx);
    assert_eq!(focused_stop(&window, cx), "tree");
    press(&window, native_window, "shift-tab", cx);
    assert_eq!(focused_stop(&window, cx), "control-1");

    // A new layout keeps the focused control of the same position.
    let controls = controls_ids(&window, cx);
    run(&window, native_window, "layout.relayout", cx);
    assert_eq!(controls_ids(&window, cx), controls);
    assert_eq!(focused_stop(&window, cx), "control-1");

    press(&window, native_window, "shift-tab space", cx);
    press(&window, native_window, "tab enter", cx);
    run(&window, native_window, "layout.expect-amend-commit", cx);
}
