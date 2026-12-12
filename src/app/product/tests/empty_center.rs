//! The layout view a package registers for the empty center: one per window,
//! no tool window, updates to every window or one, its lifecycle, and its
//! focus, keys, and clicks while the center is empty.

use crate::test_support::settle;

use super::*;
use crate::app::editor::EditorView;
use crate::app::layout_view::LayoutView;
use gpui::{Modifiers, VisualTestContext};
use knot_protocol::ExtensionKey;

const SOURCE: &str = r#"
import { buffers, commands, windows, workbench } from "knot";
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
let start = await workbench.registerView({
  id: "center.start", title: "Start", content: { kind: "layout" },
  placement: { location: "emptyCenter" },
});
const column = async (count) => {
  const children = [];
  for (let i = 0; i < count; i++) {
    children.push({ type: "editor", key: `e${i}`, buffer: await buffers.create({ readOnly: true }) });
  }
  return { type: "column", children };
};
await commands.register("center.show", async () => {
  await start.update({ layout: await column(2) });
});
await commands.register("center.show-here", async () => {
  const [window] = await windows.list();
  await start.update({ layout: await column(1) }, { window: window.target });
});
await commands.register("center.hit", async ({ editor, arguments: args }) => {
  await workbench.writeClipboardText(JSON.stringify({ args, editor: editor !== null }));
});
await commands.register("center.lines", async () => {
  const buffer = await buffers.create({ readOnly: true });
  await buffer.setText("start\n  one\n  two\n", {
    lineActions: [null, { name: "center.hit", arguments: { id: 1 } }, "center.hit"],
  });
  await start.update({
    layout: { type: "column", children: [{ type: "editor", key: "lines", buffer, gutter: false }] },
  });
});
const fitColumn = async (dividers) => {
  const editor = async (key, text) => {
    const buffer = await buffers.create({ readOnly: true });
    await buffer.setText(text);
    return { type: "editor", key, buffer, gutter: false, size: "fit" };
  };
  await start.update({
    layout: {
      type: "column", maxWidth: 400, ...dividers,
      children: [await editor("a", "one\ntwo\nthree"), await editor("b", "four\nfive")],
    },
  });
};
await commands.register("center.fit-group", async () => {
  const buffer = await buffers.create({ readOnly: true });
  await start.update({
    layout: {
      type: "column",
      children: [
        { type: "editor", key: "above", buffer: await buffers.create({ readOnly: true }) },
        {
          type: "column", key: "group", size: "fit", dividers: false,
          children: [
            { type: "controls", items: [{ type: "label", text: "Header" }] },
            { type: "editor", key: "field", buffer, size: { pixels: 60 }, frame: true },
            { type: "controls", items: [{ type: "button", label: "Go", command: "center.hit" }] },
          ],
        },
      ],
    },
  });
});
await commands.register("center.fit", () => fitColumn({}));
await commands.register("center.fit-flush", () => fitColumn({ dividers: false }));
const embeddedTree = (id, rows) => workbench.registerView({
  id, title: id, embedded: true,
  content: { kind: "tree", provider: { getChildren: (parentId) => (parentId === null ? rows : []) } },
});
const row = (id, extra = {}) => ({ id, label: id, collapsibleState: "none", ...extra });
await commands.register("center.trees", async () => {
  const one = await embeddedTree("center.one", [row("title", { selectable: false }), row("a"), row("b")]);
  const empty = await embeddedTree("center.empty", []);
  const two = await embeddedTree("center.two", [row("c")]);
  const three = await embeddedTree("center.three", [row("d")]);
  const buffer = await buffers.create({ readOnly: true });
  await start.update({
    layout: {
      type: "column", navigation: "continuous",
      children: [
        { type: "tree", view: one },
        { type: "editor", buffer },
        { type: "tree", view: empty },
        { type: "tree", view: two },
        { type: "tree", view: three },
      ],
    },
  });
});
await commands.register("center.spacer", async () => {
  const tree = await embeddedTree("center.spaced", [row("a"), row("b")]);
  await start.update({
    layout: {
      type: "column", dividers: false, navigation: "continuous",
      children: [
        { type: "spacer", size: { pixels: 50 } },
        { type: "tree", view: tree, size: "fit" },
        { type: "spacer", size: { pixels: 30 } },
      ],
    },
  });
});
await commands.register("center.tall", async () => {
  const rows = (prefix) => Array.from({ length: 30 }, (_, i) => row(`${prefix}${i}`));
  const first = await embeddedTree("center.tall-one", rows("a"));
  const second = await embeddedTree("center.tall-two", rows("b"));
  await start.update({
    layout: {
      type: "column", navigation: "continuous", dividers: false,
      children: [
        { type: "tree", key: "first", view: first, size: "fit", limit: 30 },
        { type: "tree", key: "second", view: second, size: "fit", limit: 30 },
      ],
    },
  });
});
await commands.register("center.styled", async () => {
  const tags = await embeddedTree("center.tags", [
    row("a", { label: [{ text: "fix " }, { text: "bug", fontWeight: 700, color: "text.accent", underline: true }] }),
  ]);
  await start.update({
    layout: {
      type: "column", dividers: false,
      children: [
        { type: "controls", items: [
          { type: "label", text: "Knot", size: 3, fontWeight: 300, color: "text" },
          { type: "label", text: "An editor", color: "text.muted", fontStyle: "italic" },
        ] },
        { type: "tree", view: tags },
      ],
    },
  });
  for (const [label, what] of [[{ type: "label", text: "T", size: 5 }, "label size"], [{ type: "label", text: "T", fontWeight: 1 }, "label weight"], [{ type: "label", text: "T", tint: "x" }, "unknown label field"]]) {
    await rejected(() => start.update({ layout: { type: "column", children: [{ type: "tree", view: tags }, { type: "controls", items: [label] }] } }), what);
  }
});
await commands.register("center.present", async () => {
  await start.show();
  await start.focus();
  await start.toggle();
  await start.hide();
  await start.setBadge("info");
});
await commands.register("center.invalid", async () => {
  await expectCode(() => workbench.registerView({
    id: "center.second", title: "Second", content: { kind: "layout" },
    placement: { location: "emptyCenter" },
  }), "EmptyCenterInUse");
  await rejected(() => workbench.registerView({
    id: "center.tree", title: "Tree", placement: { location: "emptyCenter" },
    content: { kind: "tree", provider: { getChildren: () => [] } },
  }), "tree content");
  await rejected(() => workbench.registerView({
    id: "center.ordered", title: "Ordered", content: { kind: "layout" },
    placement: { location: "emptyCenter", order: 1 },
  }), "order");
  const buffer = await buffers.create({ readOnly: true });
  await rejected(() => start.update({
    layout: { type: "row", children: [{ type: "editor", buffer, size: "fit" }] },
  }), "fit in a row");
  await rejected(() => start.update({
    layout: { type: "column", children: [{ type: "editor", buffer, maxWidth: 300 }] },
  }), "maxWidth on an editor");
  await rejected(() => start.update({
    layout: { type: "column", maxWidth: -1, children: [{ type: "editor", buffer }] },
  }), "negative maxWidth");
  await rejected(() => start.update({
    layout: { type: "column", children: [{ type: "editor", buffer, dividers: false }] },
  }), "dividers on an editor");
  await rejected(() => start.update({
    layout: { type: "row", navigation: "continuous", children: [{ type: "editor", buffer }] },
  }), "navigation on a row");
  for (const [spacer, what] of [
    [{ type: "spacer", key: "s" }, "a spacer with a key"],
    [{ type: "spacer", focused: true }, "a focused spacer"],
    [{ type: "spacer", size: "fit" }, "a fit spacer"],
    [{ type: "spacer", size: { pixels: -1 } }, "a negative spacer"],
  ]) {
    await rejected(() => start.update({ layout: { type: "column", children: [{ type: "editor", buffer }, spacer] } }), what);
  }
  await rejected(() => start.update({
    layout: { type: "column", children: [{ type: "tabs", children: [{ type: "spacer", title: "S" }] }, { type: "editor", buffer }] },
  }), "a spacer in tabs");
  await rejected(() => start.update({
    layout: { type: "column", navigation: "wrap", children: [{ type: "editor", buffer }] },
  }), "unknown navigation");
});
await commands.register("center.dispose", async () => {
  await start[Symbol.asyncDispose]();
});
await commands.register("center.reregister", async () => {
  start = await workbench.registerView({
    id: "center.other", title: "Other", content: { kind: "layout" },
    placement: { location: "emptyCenter" },
  });
});
"#;

