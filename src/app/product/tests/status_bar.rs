//! Status items registered through the public extension API, the bar that
//! shows them, and the settings and command that control it.
use super::*;
use crate::app::{
    convert::ThemePaint as _,
    settings::{ApplicationSettings, STATUS_BAR_HIDDEN_ITEMS, SettingsScope},
    status_bar::ApplicationStatusBar,
    theme::{color, theme},
};
use crate::test_support::settle;
use knot_model::perf::testing::TraceCounts;
use knot_protocol::ExtensionKey;

const SOURCE: &str = r##"
import { commands, windows, workbench } from "knot";
await commands.register("status.click", async ({ arguments: [n] }) => {
  await workbench.writeClipboardText(`clicked ${n}`);
});
const position = await workbench.registerStatusItem("position", {
  text: "Ln 1", tooltip: "Go to line", side: "right", priority: 2,
  command: { name: "status.click", arguments: [7] },
});
await workbench.registerStatusItem("language", { text: "Rust", side: "right" });
await workbench.registerStatusItem("branch", { text: "main", icon: "folder", color: "warning" });
await commands.register("status.override", async () => {
  const [window] = await windows.list();
  await position.update({ text: "Ln 9", side: "right", priority: 2 }, { window: window.target });
});
await commands.register("status.update", async () => {
  await position.update({ text: "Ln 2", side: "right", priority: 2 });
});
await commands.register("status.clearOverride", async () => {
  const [window] = await windows.list();
  await position.update(null, { window: window.target });
});
await commands.register("status.drop", async () => { await position[Symbol.asyncDispose](); });
"##;

fn bounds(
    native_window: gpui::AnyWindowHandle,
    selector: &'static str,
    cx: &mut TestAppContext,
) -> Option<gpui::Bounds<gpui::Pixels>> {
    settle(cx);
    cx.update_window(native_window, |_, window, cx| window.draw(cx).clear(cx))
        .unwrap();
    VisualTestContext::from_window(native_window, cx).debug_bounds(selector)
}

fn texts(window: &Entity<KnotWindow>, cx: &mut TestAppContext) -> (Vec<String>, Vec<String>) {
    let key = crate::app::product::window_id(window.entity_id());
    cx.read(|cx| {
        let hidden = crate::app::settings::value(STATUS_BAR_HIDDEN_ITEMS, cx);
        let view = knot_model::folder_config::WindowView {
            window: &key,
            roots: &[],
            owners: &Default::default(),
        };
        let items = cx.global::<ApplicationStatusBar>().0.items(&view, &hidden);
        let texts = |items: Vec<crate::app::status_bar::BarItem>| {
            items.into_iter().map(|bar| bar.item.text).collect()
        };
        (texts(items.left), texts(items.right))
    })
}

fn run(
    window: &Entity<KnotWindow>,
    native_window: gpui::AnyWindowHandle,
    command: &'static str,
    cx: &mut TestAppContext,
) {
    let execution = dispatch_product_command(window, native_window, command, cx);
    assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
    settle(cx);
}

