//! Web views in layouts: the `web` member of composites and layout tool
//! windows, the one place a view shows in, and its survival across updates.

use crate::test_support::settle;

use super::*;
use crate::app::view_layout::Leaf;
use crate::app::workbench::CommandView;
use knot_model::workbench::TabSurfaceId;
use knot_protocol::{ExtensionKey, SurfaceKind};

const SOURCE: &str = r#"
import { buffers, commands, web, windows, workbench } from "knot";
const expectCode = async (operation, code) => {
  try { await operation(); } catch (error) { if (error.code === code) return; throw error; }
  throw new Error(`expected ${code}`);
};
const kind = await workbench.registerComposite({ id: "web.composite" });
const tool = await workbench.registerView({
  id: "web.tool", title: "Web", content: { kind: "layout" }, placement: { location: "rightTop" },
});
const row = (children) => ({ type: "row", children });
let page;
let buffer;
let instance;
await commands.register("web.open", async () => {
  page = await web.create({ html: "<p>page</p>" });
  buffer = await buffers.create({ text: "text\n" });
  instance = await kind.open({
    title: "Page",
    layout: row([{ type: "web", key: "page", view: page }, { type: "editor", key: "text", buffer }]),
  });
});
await commands.register("web.open-beside", async () => {
  page = await web.create({ html: "<p>beside</p>" });
  instance = await kind.open({ title: "Beside", beside: true, layout: row([{ type: "web", view: page }]) });
});
await commands.register("web.place-again", async () => {
  await expectCode(() => kind.open({ title: "Again", layout: row([{ type: "web", view: page }]) }), "WebViewInUse");
  await expectCode(() => instance.update({
    layout: row([{ type: "web", view: page }, { type: "web", view: page }]),
  }), "WebViewInUse");
  const [window] = await windows.list();
  await expectCode(() => tool.update({ layout: row([{ type: "web", view: page }]) }, { window: window.target }), "WebViewInUse");
  try { await tool.update({ layout: row([{ type: "web", view: page }]) }); throw new Error("no window"); }
  catch (error) { if (!(error instanceof TypeError)) throw error; }
});
await commands.register("web.swap", () => instance.update({
  layout: row([{ type: "editor", key: "text", buffer }, { type: "web", key: "page", view: page }]),
}));
await commands.register("web.move-to-tool", async () => {
  await instance.update({ layout: row([{ type: "editor", key: "text", buffer }]) });
  const [window] = await windows.list();
  await tool.update({ layout: row([{ type: "web", view: page }]) }, { window: window.target });
});
await commands.register("web.dispose", () => page[Symbol.asyncDispose]());
await commands.register("web.expect-closed", async () => {
  await expectCode(() => kind.open({ title: "Closed", layout: row([{ type: "web", view: page }]) }), "WebViewClosed");
});
await commands.register("web.loaded", () => {});
"#;