fn load(
    host: &Entity<crate::app::extensions::host::ProductExtensionHost>,
    lifecycle: u64,
    cx: &mut TestAppContext,
) -> ExtensionKey {
    let key = ExtensionKey::new(ExtensionId::new(972), ExtensionLifecycleId::new(lifecycle));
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

struct Fixture {
    host: Entity<crate::app::extensions::host::ProductExtensionHost>,
    key: ExtensionKey,
    window: Entity<KnotWindow>,
    native_window: gpui::AnyWindowHandle,
}

fn start(cx: &mut TestAppContext) -> Fixture {
    let documents = install_globals(cx);
    cx.update(crate::app::commands::keymaps::install);
    let host = cx.update(crate::app::extensions::host::install);
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    let (window, native_window) = product_window(document, model, cx);
    let key = load(&host, 1, cx);
    cx.refresh().unwrap();
    settle(cx);
    wait_for_api_condition(cx, |cx| window.read(cx).empty_center_layout().is_some());
    settle(cx);
    Fixture {
        host,
        key,
        window,
        native_window,
    }
}

fn second_window(cx: &mut TestAppContext) -> Entity<KnotWindow> {
    let documents = cx.read(|cx| {
        cx.global::<crate::app::documents::ApplicationDocuments>()
            .0
            .clone()
    });
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    let (second, _) = product_window(document, model, cx);
    wait_for_api_condition(cx, |cx| second.read(cx).empty_center_layout().is_some());
    settle(cx);
    second
}

fn run(fixture: &Fixture, name: &'static str, cx: &mut TestAppContext) {
    let execution = dispatch_product_command(&fixture.window, fixture.native_window, name, cx);
    assert_eq!(
        wait_for_command(execution, cx),
        CommandOutcome::Completed,
        "{name}"
    );
    settle(cx);
}

fn center(window: &Entity<KnotWindow>, cx: &TestAppContext) -> Entity<LayoutView> {
    cx.read(|cx| window.read(cx).empty_center_layout().unwrap().clone())
}

fn leaf_count(window: &Entity<KnotWindow>, cx: &TestAppContext) -> usize {
    let view = center(window, cx);
    cx.read(|cx| view.read(cx).leaves().len())
}

#[gpui::test]
fn an_empty_center_view_has_a_layout_view_per_window_and_no_tool_window(cx: &mut TestAppContext) {
    let fixture = start(cx);
    assert_eq!(leaf_count(&fixture.window, cx), 0);
    cx.read(|cx| {
        let window = fixture.window.read(cx);
        assert!(!window.contributed_views.contains_key("center.start"));
        assert!(
            window
                .workbench
                .read(cx)
                .tool_by_stable_id("center.start")
                .is_none()
        );
        let toggle = crate::app::commands::dispatch::tool_toggle_command("center.start");
        assert!(
            cx.global::<ApplicationProductCommands>()
                .0
                .read(cx)
                .catalog()
                .borrow()
                .resolve(&toggle)
                .is_err()
        );
    });

    run(&fixture, "center.show", cx);
    assert_eq!(leaf_count(&fixture.window, cx), 2);
    // Presentation calls do nothing for it.
    run(&fixture, "center.present", cx);
    assert_eq!(leaf_count(&fixture.window, cx), 2);
    cx.read(|cx| {
        assert!(
            fixture
                .window
                .read(cx)
                .workbench
                .read(cx)
                .tool_by_stable_id("center.start")
                .is_none()
        );
    });
}

#[gpui::test]
fn an_update_to_every_window_is_retained_for_windows_created_later(cx: &mut TestAppContext) {
    let fixture = start(cx);
    run(&fixture, "center.show", cx);
    let second = second_window(cx);
    assert_eq!(leaf_count(&second, cx), 2);
    assert_ne!(
        center(&second, cx).entity_id(),
        center(&fixture.window, cx).entity_id()
    );
}

#[gpui::test]
fn an_update_to_one_window_changes_only_it_and_is_not_retained(cx: &mut TestAppContext) {
    let fixture = start(cx);
    let second = second_window(cx);
    run(&fixture, "center.show-here", cx);
    let mut counts = [leaf_count(&fixture.window, cx), leaf_count(&second, cx)];
    counts.sort();
    assert_eq!(counts, [0, 1]);
    let third = second_window(cx);
    assert_eq!(leaf_count(&third, cx), 0);
}

#[gpui::test]
fn a_second_empty_center_registration_and_invalid_placements_are_refused(cx: &mut TestAppContext) {
    let fixture = start(cx);
    let before = center(&fixture.window, cx).entity_id();
    run(&fixture, "center.invalid", cx);
    assert_eq!(center(&fixture.window, cx).entity_id(), before);
    cx.read(|cx| {
        let window = fixture.window.read(cx);
        assert!(
            window
                .workbench
                .read(cx)
                .tool_by_stable_id("center.second")
                .is_none()
        );
        assert!(!window.contributed_views.contains_key("center.second"));
    });
}

#[gpui::test]
fn disposal_and_package_restart_remove_the_view_and_a_new_registration_replaces_it(
    cx: &mut TestAppContext,
) {
    let fixture = start(cx);
    run(&fixture, "center.show", cx);
    run(&fixture, "center.dispose", cx);
    wait_for_api_condition(cx, |cx| {
        fixture.window.read(cx).empty_center_layout().is_none()
    });

    // Once the placement is free, another view takes it.
    run(&fixture, "center.reregister", cx);
    wait_for_api_condition(cx, |cx| {
        fixture.window.read(cx).empty_center_layout().is_some()
    });
    cx.read(|cx| {
        assert_eq!(
            fixture.window.read(cx).empty_center.as_ref().unwrap().0,
            "center.other"
        );
    });

    // Unloading the package tears it down; loading it again brings it back.
    fixture
        .host
        .update(cx, |host, cx| host.unload(fixture.key, cx).unwrap());
    wait_for_api_condition(cx, |cx| {
        fixture.window.read(cx).empty_center_layout().is_none()
    });
    load(&fixture.host, 2, cx);
    wait_for_api_condition(cx, |cx| {
        fixture.window.read(cx).empty_center_layout().is_some()
    });
}

/// The editor of the `center.lines` layout.
fn lines_editor(window: &Entity<KnotWindow>, cx: &TestAppContext) -> Entity<EditorView> {
    let view = center(window, cx);
    cx.read(|cx| view.read(cx).leaves()[0].editor().unwrap().clone())
}

fn caret_line(editor: &Entity<EditorView>, cx: &TestAppContext) -> usize {
    cx.read(|cx| editor.read(cx).editor().read(cx).caret().0)
}

fn focused(
    handle: &gpui::FocusHandle,
    native_window: gpui::AnyWindowHandle,
    cx: &mut TestAppContext,
) -> bool {
    cx.update_window(native_window, |_, window, _| handle.is_focused(window))
        .unwrap()
}

fn editor_focused(fixture: &Fixture, cx: &mut TestAppContext) -> bool {
    let editor = lines_editor(&fixture.window, cx);
    let handle = cx.read(|cx| editor.focus_handle(cx));
    focused(&handle, fixture.native_window, cx)
}

fn close_tab(
    window: &Entity<KnotWindow>,
    native_window: gpui::AnyWindowHandle,
    cx: &mut TestAppContext,
) {
    cx.update_window(native_window, |_, native_window, cx| {
        window.update(cx, |window, cx| window.close_active_tab(native_window, cx));
    })
    .unwrap();
    settle(cx);
    cx.read(|cx| assert!(window.read(cx).workbench.read(cx).center().is_none()));
}

fn shows_empty_center(native_window: gpui::AnyWindowHandle, cx: &mut TestAppContext) -> bool {
    VisualTestContext::from_window(native_window, cx)
        .debug_bounds("empty-center")
        .is_some()
}

fn press(fixture: &Fixture, keys: &str, cx: &mut TestAppContext) {
    cx.refresh().unwrap();
    cx.simulate_keystrokes(fixture.native_window, keys);
    crate::app::product::driver::settle_window(&fixture.window, cx);
}

fn clear_clipboard(cx: &mut TestAppContext) {
    cx.update(|cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string(String::new())));
}