#[gpui::test]
fn registered_items_paint_in_order_follow_settings_and_run_their_command(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    let host = cx.update(install_host);
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    let (window, native_window) = product_window(document, model, cx);
    let key = ExtensionKey::new(ExtensionId::new(970), ExtensionLifecycleId::new(1));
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

    // The bar sits below the workbench, the left group first and the right
    // group by descending priority.
    let bar = bounds(native_window, "status-bar", cx).expect("the bar is laid out");
    let branch = bounds(native_window, "status-item-branch", cx).unwrap();
    let position = bounds(native_window, "status-item-position", cx).unwrap();
    let language = bounds(native_window, "status-item-language", cx).unwrap();
    let pane = bounds(native_window, "pane-1", cx).unwrap();
    assert!(bar.top() >= pane.bottom());
    assert!(branch.right() <= position.left());
    assert!(position.right() <= language.left());
    assert!(language.right() <= bar.right());
    // Items are inset, rounded chips centered in the bar.
    assert!(branch.size.height < bar.size.height);
    assert!(branch.top() > bar.top() && branch.bottom() < bar.bottom());

    // An item paints its icon before the text; one without an icon paints none.
    let icon = bounds(native_window, "status-icon-branch", cx).expect("the icon is painted");
    assert!(
        icon.size.width > px(0.) && icon.left() >= branch.left() && icon.right() < branch.right()
    );
    assert!(bounds(native_window, "status-icon-language", cx).is_none());

    // Clicking an item runs its command with its arguments, in the window's
    // focused view.
    cx.update_window(native_window, |_, _, cx| {
        window.update(cx, |window, cx| window.focus_active_surface(cx))
    })
    .unwrap();
    cx.update(|cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string("untouched".into())));
    {
        let mut window_cx = VisualTestContext::from_window(native_window, cx);
        let center = position.center();
        window_cx.simulate_click(center, Modifiers::default());
    }
    wait_for_api_condition(cx, |cx| {
        cx.read_from_clipboard()
            .is_some_and(|item| item.text().as_deref() == Some("clicked 7"))
    });

    // A window's own value shadows the shared one, which still changes beneath.
    run(&window, native_window, "status.override", cx);
    assert_eq!(texts(&window, cx).1, ["Ln 9", "Rust"]);
    run(&window, native_window, "status.update", cx);
    assert_eq!(texts(&window, cx).1, ["Ln 9", "Rust"]);
    run(&window, native_window, "status.clearOverride", cx);
    assert_eq!(texts(&window, cx).1, ["Ln 2", "Rust"]);

    // Hidden IDs leave the bar while their registrations live on: the item
    // beside the hidden one takes its place at the edge. (Debug bounds of a
    // selector outlive its element, so absence shows in the layout.)
    let edge = |cx: &mut TestAppContext| {
        bounds(native_window, "status-item-position", cx)
            .unwrap()
            .right()
    };
    let before = edge(cx);
    cx.update(|cx| {
        cx.default_global::<ApplicationSettings>()
            .0
            .set(
                STATUS_BAR_HIDDEN_ITEMS.key(),
                serde_json::json!(["language"]),
                SettingsScope::default(),
            )
            .unwrap();
    });
    assert!(edge(cx) > before);
    assert_eq!(texts(&window, cx).1, ["Ln 2"]);
    cx.update(|cx| {
        cx.default_global::<ApplicationSettings>()
            .0
            .reset(STATUS_BAR_HIDDEN_ITEMS.key(), &SettingsScope::default());
    });
    assert_eq!(edge(cx), before);

    // Toggle Status Bar flips the visibility setting and the workbench takes
    // the bar's height.
    let height = |cx: &mut TestAppContext| bounds(native_window, "pane-1", cx).unwrap().size.height;
    let with_bar = height(cx);
    run(&window, native_window, "workbench.toggle-status-bar", cx);
    assert!(height(cx) > with_bar);
    run(&window, native_window, "workbench.toggle-status-bar", cx);
    assert_eq!(height(cx), with_bar);

    // Disposing an item removes it; unloading removes the rest.
    run(&window, native_window, "status.drop", cx);
    assert_eq!(
        texts(&window, cx),
        (vec!["main".into()], vec!["Rust".into()])
    );
    host.update(cx, |host, cx| host.unload(key, cx)).unwrap();
    settle(cx);
    assert_eq!(texts(&window, cx), (vec![], vec![]));
}

