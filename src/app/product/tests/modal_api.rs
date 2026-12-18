//! `workbench.openModal`: a package's modal, its handle, and its lifecycle.

use super::*;
use crate::app::product::Focus;
use crate::test_support::settle;

const SOURCE: &str = r#"
import { buffers, commands, workbench } from "knot";
const expectCode = async (operation, code) => {
  try { await operation(); } catch (error) { if (error.code === code) return; throw error; }
  throw new Error(`expected ${code}`);
};
let modal;
let buffer;
const layout = (label) => ({
  type: "column",
  children: [
    { type: "editor", buffer, key: "name", frame: true, focused: true },
    { type: "controls", items: [
      { type: "label", text: label },
      { type: "button", label: "Cancel", command: "modal.close" },
    ] },
  ],
});
await commands.register("form.open", async (context) => {
  buffer = await buffers.create({ text: "" });
  modal = await workbench.openModal(context.target.windowTarget, {
    title: "Form", width: { pixels: 360 }, layout: layout("First"),
  });
  modal.onDidClose((event) => workbench.writeClipboardText(`closed:${event.reason}`));
});
await commands.register("form.open-again", async (context) => {
  await expectCode(() => workbench.openModal(context.target.windowTarget, { title: "Two", layout: layout("Two") }),
    "OperationInProgress");
  await expectCode(() => modal.update({ layout: { type: "row", children: [] } }), "InvalidTarget");
});
await commands.register("form.update", async () => {
  await modal.update({ title: "Renamed", layout: layout("Second") });
});
await commands.register("form.close", async () => { await modal.close(); });
await commands.register("form.invalid", async (context) => {
  try { await workbench.openModal(context.target.windowTarget, { title: 1, layout: layout("x") }); throw new Error("accepted"); }
  catch (error) { if (!(error instanceof TypeError)) throw error; }
});
await commands.register("form.ready", async () => {});
"#;

fn clipboard(cx: &gpui::App) -> String {
    cx.read_from_clipboard()
        .and_then(|item| item.text())
        .unwrap_or_default()
}

fn modal_open(window: &Entity<KnotWindow>, cx: &TestAppContext) -> bool {
    cx.read(|cx| window.read(cx).modal_view().is_some())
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

fn setup(
    cx: &mut TestAppContext,
) -> (
    Entity<KnotWindow>,
    gpui::AnyWindowHandle,
    Entity<crate::app::extensions::host::ProductExtensionHost>,
    knot_protocol::ExtensionKey,
) {
    use knot_protocol::{ExtensionId, ExtensionKey, ExtensionLifecycleId};
    let documents = install_globals(cx);
    cx.update(crate::app::commands::keymaps::install);
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    let (window, native_window) = product_window(document, model, cx);
    cx.update_window(native_window, |_, native_window, _| {
        native_window.activate_window()
    })
    .unwrap();
    let host = cx.update(crate::app::extensions::host::install);
    let key = ExtensionKey::new(ExtensionId::new(733), ExtensionLifecycleId::new(1));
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
            .resolve("form.ready")
            .is_ok()
    });
    (window, native_window, host, key)
}

#[gpui::test]
fn a_package_opens_updates_and_closes_a_modal(cx: &mut TestAppContext) {
    let (window, native_window, _, _) = setup(cx);
    run(&window, native_window, "form.open", cx);
    assert!(modal_open(&window, cx));
    assert_eq!(cx.read(|cx| window.read(cx).focus), Focus::Modal);

    // The modal's views are in the snapshot, and its focused one is focused.
    let info = super::composite::info(&window, cx);
    let modal = info.modal.expect("the snapshot holds the modal");
    assert_eq!(modal.children[0].kind, "editor");
    assert_eq!(
        info.focused_view.map(|view| view.view),
        Some(modal.children[0].target.view.clone())
    );

    // A window holds one modal, and a package's update can't empty it.
    run(&window, native_window, "form.open-again", cx);
    run(&window, native_window, "form.update", cx);
    assert!(modal_open(&window, cx));
    let info = super::composite::info(&window, cx);
    let kinds: Vec<_> = info
        .modal
        .unwrap()
        .children
        .into_iter()
        .map(|child| child.kind)
        .collect();
    assert_eq!(kinds[0], "editor");

    // A command that closes the modal it ran in ends with its target.
    let execution = dispatch_product_command(&window, native_window, "form.close", cx);
    assert_eq!(
        wait_for_command(execution, cx),
        CommandOutcome::InvalidTarget
    );
    settle(cx);
    assert!(!modal_open(&window, cx));
    assert!(super::composite::info(&window, cx).modal.is_none());
    assert_eq!(cx.read(|cx| window.read(cx).focus), Focus::Workbench);
}

#[gpui::test]
fn knot_closing_a_modal_tells_the_package_why(cx: &mut TestAppContext) {
    let (window, native_window, _, _) = setup(cx);
    run(&window, native_window, "form.open", cx);
    let dialog = cx.read(|cx| window.read(cx).modal_window()).unwrap();
    cx.simulate_keystrokes(dialog, "escape");
    settle(cx);
    wait_for_api_condition(cx, |cx| clipboard(cx) == "closed:escape");

    run(&window, native_window, "form.open", cx);
    let closed = window.update(cx, |window, cx| {
        window.close_modal(crate::app::product::ModalClose::Command, cx)
    });
    assert!(closed);
    settle(cx);
    wait_for_api_condition(cx, |cx| clipboard(cx) == "closed:command");
}

#[gpui::test]
fn unloading_the_package_closes_its_modal(cx: &mut TestAppContext) {
    let (window, native_window, host, key) = setup(cx);
    run(&window, native_window, "form.open", cx);
    assert!(modal_open(&window, cx));
    host.update(cx, |host, cx| host.unload(key, cx).unwrap());
    settle(cx);
    assert!(!modal_open(&window, cx));
}

#[gpui::test]
fn an_invalid_title_is_a_type_error(cx: &mut TestAppContext) {
    let (window, native_window, _, _) = setup(cx);
    run(&window, native_window, "form.invalid", cx);
    assert!(!modal_open(&window, cx));
}