/// What `center.hit` last wrote, once it has.
fn hit(cx: &mut TestAppContext) -> serde_json::Value {
    let mut seen = None;
    crate::test_support::wait_until(cx, |cx| {
        seen = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .filter(|text| !text.is_empty());
        seen.is_some()
    });
    serde_json::from_str(&seen.unwrap()).unwrap()
}

#[gpui::test]
fn the_empty_center_view_takes_focus_and_keys_once_the_last_tab_closes(cx: &mut TestAppContext) {
    let fixture = start(cx);
    run(&fixture, "center.lines", cx);
    // Hidden behind the open document, it neither has focus nor takes keys.
    cx.refresh().unwrap();
    settle(cx);
    assert!(!editor_focused(&fixture, cx));
    assert!(!shows_empty_center(fixture.native_window, cx));

    close_tab(&fixture.window, fixture.native_window, cx);
    cx.refresh().unwrap();
    settle(cx);
    assert!(editor_focused(&fixture, cx));
    let editor = lines_editor(&fixture.window, cx);
    press(&fixture, "down", cx);
    assert_eq!(caret_line(&editor, cx), 1);
    clear_clipboard(cx);
    press(&fixture, "enter", cx);
    assert_eq!(
        hit(cx),
        serde_json::json!({ "args": { "id": 1 }, "editor": true })
    );

    // A click on a line runs its command.
    clear_clipboard(cx);
    let point = cx.read(|cx| editor.read(cx).click_point_for_test(None, 2));
    let mut visual = VisualTestContext::from_window(fixture.native_window, cx);
    visual.simulate_click(point, Modifiers::default());
    settle(&mut visual);
    assert_eq!(hit(cx), serde_json::json!({ "args": null, "editor": true }));
}

