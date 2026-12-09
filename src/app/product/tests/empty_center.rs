//! The layout view a package registers for the empty center: one per window,
//! no tool window, updates to every window or one, and its lifecycle.

use crate::test_support::settle;

use super::*;
use crate::app::layout_view::LayoutView;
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
