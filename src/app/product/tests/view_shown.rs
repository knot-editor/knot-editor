//! `onDidChangeShown` tells a package which windows show its tool window.
use super::*;
use crate::test_support::settle;
use knot_protocol::ExtensionKey;

/// The listeners log `<name><window>:<shown>` for each call, and the log goes
/// to the clipboard after each entry. `shown.other` takes the tool's slot.
const SOURCE: &str = r#"
import { commands, workbench } from "knot";
let gate = null;
const seen = [];
const log = [];
const tool = (id, placement) => workbench.registerView({ id, title: id, content: { kind: "layout" }, placement });
const listener = (name) => async ({ window, shown }) => {
  if (!seen.includes(window)) seen.push(window);
  log.push(`${name}${seen.indexOf(window)}:${shown}`);
  await workbench.writeClipboardText(log.join(" "));
  if (gate !== null) await gate.promise;
};
const view = await tool("shown.tool", { location: "rightTop" });
await tool("shown.other", { location: "rightTop", visible: false });
const refused = [
  await tool("shown.center", { location: "emptyCenter" }),
  await workbench.registerView({
    id: "shown.embedded", title: "Embedded", embedded: true, content: { kind: "tree", provider: { getChildren: () => [] } },
  }),
];
for (const view of refused) {
  try {
    await view.onDidChangeShown(() => {});
    throw new Error("not a tool window");
  } catch (error) {
    if (error.code !== "ContentKindMismatch") throw error;
  }
}
const listening = await view.onDidChangeShown(listener("a"));
const command = (name, run) => commands.register(`shown.${name}`, run);
await command("hold", async () => { gate = Promise.withResolvers(); });
await command("release", async () => { gate.resolve(); gate = null; });
await command("listen-again", () => view.onDidChangeShown(listener("b")));
await command("stop-listening", () => listening[Symbol.asyncDispose]());
"#;

fn start(cx: &mut TestAppContext) -> (Entity<KnotWindow>, gpui::AnyWindowHandle) {
    install_globals(cx);
    cx.update(super::super::bind_product_keys);
    let host = cx.update(super::super::super::extensions::host::install);
    let window = open(cx);
    let key = ExtensionKey::new(ExtensionId::new(994), ExtensionLifecycleId::new(1));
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
    window
}

fn open(cx: &mut TestAppContext) -> (Entity<KnotWindow>, gpui::AnyWindowHandle) {
    let documents = cx.read(|cx| {
        cx.global::<crate::app::documents::ApplicationDocuments>()
            .0
            .clone()
    });
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    product_window(document, model, cx)
}

fn run(
    (window, native): &(Entity<KnotWindow>, gpui::AnyWindowHandle),
    name: &'static str,
    cx: &mut TestAppContext,
) {
    let execution = dispatch_product_command(window, *native, name, cx);
    assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
    settle(cx);
}

fn set_shown(
    (window, _): &(Entity<KnotWindow>, gpui::AnyWindowHandle),
    tool: &str,
    shown: bool,
    cx: &mut TestAppContext,
) {
    window.update(cx, |window, cx| {
        assert!(window.set_contributed_view_visible(tool, shown, cx));
    });
    settle(cx);
}

fn wait_for_log(expected: &str, cx: &mut TestAppContext) {
    let mut last = String::new();
    wait_for_api_condition(cx, |cx| {
        let log = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .unwrap_or_default();
        if log != last {
            eprintln!("logged {log:?}, expecting {expected:?}");
            last = log;
        }
        last == expected
    });
}

#[gpui::test]
fn a_tool_window_reports_where_it_is_shown_from_the_start(cx: &mut TestAppContext) {
    let window = start(cx);
    wait_for_log("a0:true", cx);
    set_shown(&window, "shown.tool", false, cx);
    wait_for_log("a0:true a0:false", cx);
    // The stripe button, then another tool window taking the slot.
    window.0.update(cx, |window, cx| {
        window.toggle_tool("shown.tool", cx);
        cx.notify();
    });
    wait_for_log("a0:true a0:false a0:true", cx);
    set_shown(&window, "shown.other", true, cx);
    wait_for_log("a0:true a0:false a0:true a0:false", cx);
}

#[gpui::test]
fn each_window_is_reported_and_a_later_listener_starts_from_the_windows_showing_it(
    cx: &mut TestAppContext,
) {
    let first = start(cx);
    wait_for_log("a0:true", cx);
    let second = open(cx);
    wait_for_log("a0:true a1:true", cx);
    set_shown(&first, "shown.tool", false, cx);
    wait_for_log("a0:true a1:true a0:false", cx);
    run(&second, "shown.listen-again", cx);
    wait_for_log("a0:true a1:true a0:false b1:true", cx);
    run(&second, "shown.stop-listening", cx);
    set_shown(&first, "shown.tool", true, cx);
    wait_for_log("a0:true a1:true a0:false b1:true b0:true", cx);
}

#[gpui::test]
fn a_slow_listener_hears_only_of_the_state_it_ends_in(cx: &mut TestAppContext) {
    let window = start(cx);
    wait_for_log("a0:true", cx);
    run(&window, "shown.hold", cx);
    set_shown(&window, "shown.tool", false, cx);
    wait_for_log("a0:true a0:false", cx);
    set_shown(&window, "shown.tool", true, cx);
    set_shown(&window, "shown.tool", false, cx);
    run(&window, "shown.release", cx);
    // Hidden as before, so the next call is for the window showing it again.
    set_shown(&window, "shown.tool", true, cx);
    wait_for_log("a0:true a0:false a0:true", cx);
}