#[gpui::test]
fn the_empty_center_view_keeps_its_state_while_documents_cover_it(cx: &mut TestAppContext) {
    let fixture = start(cx);
    run(&fixture, "center.lines", cx);
    close_tab(&fixture.window, fixture.native_window, cx);
    let view = center(&fixture.window, cx);
    let editor = lines_editor(&fixture.window, cx);
    press(&fixture, "down", cx);

    // A new document replaces it and takes the keys.
    fixture.window.update(cx, |window, cx| window.new_tab(cx));
    settle(cx);
    cx.refresh().unwrap();
    settle(cx);
    assert!(!shows_empty_center(fixture.native_window, cx));
    assert!(!editor_focused(&fixture, cx));
    press(&fixture, "down", cx);
    assert_eq!(caret_line(&editor, cx), 1);

    close_tab(&fixture.window, fixture.native_window, cx);
    cx.refresh().unwrap();
    settle(cx);
    assert_eq!(center(&fixture.window, cx).entity_id(), view.entity_id());
    assert!(editor_focused(&fixture, cx));
    assert_eq!(caret_line(&editor, cx), 1);
}

#[gpui::test]
fn a_fresh_window_focuses_the_empty_center_view(cx: &mut TestAppContext) {
    let fixture = start(cx);
    run(&fixture, "center.lines", cx);
    let handle = cx.add_window(|_, cx| {
        let workbench = cx.new(|_| crate::app::workbench::Workbench::empty());
        KnotWindow::new(workbench, cx)
    });
    let window = handle.root(cx).unwrap();
    let native_window = gpui::AnyWindowHandle::from(handle);
    cx.update_window(native_window, |_, native_window, cx| {
        window.update(cx, |window, cx| {
            window.observe_extension_host(native_window, cx);
            window.observe_application(cx);
        });
    })
    .unwrap();
    wait_for_api_condition(cx, |cx| {
        window
            .read(cx)
            .empty_center_layout()
            .is_some_and(|view| !view.read(cx).leaves().is_empty())
    });
    cx.refresh().unwrap();
    settle(cx);
    let editor = lines_editor(&window, cx);
    let editor = cx.read(|cx| editor.focus_handle(cx));
    assert!(focused(&editor, native_window, cx));
}