#[gpui::test]
fn hovering_an_item_with_a_tooltip_shows_it_on_a_popover(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    let host = cx.update(install_host);
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    let (_, window) = product_window(document, model, cx);
    let key = ExtensionKey::new(ExtensionId::new(972), ExtensionLifecycleId::new(1));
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

    // The tooltip paints quads on the theme's popover background; other
    // surfaces may share that color, so count against the idle baseline.
    let popover: gpui::Background = cx
        .read(|cx| theme(cx).paint_color(color::POPOVER_BACKGROUND))
        .into();
    let popovers = |cx: &mut TestAppContext| {
        settle(cx);
        cx.update_window(window, |_, native_window, cx| {
            native_window.draw(cx).clear(cx);
            native_window
                .painted_quads()
                .iter()
                .filter(|quad| quad.background == popover)
                .count()
        })
        .unwrap()
    };
    let hover = |selector: &'static str, cx: &mut TestAppContext| {
        let item = bounds(window, selector, cx).unwrap();
        VisualTestContext::from_window(window, cx).simulate_mouse_move(
            item.center(),
            None,
            Modifiers::default(),
        );
        crate::test_support::advance(cx, std::time::Duration::from_secs(1));
    };
    let idle = popovers(cx);
    hover("status-item-position", cx);
    assert!(popovers(cx) > idle);
    // An item without a tooltip shows none.
    hover("status-item-language", cx);
    assert_eq!(popovers(cx), idle);
}

#[gpui::test]
fn an_unchanged_update_redraws_nothing(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    let host = cx.update(install_host);
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    let (window, native_window) = product_window(document, model, cx);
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

    for command in ["status.update", "status.override"] {
        let counts = TraceCounts::start();
        run(&window, native_window, command, cx);
        assert!(
            counts.count("window draw") > 0,
            "{command}: the count sees the changed item's draw"
        );
        drop(counts);

        let counts = TraceCounts::start();
        run(&window, native_window, command, cx);
        let requests = counts.values("host request", "operation");
        assert!(
            requests.iter().any(|name| name == "updateStatusItem"),
            "{command}: {requests:?}"
        );
        assert_eq!(counts.count("window draw"), 0, "{command}: {requests:?}");
    }
}

const TOOLBAR_SOURCE: &str = r##"
import { commands, workbench } from "knot";
await commands.register("toolbar.click", async () => {
  await workbench.writeClipboardText("toolbar clicked");
});
await workbench.registerStatusItem("project", {
  text: "knot", placement: "toolbar", command: { name: "toolbar.click" },
});
await workbench.registerStatusItem("search", {
  text: "", icon: "folder", side: "right", placement: "toolbar",
});
await workbench.registerStatusItem("position", { text: "Ln 1", side: "right" });
"##;

#[gpui::test]
fn toolbar_items_paint_in_the_toolbar_and_run_their_command(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    let host = cx.update(install_host);
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    let (window, native_window) = product_window(document, model, cx);
    let key = ExtensionKey::new(ExtensionId::new(971), ExtensionLifecycleId::new(1));
    let loaded = Arc::new(Mutex::new(None));
    let result = loaded.clone();
    host.update(cx, |host, cx| {
        let execution = host.load_test_source(key, TOOLBAR_SOURCE).unwrap();
        cx.spawn(async move |_, _| {
            *result.lock().unwrap() = Some(execution.await.map(|_| ()));
        })
        .detach();
    });
    wait_for_api_condition(cx, |_| loaded.lock().unwrap().is_some());
    loaded.lock().unwrap().take().unwrap().unwrap();

    // Toolbar items sit in the toolbar row above the workbench, an icon-only
    // one included, and stay out of the status bar.
    let toolbar = bounds(native_window, "toolbar", cx).expect("the toolbar is laid out");
    let project = bounds(native_window, "status-item-project", cx).unwrap();
    let search = bounds(native_window, "status-item-search", cx).unwrap();
    let pane = bounds(native_window, "pane-1", cx).unwrap();
    assert!(toolbar.bottom() <= pane.top());
    assert!(project.right() <= search.left() && search.right() <= toolbar.right());
    assert_eq!(texts(&window, cx), (vec![], vec!["Ln 1".into()]));

    // Clicking one runs its command in the window.
    cx.update_window(native_window, |_, _, cx| {
        window.update(cx, |window, cx| window.focus_active_surface(cx))
    })
    .unwrap();
    cx.update(|cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string("untouched".into())));
    VisualTestContext::from_window(native_window, cx)
        .simulate_click(project.center(), Modifiers::default());
    wait_for_api_condition(cx, |cx| {
        cx.read_from_clipboard()
            .is_some_and(|item| item.text().as_deref() == Some("toolbar clicked"))
    });
}