fn window_with_extension(cx: &mut TestAppContext) -> (Entity<KnotWindow>, gpui::AnyWindowHandle) {
    let documents = install_globals(cx);
    let host = cx.update(crate::app::extensions::host::install);
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    let (window, native_window) = product_window(document, model, cx);
    let key = ExtensionKey::new(ExtensionId::new(981), ExtensionLifecycleId::new(1));
    host.update(cx, |host, cx| {
        let execution = host.load_test_source(key, SOURCE).unwrap();
        cx.spawn(async move |_, _| execution.await.unwrap())
            .detach();
    });
    wait_for_api_condition(cx, |cx| {
        cx.global::<ApplicationProductCommands>()
            .0
            .read(cx)
            .catalog()
            .borrow()
            .resolve("web.loaded")
            .is_ok()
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

/// The views of the composite, as `web` or `editor` with their identities.
fn composite_leaves(window: &Entity<KnotWindow>, cx: &TestAppContext) -> Vec<Leaf> {
    cx.read(|cx| {
        let workbench = window.read(cx).workbench.read(cx);
        let tab = workbench
            .tabs()
            .find(|tab| matches!(tab.surface_id(), TabSurfaceId::Composite(_)))
            .unwrap();
        workbench.composite_view(tab).unwrap().read(cx).leaves()
    })
}

fn tool_leaves(window: &Entity<KnotWindow>, cx: &TestAppContext) -> Vec<Leaf> {
    cx.read(|cx| {
        window.read(cx).contributed_views["web.tool"]
            .layout()
            .read(cx)
            .leaves()
    })
}

fn kinds(leaves: &[Leaf]) -> Vec<&'static str> {
    leaves
        .iter()
        .map(|leaf| match leaf {
            Leaf::Editor(_) => "editor",
            Leaf::Tree(_) => "tree",
            Leaf::Web(_) => "web",
            Leaf::Controls(_) => "controls",
        })
        .collect()
}

fn web_view(leaves: &[Leaf]) -> Entity<crate::app::web_view::WebView> {
    leaves
        .iter()
        .find_map(|leaf| match leaf {
            Leaf::Web(view) => Some(view.clone()),
            _ => None,
        })
        .unwrap()
}

#[gpui::test]
fn a_web_member_is_a_view_of_its_composite_beside_an_editor(cx: &mut TestAppContext) {
    let (window, native_window) = window_with_extension(cx);
    run(&window, native_window, "web.open", cx);
    assert_eq!(kinds(&composite_leaves(&window, cx)), ["web", "editor"]);

    let info = super::composite::info(&window, cx);
    let tab = info
        .panes
        .iter()
        .flat_map(|pane| &pane.tabs)
        .find(|tab| tab.kind == SurfaceKind::Composite)
        .unwrap();
    let children: Vec<_> = tab
        .root
        .children
        .iter()
        .map(|node| node.kind.as_str())
        .collect();
    assert_eq!(children, ["web", "editor"]);
    // The first view has focus, so commands target the web view.
    assert_eq!(
        info.focused_view.as_ref(),
        Some(&tab.root.children[0].target)
    );
    cx.read(|cx| {
        let command_view = window.read(cx).workbench.read(cx).focused_command_view();
        assert!(matches!(command_view, Some(CommandView::Web(_))));
    });
}

#[gpui::test]
fn a_web_view_shows_in_one_place_and_keeps_its_page_across_updates(cx: &mut TestAppContext) {
    let (window, native_window) = window_with_extension(cx);
    run(&window, native_window, "web.open", cx);
    let page = web_view(&composite_leaves(&window, cx));
    run(&window, native_window, "web.place-again", cx);
    assert!(tool_leaves(&window, cx).is_empty());

    run(&window, native_window, "web.swap", cx);
    let leaves = composite_leaves(&window, cx);
    assert_eq!(kinds(&leaves), ["editor", "web"]);
    assert_eq!(web_view(&leaves), page);

    // Leaving the composite's layout frees the view for the tool window. The
    // command runs from the document's tab, since it removes the view that
    // has focus.
    window.update(cx, |window, cx| {
        window.workbench.update(cx, |workbench, _| {
            let pane = workbench.focused_pane_id().unwrap();
            let first = workbench.tabs().next().unwrap().id();
            workbench.activate_tab(pane, first);
        });
        window.focus_active_surface(cx);
    });
    run(&window, native_window, "web.move-to-tool", cx);
    assert_eq!(kinds(&composite_leaves(&window, cx)), ["editor"]);
    assert_eq!(web_view(&tool_leaves(&window, cx)), page);
    cx.read(|cx| assert_eq!(page.read(cx).html(), "<p>page</p>"));
}

#[gpui::test]
fn a_disposed_web_view_shows_closed_and_cannot_be_placed(cx: &mut TestAppContext) {
    let (window, native_window) = window_with_extension(cx);
    run(&window, native_window, "web.open", cx);
    let page = web_view(&composite_leaves(&window, cx));
    run(&window, native_window, "web.dispose", cx);
    cx.read(|cx| assert!(page.read(cx).is_closed()));
    run(&window, native_window, "web.expect-closed", cx);
}

/// Press `key` as a page's native view hands it over; whether the window
/// took it.
fn web_key(
    window: &Entity<KnotWindow>,
    native_window: gpui::AnyWindowHandle,
    key: &str,
    modifiers: knot_webview::Modifiers,
    cx: &mut TestAppContext,
) -> bool {
    let text = (key.chars().count() == 1 && !modifiers.platform && !modifiers.control)
        .then(|| key.to_owned());
    let key = knot_webview::Key::new(key, text, modifiers);
    native_window
        .update(cx, |_, native_window, cx| {
            window.update(cx, |window, cx| {
                window.web_key_down(&key, native_window, cx)
            })
        })
        .unwrap()
}

fn secondary() -> knot_webview::Modifiers {
    knot_webview::Modifiers {
        platform: cfg!(target_os = "macos"),
        control: !cfg!(target_os = "macos"),
        ..Default::default()
    }
}

#[gpui::test]
fn a_page_gets_the_keys_the_keymap_leaves(cx: &mut TestAppContext) {
    let (window, native_window) = window_with_extension(cx);
    cx.update(super::super::bind_product_keys);
    run(&window, native_window, "web.open", cx);
    let none = knot_webview::Modifiers::default();

    for (key, modifiers) in [("a", none), ("down", none), ("tab", none)] {
        assert!(
            !web_key(&window, native_window, key, modifiers, cx),
            "{key}"
        );
    }
    cx.read(|cx| assert!(window.read(cx).command_palette.is_none()));

    let palette = knot_webview::Modifiers {
        shift: true,
        ..secondary()
    };
    assert!(web_key(&window, native_window, "p", palette, cx));
    settle(cx);
    cx.read(|cx| assert!(window.read(cx).command_palette.is_some()));
}

#[gpui::test]
fn the_keys_of_a_broken_sequence_wait_to_be_replayed_into_the_page(cx: &mut TestAppContext) {
    let (window, native_window) = window_with_extension(cx);
    cx.update(super::super::bind_product_keys);
    run(&window, native_window, "web.open", cx);

    assert!(web_key(&window, native_window, "k", secondary(), cx));
    cx.read(|cx| {
        assert!(window.read(cx).has_pending_keys());
        assert_eq!(window.read(cx).waiting_web_keys(), 1);
    });
    // The key that breaks the sequence is taken too; both are replayed.
    assert!(web_key(&window, native_window, "x", Default::default(), cx));
    settle(cx);
    cx.read(|cx| {
        assert!(!window.read(cx).has_pending_keys());
        assert_eq!(window.read(cx).waiting_web_keys(), 0);
    });
}

#[gpui::test]
fn edit_commands_go_to_the_focused_page(cx: &mut TestAppContext) {
    let (window, native_window) = window_with_extension(cx);
    run(&window, native_window, "web.open", cx);
    // Without a native page there is nothing to carry them out.
    for name in ["copy", "editor.select-all", "editor.undo"] {
        let execution = dispatch_product_command(&window, native_window, name, cx);
        assert_eq!(
            wait_for_command(execution, cx),
            CommandOutcome::Unavailable,
            "{name}"
        );
    }
}

#[gpui::test]
fn the_palette_reports_itself_over_the_pages_under_it(cx: &mut TestAppContext) {
    let (window, native_window) = window_with_extension(cx);
    run(&window, native_window, "web.open", cx);
    window.update(cx, |window, cx| window.open_command_palette(cx));
    settle(cx);
    crate::app::web_view::assert_overlay(native_window, "picker-panel", cx);
}

/// The center's panes with the number of composite tabs each holds.
fn center_composites(window: &Entity<KnotWindow>, cx: &TestAppContext) -> Vec<usize> {
    cx.read(|cx| {
        let workbench = window.read(cx).workbench.read(cx);
        workbench
            .area_panes(knot_model::workbench::Area::Center)
            .iter()
            .map(|pane| {
                workbench
                    .pane(*pane)
                    .unwrap()
                    .tabs()
                    .iter()
                    .filter(|tab| matches!(tab.surface_id(), TabSurfaceId::Composite(_)))
                    .count()
            })
            .collect()
    })
}

#[gpui::test]
fn a_web_only_composite_opens_beside_in_a_new_split_then_in_the_right_pane(
    cx: &mut TestAppContext,
) {
    let (window, native_window) = window_with_extension(cx);
    run(&window, native_window, "web.open-beside", cx);
    assert_eq!(center_composites(&window, cx), [0, 1]);
    assert_eq!(kinds(&composite_leaves(&window, cx)), ["web"]);

    // Back in the left pane, the next one joins the existing right pane.
    window.update(cx, |window, cx| {
        window.workbench.update(cx, |workbench, _| {
            let left = workbench.area_panes(knot_model::workbench::Area::Center)[0];
            workbench.focus_pane(left);
        });
        window.focus_active_surface(cx);
    });
    run(&window, native_window, "web.open-beside", cx);
    assert_eq!(center_composites(&window, cx), [0, 2]);
}