#[gpui::test]
fn without_a_registration_the_blank_center_takes_focus(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    let (window, native_window) = product_window(document, model, cx);
    close_tab(&window, native_window, cx);
    cx.refresh().unwrap();
    settle(cx);
    let blank = cx.read(|cx| window.read(cx).empty_focus.clone());
    assert!(focused(&blank, native_window, cx));
    assert!(shows_empty_center(native_window, cx));
}

#[gpui::test]
fn escape_and_a_click_bring_focus_from_a_tool_window_back_to_the_empty_center_view(
    cx: &mut TestAppContext,
) {
    let fixture = start(cx);
    run(&fixture, "center.lines", cx);
    close_tab(&fixture.window, fixture.native_window, cx);
    let focus_tool = |cx: &mut TestAppContext| {
        fixture.window.update(cx, |window, cx| {
            window.ensure_test_tool(true, cx);
            let frame = window.test_tool_frame(cx).unwrap();
            let (pane, _) = window.workbench.read(cx).tool_tab(frame).unwrap();
            window.focus_pane_surface(pane, cx);
        });
        cx.refresh().unwrap();
        settle(cx);
    };
    let pane_focused = |cx: &TestAppContext| {
        cx.read(|cx| fixture.window.read(cx).workbench.read(cx).focused_pane_id())
    };

    focus_tool(cx);
    assert!(pane_focused(cx).is_some());
    assert!(!editor_focused(&fixture, cx));
    press(&fixture, "escape", cx);
    assert_eq!(pane_focused(cx), None);
    assert!(editor_focused(&fixture, cx));

    focus_tool(cx);
    clear_clipboard(cx);
    let editor = lines_editor(&fixture.window, cx);
    let point = cx.read(|cx| editor.read(cx).click_point_for_test(None, 1));
    let mut visual = VisualTestContext::from_window(fixture.native_window, cx);
    visual.simulate_click(point, Modifiers::default());
    settle(&mut visual);
    assert_eq!(
        hit(cx),
        serde_json::json!({ "args": { "id": 1 }, "editor": true })
    );
    // The window reports the focus the click gave the editor.
    let handle = cx.read(|cx| editor.focus_handle(cx));
    cx.update_window(fixture.native_window, |_, window, cx| {
        super::focus_view(&handle, window, cx)
    })
    .unwrap();
    cx.refresh().unwrap();
    settle(cx);
    assert_eq!(pane_focused(cx), None);
    assert!(editor_focused(&fixture, cx));
}

