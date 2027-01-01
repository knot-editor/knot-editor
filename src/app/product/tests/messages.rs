//! Transient messages: which window shows one, how it ends, and where the
//! status bar paints it.
use super::*;
use crate::app::settings::{
    ApplicationSettings, MESSAGES_PLACEMENT, MESSAGES_TIMEOUT, STATUS_BAR_VISIBLE,
};
use crate::test_support::{advance, settle};
use std::time::Duration;

fn set_setting(key: &str, value: serde_json::Value, cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.default_global::<ApplicationSettings>();
        cx.global_mut::<ApplicationSettings>()
            .0
            .set(key, value, crate::app::settings::SettingsScope::default())
            .unwrap();
    });
}

fn new_window(
    documents: &Entity<DocumentCollection>,
    cx: &mut TestAppContext,
) -> (Entity<KnotWindow>, gpui::AnyWindowHandle) {
    let document = cx.update(|cx| create_untitled_document(documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    product_window(document, model, cx)
}

fn show(window: &Entity<KnotWindow>, text: &str, cx: &mut TestAppContext) {
    window.update(cx, |window, cx| window.show_message(text.into(), cx));
    settle(cx);
}

fn current(window: &Entity<KnotWindow>, cx: &mut TestAppContext) -> Option<String> {
    settle(cx);
    cx.read(|cx| window.read(cx).message.current().map(str::to_owned))
}

fn painted_as(
    selector: &'static str,
    native_window: gpui::AnyWindowHandle,
    cx: &mut TestAppContext,
) -> bool {
    settle(cx);
    cx.update_window(native_window, |_, window, cx| window.draw(cx).clear(cx))
        .unwrap();
    VisualTestContext::from_window(native_window, cx)
        .debug_bounds(selector)
        .is_some()
}

fn painted(native_window: gpui::AnyWindowHandle, cx: &mut TestAppContext) -> bool {
    painted_as("status-message", native_window, cx)
}

fn pill_painted(native_window: gpui::AnyWindowHandle, cx: &mut TestAppContext) -> bool {
    painted_as("editor-message", native_window, cx)
}

#[gpui::test]
fn a_message_replaces_the_current_one_and_hides_after_its_timeout(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    let (window, native_window) = new_window(&documents, cx);
    set_setting(MESSAGES_TIMEOUT.key(), serde_json::json!(5), cx);
    set_setting(MESSAGES_PLACEMENT.key(), serde_json::json!("statusBar"), cx);
    show(&window, "first", cx);
    assert!(painted(native_window, cx));

    advance(cx, Duration::from_secs(3));
    show(&window, "second", cx);
    // The first message's timeout passes without hiding its replacement.
    advance(cx, Duration::from_secs(3));
    assert_eq!(current(&window, cx).as_deref(), Some("second"));
    advance(cx, Duration::from_secs(3));
    assert_eq!(current(&window, cx), None);
    assert!(!painted(native_window, cx));
}

#[gpui::test]
fn the_message_shows_in_the_window_that_received_it(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    let (first, first_native) = new_window(&documents, cx);
    let (second, second_native) = new_window(&documents, cx);
    set_setting(MESSAGES_PLACEMENT.key(), serde_json::json!("statusBar"), cx);
    show(&second, "only here", cx);
    assert_eq!(current(&first, cx), None);
    assert!(!painted(first_native, cx));
    assert!(painted(second_native, cx));
}

#[gpui::test]
fn off_shows_nothing_and_a_hidden_status_bar_paints_nothing(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    let (window, native_window) = new_window(&documents, cx);
    set_setting(MESSAGES_PLACEMENT.key(), serde_json::json!("off"), cx);
    show(&window, "quiet", cx);
    assert_eq!(current(&window, cx), None);
    assert!(!painted(native_window, cx));

    set_setting(MESSAGES_PLACEMENT.key(), serde_json::json!("statusBar"), cx);
    show(&window, "loud", cx);
    assert!(painted(native_window, cx));
    set_setting(STATUS_BAR_VISIBLE.key(), serde_json::json!(false), cx);
    assert!(!painted(native_window, cx));
}

#[gpui::test]
fn editor_placement_paints_the_pill_and_not_the_slot(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    let (window, native_window) = new_window(&documents, cx);
    // The pill is the default.
    show(&window, "hello", cx);
    assert!(pill_painted(native_window, cx));
    assert!(!painted(native_window, cx));

    // A placement change moves the shown message.
    set_setting(MESSAGES_PLACEMENT.key(), serde_json::json!("statusBar"), cx);
    assert!(painted(native_window, cx));
    assert!(!pill_painted(native_window, cx));
    set_setting(MESSAGES_PLACEMENT.key(), serde_json::json!("editor"), cx);
    assert!(pill_painted(native_window, cx));
    assert!(!painted(native_window, cx));

    // The pill does not depend on the status bar.
    set_setting(STATUS_BAR_VISIBLE.key(), serde_json::json!(false), cx);
    assert!(pill_painted(native_window, cx));
    set_setting(STATUS_BAR_VISIBLE.key(), serde_json::json!(true), cx);
    assert!(pill_painted(native_window, cx));
    assert!(!painted(native_window, cx));

    set_setting(MESSAGES_PLACEMENT.key(), serde_json::json!("off"), cx);
    assert!(!pill_painted(native_window, cx));
}

const EXTENSION_SOURCE: &str = r#"
import { commands, workbench } from "knot";
async function rejects(action, code) {
  try { await action(); } catch (error) { if (error.code === code) return; throw error; }
  throw new Error(`expected ${code}`);
}
const observation = await workbench.observe(() => {});
await commands.register("messages.show", async () => {
  await workbench.showMessage("default");
  await workbench.showMessage("targeted", { target: observation.snapshot.windows[0].target });
  await rejects(() => workbench.showMessage("x", { target: {} }), "InvalidTarget");
  try { await workbench.showMessage(1); throw new Error("expected TypeError"); }
  catch (error) { if (!(error instanceof TypeError)) throw error; }
  await workbench.writeClipboardText("done");
});
"#;

#[gpui::test]
fn extensions_show_a_message_in_the_active_or_a_targeted_window(cx: &mut TestAppContext) {
    use knot_protocol::ExtensionKey;
    let documents = install_globals(cx);
    let host = cx.update(crate::app::extensions::host::install);
    let key = ExtensionKey::new(ExtensionId::new(714), ExtensionLifecycleId::new(1));
    let (window, native_window) = new_window(&documents, cx);
    host.update(cx, |host, cx| {
        let execution = host.load_test_source(key, EXTENSION_SOURCE).unwrap();
        cx.spawn(async move |_, _| {
            execution.await.unwrap();
        })
        .detach();
    });
    wait_for_api_condition(cx, |cx| {
        cx.global::<ApplicationProductCommands>()
            .0
            .read(cx)
            .catalog()
            .borrow()
            .resolve("messages.show")
            .is_ok()
    });
    let shown = dispatch_product_command(&window, native_window, "messages.show", cx);
    assert_eq!(wait_for_command(shown, cx), CommandOutcome::Completed);
    assert_eq!(current(&window, cx).as_deref(), Some("targeted"));
    assert_eq!(
        transient::clipboard(cx).as_deref(),
        Some("done"),
        "the command ran to its end"
    );
    cx.read(|cx| {
        assert!(
            cx.try_global::<crate::app::notifications::ApplicationNotifications>()
                .is_none_or(|store| store.0.notices().is_empty())
        )
    });
}