const BADGE_AND_TITLE_SOURCE: &str = r##"
import { commands, windows, workbench } from "knot";
await workbench.registerStatusItem("project", {
  text: "knot", badge: { text: "KN", color: "project.color3" }, placement: "toolbar",
});
await workbench.registerStatusItem("only-badge", {
  text: "", badge: { text: "ZZ", color: "project.color0" }, placement: "toolbar", side: "right",
});
await commands.register("title.set", async () => {
  const [window] = await windows.list();
  await windows.setTitle("knot", { window: window.target });
});
await commands.register("accent.set", async () => {
  const [window] = await windows.list();
  await windows.setAccent("project.color2", { window: window.target });
});
await commands.register("title.clear", async () => {
  const [window] = await windows.list();
  await windows.setTitle(null, { window: window.target });
});
"##;

fn window_title(window: &Entity<KnotWindow>, cx: &mut TestAppContext) -> String {
    settle(cx);
    window.update(cx, |window, cx| window.window_title(cx))
}

#[gpui::test]
fn badges_paint_before_the_text_and_titles_compose_a_prefix_with_the_tab(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    let host = cx.update(install_host);
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    let (window, native_window) = product_window(document, model, cx);
    let key = ExtensionKey::new(ExtensionId::new(973), ExtensionLifecycleId::new(1));
    let loaded = Arc::new(Mutex::new(None));
    let result = loaded.clone();
    host.update(cx, |host, cx| {
        let execution = host.load_test_source(key, BADGE_AND_TITLE_SOURCE).unwrap();
        cx.spawn(async move |_, _| {
            *result.lock().unwrap() = Some(execution.await.map(|_| ()));
        })
        .detach();
    });
    wait_for_api_condition(cx, |_| loaded.lock().unwrap().is_some());
    loaded.lock().unwrap().take().unwrap().unwrap();

    // The pill sits before the item's text, and an item with only a badge shows.
    let item = bounds(native_window, "status-item-project", cx).unwrap();
    let badge = bounds(native_window, "status-badge-project", cx).expect("the badge is painted");
    assert!(badge.left() >= item.left() && badge.right() < item.right());
    assert!(bounds(native_window, "status-badge-only-badge", cx).is_some());

    // With no prefix the title is the active tab's.
    let tab = cx.read(|cx| documents.read(cx).get(document).unwrap().title().to_owned());
    assert_eq!(window_title(&window, cx), tab);
    run(&window, native_window, "title.set", cx);
    assert_eq!(window_title(&window, cx), format!("knot — {tab}"));
    run(&window, native_window, "title.clear", cx);
    assert_eq!(window_title(&window, cx), tab);

    // The accent tints the toolbar until the package unloads.
    let toolbar =
        |cx: &mut TestAppContext| window.update(cx, |window, cx| window.toolbar_background(cx));
    let plain = toolbar(cx);
    run(&window, native_window, "accent.set", cx);
    assert_ne!(toolbar(cx), plain);

    // Unloading the package clears its prefix and accent.
    run(&window, native_window, "title.set", cx);
    assert_eq!(window_title(&window, cx), format!("knot — {tab}"));
    host.update(cx, |host, cx| host.unload(key, cx)).unwrap();
    assert_eq!(window_title(&window, cx), tab);
    assert_eq!(toolbar(cx), plain);
}