#[gpui::test]
fn a_centered_column_of_fit_members_stacks_them_at_their_natural_height(cx: &mut TestAppContext) {
    let fixture = start(cx);
    run(&fixture, "center.fit", cx);
    close_tab(&fixture.window, fixture.native_window, cx);
    cx.refresh().unwrap();
    settle(cx);
    let view = center(&fixture.window, cx);
    let line_height = cx.read(|cx| {
        view.read(cx).leaves()[0]
            .editor()
            .unwrap()
            .read(cx)
            .line_height()
    });
    let mut visual = VisualTestContext::from_window(fixture.native_window, cx);
    let mut bounds = |selector: &'static str| visual.debug_bounds(selector).unwrap();
    let (area, a, b) = (
        bounds("empty-center"),
        bounds("layout-member-a"),
        bounds("layout-member-b"),
    );
    assert_eq!(a.size.width, gpui::px(400.));
    assert_eq!(a.left() - area.left(), area.right() - a.right());
    assert_eq!(a.top(), area.top());
    assert_eq!(a.size.height, gpui::px(3. * line_height));
    assert_eq!((b.top(), b.left()), (a.bottom(), a.left()));
    // Its top border is the line between them.
    assert_eq!(b.size.height, gpui::px(2. * line_height + 1.));
    // Neither scrolls past its last line, so neither shows a scrollbar.
    cx.read(|cx| {
        for leaf in view.read(cx).leaves() {
            let editor = leaf.editor().unwrap().read(cx).editor().read(cx);
            assert_eq!(editor.max_scroll_rows(), 0.);
        }
    });
}

#[gpui::test]
fn a_fit_group_is_as_tall_as_its_members_controls_included(cx: &mut TestAppContext) {
    let fixture = start(cx);
    run(&fixture, "center.fit-group", cx);
    close_tab(&fixture.window, fixture.native_window, cx);
    cx.refresh().unwrap();
    settle(cx);
    let mut visual = VisualTestContext::from_window(fixture.native_window, cx);
    let mut bounds = |selector: &'static str| visual.debug_bounds(selector).unwrap();
    let (area, group, field) = (
        bounds("empty-center"),
        bounds("layout-member-group"),
        bounds("layout-member-field"),
    );
    assert_eq!(group.bottom(), area.bottom());
    assert_eq!(field.size.height, gpui::px(60.));
    // The header above the field and the button below it have room.
    assert!(field.top() > group.top());
    assert!(field.bottom() < group.bottom());
}

#[gpui::test]
fn a_column_without_dividers_draws_no_line_between_its_members(cx: &mut TestAppContext) {
    let fixture = start(cx);
    run(&fixture, "center.fit-flush", cx);
    close_tab(&fixture.window, fixture.native_window, cx);
    cx.refresh().unwrap();
    settle(cx);
    let view = center(&fixture.window, cx);
    let line_height = cx.read(|cx| {
        view.read(cx).leaves()[0]
            .editor()
            .unwrap()
            .read(cx)
            .line_height()
    });
    let mut visual = VisualTestContext::from_window(fixture.native_window, cx);
    let mut bounds = |selector: &'static str| visual.debug_bounds(selector).unwrap();
    let (a, b) = (bounds("layout-member-a"), bounds("layout-member-b"));
    assert_eq!(b.top(), a.bottom());
    assert_eq!(b.size.height, gpui::px(2. * line_height));
}

#[gpui::test]
fn a_sized_light_label_draws_as_a_title_above_a_tree_of_styled_labels(cx: &mut TestAppContext) {
    let fixture = start(cx);
    run(&fixture, "center.styled", cx);
    close_tab(&fixture.window, fixture.native_window, cx);
    cx.refresh().unwrap();
    settle(cx);
    let mut visual = VisualTestContext::from_window(fixture.native_window, cx);
    let mut bounds = |selector: &'static str| visual.debug_bounds(selector).unwrap();
    let (title, line, row) = (
        bounds("control-0"),
        bounds("control-1"),
        bounds("extension-tree-row-0"),
    );
    // Three times the text size, so about three times as tall.
    assert!(
        title.size.height > line.size.height * 2.5,
        "{title:?} {line:?}"
    );
    assert!(row.top() >= title.bottom());
}

#[gpui::test]
fn a_spacer_takes_space_and_is_passed_over_by_arrows(cx: &mut TestAppContext) {
    let fixture = start(cx);
    run(&fixture, "center.spacer", cx);
    close_tab(&fixture.window, fixture.native_window, cx);
    cx.refresh().unwrap();
    settle(cx);
    let mut visual = VisualTestContext::from_window(fixture.native_window, cx);
    let mut bounds = |selector: &'static str| visual.debug_bounds(selector).unwrap();
    let (area, row) = (bounds("empty-center"), bounds("extension-tree-row-0"));
    let gap = f32::from(row.top() - area.top());
    assert!((50. ..70.).contains(&gap), "{gap}");
    let view = center(&fixture.window, cx);
    // Only the tree is a view: the spacers are not.
    assert_eq!(cx.read(|cx| view.read(cx).leaves().len()), 1);
}

#[gpui::test]
fn a_click_on_a_blank_part_of_the_empty_center_view_focuses_its_view(cx: &mut TestAppContext) {
    let fixture = start(cx);
    run(&fixture, "center.spacer", cx);
    close_tab(&fixture.window, fixture.native_window, cx);
    cx.refresh().unwrap();
    settle(cx);
    let view = center(&fixture.window, cx);
    let handle = cx.read(|cx| view.read(cx).leaves()[0].focus_handle(cx));
    cx.update_window(fixture.native_window, |_, window, cx| window.blur(cx))
        .unwrap();
    assert!(!focused(&handle, fixture.native_window, cx));
    let mut visual = VisualTestContext::from_window(fixture.native_window, cx);
    let area = visual.debug_bounds("empty-center").unwrap();
    // The spacer above the tree.
    visual.simulate_click(
        gpui::point(area.left() + gpui::px(10.), area.top() + gpui::px(10.)),
        Modifiers::default(),
    );
    settle(&mut visual);
    assert!(focused(&handle, fixture.native_window, cx));
}

#[gpui::test]
fn arrows_cross_the_trees_of_a_continuous_column(cx: &mut TestAppContext) {
    use crate::app::tree_view::TreeView;
    use crate::app::view_layout::Leaf;

    let fixture = start(cx);
    run(&fixture, "center.trees", cx);
    close_tab(&fixture.window, fixture.native_window, cx);
    let view = center(&fixture.window, cx);
    let trees: Vec<Entity<TreeView>> = cx.read(|cx| {
        view.read(cx)
            .leaves()
            .into_iter()
            .filter_map(|leaf| match leaf {
                Leaf::Tree(tree) => Some(tree),
                _ => None,
            })
            .collect()
    });
    let [one, _, two, three] = trees.as_slice() else {
        panic!("four trees");
    };
    wait_for_api_condition(cx, |cx| {
        [one, two, three]
            .iter()
            .all(|tree| tree.read(cx).row_count() > 0)
    });
    cx.refresh().unwrap();
    settle(cx);
    let state = |cx: &mut TestAppContext| {
        let tree = [one, two, three]
            .into_iter()
            .position(|tree| {
                let handle = cx.read(|cx| tree.focus_handle(cx));
                focused(&handle, fixture.native_window, cx)
            })
            .expect("a tree has focus");
        let selected = cx.read(|cx| {
            [one, two, three].map(|tree| tree.read(cx).selected_item_id().unwrap_or_default())
        });
        // Only the focused tree shows a selection.
        for (index, row) in selected.iter().enumerate() {
            assert!(index == tree || row.is_empty(), "tree {index} keeps {row}");
        }
        (tree, selected[tree].clone())
    };
    let step = |key: &str, cx: &mut TestAppContext| {
        press(&fixture, key, cx);
        state(cx)
    };
    assert_eq!(state(cx), (0, String::new()));
    // The title cannot be selected.
    assert_eq!(step("down", cx), (0, "a".into()));
    assert_eq!(step("down", cx), (0, "b".into()));
    // The editor and the empty tree are passed over.
    assert_eq!(step("down", cx), (1, "c".into()));
    assert_eq!(step("down", cx), (2, "d".into()));
    assert_eq!(step("down", cx), (2, "d".into()));
    assert_eq!(step("up", cx), (1, "c".into()));
    assert_eq!(step("up", cx), (0, "b".into()));
    assert_eq!(step("up", cx), (0, "a".into()));
    assert_eq!(step("up", cx), (0, "a".into()));
}

#[gpui::test]
fn a_column_of_fit_members_too_tall_for_its_place_scrolls_as_a_whole(cx: &mut TestAppContext) {
    use crate::app::tree_view::TreeView;
    use crate::app::view_layout::Leaf;

    let fixture = start(cx);
    run(&fixture, "center.tall", cx);
    close_tab(&fixture.window, fixture.native_window, cx);
    let view = center(&fixture.window, cx);
    let trees: Vec<Entity<TreeView>> = cx.read(|cx| {
        view.read(cx)
            .leaves()
            .into_iter()
            .filter_map(|leaf| match leaf {
                Leaf::Tree(tree) => Some(tree),
                _ => None,
            })
            .collect()
    });
    wait_for_api_condition(cx, |cx| {
        trees.iter().all(|tree| tree.read(cx).row_count() == 30)
    });
    cx.refresh().unwrap();
    settle(cx);
    let mut visual = VisualTestContext::from_window(fixture.native_window, cx);
    let area = visual.debug_bounds("empty-center").unwrap();
    let first = visual.debug_bounds("layout-member-first").unwrap();
    let second = visual.debug_bounds("layout-member-second").unwrap();
    // Each member keeps all its rows, so together they overflow the area.
    let natural = cx.read(|cx| trees[0].read(cx).natural_height(30));
    assert_eq!(first.size.height, gpui::px(natural));
    assert_eq!(second.top(), first.bottom());
    assert!(second.bottom() > area.bottom());

    // Arrowing to the last row scrolls the column to show it.
    let shown = |tree: &Entity<TreeView>, cx: &mut TestAppContext| {
        // Draw the frame the scroll asked for.
        cx.refresh().unwrap();
        settle(cx);
        VisualTestContext::from_window(fixture.native_window, cx).debug_bounds("empty-center");
        cx.read(|cx| tree.read(cx).selected_row_bounds())
    };
    for _ in 0..60 {
        press(&fixture, "down", cx);
    }
    let (row, bounds) = shown(&trees[1], cx).expect("the last tree has the selection");
    assert_eq!(row, "b29");
    assert_eq!(bounds.bottom(), area.bottom());
    // Arrowing back to the first row scrolls back up.
    for _ in 0..60 {
        press(&fixture, "up", cx);
    }
    let (row, bounds) = shown(&trees[0], cx).expect("the first tree has the selection");
    assert_eq!(row, "a0");
    assert!(bounds.top() >= area.top());
}
