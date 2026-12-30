//! Notification popups: which windows show a notice, how a popup ends, what
//! its actions run, and the settings that shape the stack.
use super::*;
use crate::app::{
    notifications::{
        self, ApplicationNotifications, NoticeAction, NoticeSpec, Severity, SystemDelivery,
    },
    settings::{
        ApplicationSettings, NOTIFICATIONS_MAX_VISIBLE, NOTIFICATIONS_POPUPS,
        NOTIFICATIONS_POSITION, NOTIFICATIONS_SYSTEM, NOTIFICATIONS_TIMEOUT, STATUS_BAR_VISIBLE,
    },
    status_bar::StatusCommand,
};
use crate::test_support::settle;
use std::time::Duration;

fn spec(message: &str, severity: Severity) -> NoticeSpec {
    NoticeSpec {
        message: message.into(),
        severity,
        source: "Knot".into(),
        ..NoticeSpec::default()
    }
}

fn raise(spec: NoticeSpec, cx: &mut TestAppContext) -> u64 {
    cx.update(|cx| notifications::raise(spec, cx))
}

fn set_setting(key: &str, value: serde_json::Value, cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.default_global::<ApplicationSettings>();
        cx.global_mut::<ApplicationSettings>()
            .0
            .set(key, value, crate::app::settings::SettingsScope::default())
            .unwrap();
    });
}

fn shown(window: &Entity<KnotWindow>, cx: &mut TestAppContext) -> Vec<u64> {
    settle(cx);
    cx.read(|cx| window.read(cx).notices.shown())
}

fn is_read(id: u64, cx: &mut TestAppContext) -> bool {
    cx.read(|cx| {
        cx.global::<ApplicationNotifications>()
            .0
            .get(id)
            .expect("the notice is in the history")
            .read
    })
}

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

fn click(
    native_window: gpui::AnyWindowHandle,
    point: gpui::Point<gpui::Pixels>,
    cx: &mut TestAppContext,
) {
    let mut window_cx = VisualTestContext::from_window(native_window, cx);
    window_cx.simulate_click(point, Modifiers::default());
}

fn new_window(
    documents: &Entity<DocumentCollection>,
    cx: &mut TestAppContext,
) -> (Entity<KnotWindow>, gpui::AnyWindowHandle) {
    let document = cx.update(|cx| create_untitled_document(documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    product_window(document, model, cx)
}

#[gpui::test]
fn a_notice_pops_up_in_the_windows_it_targets(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    let (first, first_native) = new_window(&documents, cx);
    let (second, _) = new_window(&documents, cx);
    let first_key = super::super::test_window_id(first_native);

    let everywhere = raise(spec("everywhere", Severity::Warning), cx);
    let only_first = raise(
        NoticeSpec {
            target: Some(first_key),
            ..spec("first only", Severity::Warning)
        },
        cx,
    );
    assert_eq!(shown(&first, cx), [only_first, everywhere]);
    assert_eq!(shown(&second, cx), [everywhere]);
    // History is application-wide either way.
    let recorded = cx.read(|cx| cx.global::<ApplicationNotifications>().0.notices().len());
    assert_eq!(recorded, 2);
}

#[gpui::test]
fn a_notice_raised_before_any_window_pops_up_when_one_opens(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    let id = raise(spec("early", Severity::Warning), cx);
    let (window, _) = new_window(&documents, cx);
    assert_eq!(shown(&window, cx), [id]);
}

#[gpui::test]
fn an_info_popup_times_out_and_leaves_its_notice_unread(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    let (window, native_window) = new_window(&documents, cx);
    set_setting(NOTIFICATIONS_TIMEOUT, serde_json::json!(5), cx);
    let info = raise(spec("info", Severity::Info), cx);
    let sticky = raise(spec("sticky", Severity::Warning), cx);
    assert_eq!(shown(&window, cx), [sticky, info]);
    assert!(bounds(native_window, "notice-1", cx).is_some());

    cx.executor().advance_clock(Duration::from_secs(4));
    assert_eq!(shown(&window, cx), [sticky, info]);
    cx.executor().advance_clock(Duration::from_millis(1100));
    assert_eq!(shown(&window, cx), [sticky]);
    // The card fades out before it leaves the stack.
    assert_eq!(cx.read(|cx| window.read(cx).notices.painted()), 2);
    cx.executor().advance_clock(Duration::from_millis(300));
    settle(cx);
    assert_eq!(cx.read(|cx| window.read(cx).notices.painted()), 1);
    assert!(!is_read(info, cx));
    assert!(!is_read(sticky, cx));
}

#[gpui::test]
fn pointing_at_the_stack_pauses_its_timers(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    let (window, native_window) = new_window(&documents, cx);
    set_setting(NOTIFICATIONS_TIMEOUT, serde_json::json!(5), cx);
    let id = raise(spec("info", Severity::Info), cx);
    let card = bounds(native_window, "notice-stack", cx).expect("the stack is painted");
    crate::app::web_view::assert_overlay(native_window, "notice-stack", cx);

    VisualTestContext::from_window(native_window, cx).simulate_mouse_move(
        card.center(),
        None,
        Modifiers::default(),
    );
    settle(cx);
    cx.executor().advance_clock(Duration::from_secs(30));
    assert_eq!(shown(&window, cx), [id]);

    VisualTestContext::from_window(native_window, cx).simulate_mouse_move(
        point(px(1.), px(1.)),
        None,
        Modifiers::default(),
    );
    settle(cx);
    cx.executor().advance_clock(Duration::from_secs(6));
    assert_eq!(shown(&window, cx), Vec::<u64>::new());
}

fn remaining(window: &Entity<KnotWindow>, id: u64, cx: &mut TestAppContext) -> Option<f32> {
    settle(cx);
    let now = cx.executor().now();
    cx.read(|cx| window.read(cx).notices.remaining(id, now))
}

fn point_at(
    native_window: gpui::AnyWindowHandle,
    position: gpui::Point<gpui::Pixels>,
    cx: &mut TestAppContext,
) {
    VisualTestContext::from_window(native_window, cx).simulate_mouse_move(
        position,
        None,
        Modifiers::default(),
    );
    settle(cx);
}

#[gpui::test]
fn the_countdown_ring_follows_the_timeout_and_stands_still_while_hovered(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    let (window, native_window) = new_window(&documents, cx);
    set_setting(NOTIFICATIONS_TIMEOUT, serde_json::json!(10), cx);
    let info = raise(spec("info", Severity::Info), cx);
    let sticky = raise(spec("sticky", Severity::Warning), cx);
    let stack = bounds(native_window, "notice-stack", cx).expect("the stack is painted");
    assert!(bounds(native_window, "notice-ring-1", cx).is_some());
    assert!(bounds(native_window, "notice-ring-2", cx).is_none());
    assert!(bounds(native_window, "notice-close-2", cx).is_some());
    assert_eq!(remaining(&window, sticky, cx), None);
    assert_eq!(remaining(&window, info, cx), Some(1.));

    cx.executor().advance_clock(Duration::from_secs(4));
    assert_eq!(remaining(&window, info, cx), Some(0.6));

    point_at(native_window, stack.center(), cx);
    cx.executor().advance_clock(Duration::from_secs(30));
    assert_eq!(remaining(&window, info, cx), Some(0.6));
    assert_eq!(shown(&window, cx), [sticky, info]);

    point_at(native_window, point(px(1.), px(1.)), cx);
    cx.executor().advance_clock(Duration::from_secs(3));
    assert_eq!(remaining(&window, info, cx), Some(0.3));
    cx.executor().advance_clock(Duration::from_millis(3100));
    assert_eq!(shown(&window, cx), [sticky]);
    assert_eq!(remaining(&window, info, cx), None);
}

#[gpui::test]
fn closing_a_popup_marks_its_notice_read_everywhere(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    let (first, first_native) = new_window(&documents, cx);
    let (second, _) = new_window(&documents, cx);
    let id = raise(spec("sticky", Severity::Error), cx);
    let close = bounds(first_native, "notice-close-1", cx).expect("the close button is painted");
    click(first_native, close.center(), cx);
    assert!(is_read(id, cx));
    assert_eq!(shown(&first, cx), Vec::<u64>::new());
    assert_eq!(shown(&second, cx), Vec::<u64>::new());
    // The notice stays in the history.
    assert_eq!(
        cx.read(|cx| cx.global::<ApplicationNotifications>().0.notices().len()),
        1
    );
}

#[gpui::test]
fn an_action_runs_its_command_in_the_popups_window_and_closes_it(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    let (window, native_window) = new_window(&documents, cx);
    let id = raise(
        NoticeSpec {
            actions: vec![NoticeAction {
                title: "Hide bar".into(),
                command: StatusCommand {
                    name: "workbench.toggle-status-bar".into(),
                    arguments: CommandArgumentValue::Null,
                },
            }],
            ..spec("sticky", Severity::Warning)
        },
        cx,
    );
    assert!(cx.read(|cx| crate::app::settings::boolean(STATUS_BAR_VISIBLE, cx)));
    let action = bounds(native_window, "notice-action-1-0", cx).expect("the action is painted");
    click(native_window, action.center(), cx);
    settle(cx);
    assert!(!cx.read(|cx| crate::app::settings::boolean(STATUS_BAR_VISIBLE, cx)));
    assert!(is_read(id, cx));
    assert_eq!(shown(&window, cx), Vec::<u64>::new());
}

#[gpui::test]
fn the_limit_collapses_older_popups_into_a_count(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    let (window, native_window) = new_window(&documents, cx);
    set_setting(NOTIFICATIONS_MAX_VISIBLE, serde_json::json!(2), cx);
    let ids = ["a", "b", "c", "d"].map(|message| raise(spec(message, Severity::Warning), cx));
    assert_eq!(shown(&window, cx), [ids[3], ids[2]]);
    assert_eq!(cx.read(|cx| window.read(cx).notices.more()), 2);
    assert!(bounds(native_window, "notice-more", cx).is_some());

    // Closing a card lets the next older one in.
    let close = bounds(native_window, "notice-close-4", cx).unwrap();
    click(native_window, close.center(), cx);
    assert_eq!(shown(&window, cx), [ids[2], ids[1]]);
    assert_eq!(cx.read(|cx| window.read(cx).notices.more()), 1);
}

#[gpui::test]
fn the_position_decides_the_corner_the_stack_grows_from(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    let (_, native_window) = new_window(&documents, cx);
    raise(spec("sticky", Severity::Warning), cx);
    let window_bounds = cx
        .update_window(native_window, |_, window, _| window.bounds())
        .unwrap();
    let corner = |position: &str, cx: &mut TestAppContext| {
        set_setting(NOTIFICATIONS_POSITION, serde_json::json!(position), cx);
        let card = bounds(native_window, "notice-stack", cx).unwrap();
        (
            card.center().x > window_bounds.center().x,
            card.center().y > window_bounds.center().y,
        )
    };
    assert_eq!(corner("bottomRight", cx), (true, true));
    assert_eq!(corner("bottomLeft", cx), (false, true));
    assert_eq!(corner("topRight", cx), (true, false));
    assert_eq!(corner("topLeft", cx), (false, false));
    let (_, below) = corner("topCenter", cx);
    assert!(!below);
}

#[gpui::test]
fn disabling_popups_records_notices_without_showing_them(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    let (window, native_window) = new_window(&documents, cx);
    set_setting(NOTIFICATIONS_POPUPS, serde_json::json!(false), cx);
    let id = raise(spec("quiet", Severity::Error), cx);
    assert_eq!(shown(&window, cx), Vec::<u64>::new());
    assert_eq!(cx.read(|cx| window.read(cx).notices.painted()), 0);
    assert!(!is_read(id, cx));

    // Turning them on shows what is still unread.
    set_setting(NOTIFICATIONS_POPUPS, serde_json::json!(true), cx);
    assert_eq!(shown(&window, cx), [id]);
    assert!(bounds(native_window, "notice-1", cx).is_some());
}

const EXTENSION_SOURCE: &str = r#"
import { commands, workbench } from "knot";
async function rejects(action, code) {
  try { await action(); } catch (error) { if (error.code === code) return; throw error; }
  throw new Error(`expected ${code}`);
}
let latest = [];
const observation = await workbench.observe((event) => {
  if (event.type === "notificationsChanged") latest = event.notifications;
});
await commands.register("notices.raise", async () => {
  const first = await workbench.showNotice({ message: "saved" });
  const second = await workbench.showNotice({
    title: "Careful",
    message: "check this",
    severity: "error",
    actions: [{ title: "Open Log", command: { name: "app.open-log" } }],
    target: observation.snapshot.windows[0].target,
  });
  await rejects(() => workbench.showNotice({ message: "x", target: {} }), "InvalidTarget");
  try { await workbench.showNotice({ message: "x", severity: "fatal" }); throw new Error("expected TypeError"); }
  catch (error) { if (!(error instanceof TypeError)) throw error; }
  await workbench.markNotificationsRead([first]);
  const third = await workbench.showNotice({ message: "gone" });
  await workbench.dismissNotification(third);
  await workbench.writeClipboardText(JSON.stringify({ first, second }));
});
await commands.register("notices.system", async () => {
  await workbench.showNotice({ message: "quiet" });
  await workbench.showNotice({ title: "Push", message: "rejected", system: true });
});
await commands.register("notices.clear", async () => workbench.clearNotifications());
"#;

#[gpui::test]
fn extensions_raise_read_dismiss_and_clear_notices(cx: &mut TestAppContext) {
    use knot_protocol::ExtensionKey;
    let documents = install_globals(cx);
    let host = cx.update(crate::app::extensions::host::install);
    let key = ExtensionKey::new(ExtensionId::new(713), ExtensionLifecycleId::new(1));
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
            .resolve("notices.clear")
            .is_ok()
    });
    let raised = dispatch_product_command(&window, native_window, "notices.raise", cx);
    assert_eq!(wait_for_command(raised, cx), CommandOutcome::Completed);
    let observed: serde_json::Value =
        serde_json::from_str(&transient::clipboard(cx).expect("the command reported")).unwrap();

    let (first, second) = (
        observed["first"].as_u64().unwrap(),
        observed["second"].as_u64().unwrap(),
    );
    cx.read(|cx| {
        let store = &cx.global::<ApplicationNotifications>().0;
        assert_eq!(store.notices().len(), 2);
        let saved = store.get(first).unwrap();
        assert!(saved.read && saved.auto_dismiss && saved.target.is_none());
        assert_eq!(saved.source, "Knot");
        let careful = store.get(second).unwrap();
        assert_eq!(careful.severity, Severity::Error);
        assert!(!careful.read && !careful.auto_dismiss);
        assert_eq!(careful.title.as_deref(), Some("Careful"));
        assert_eq!(careful.actions[0].command.name, "app.open-log");
        assert!(careful.target.is_some());
    });
    // Observers see the whole history after each change.
    settle(cx);
    let events = host.update(cx, |host, _| host.take_test_application_events());
    let history = events
        .iter()
        .rev()
        .find_map(|event| match &event.change {
            knot_protocol::ApplicationChange::NotificationsChanged { notifications } => {
                Some(notifications.clone())
            }
            _ => None,
        })
        .expect("a notificationsChanged event");
    assert_eq!(history.len(), 2);
    assert!(history[0].read && !history[1].read);
    assert_eq!(history[1].title.as_deref(), Some("Careful"));
    assert_eq!(history[1].actions[0].command, "app.open-log");
    assert_eq!(shown(&window, cx), [second]);

    // Clearing empties the history; the next notice starts a new one.
    let cleared = dispatch_product_command(&window, native_window, "notices.clear", cx);
    assert_eq!(wait_for_command(cleared, cx), CommandOutcome::Completed);
    cx.read(|cx| {
        assert!(
            cx.global::<ApplicationNotifications>()
                .0
                .notices()
                .is_empty()
        )
    });
    raise(spec("after", Severity::Info), cx);

    // Unloading the package leaves the history alone.
    host.update(cx, |host, cx| host.unload(key, cx).unwrap());
    settle(cx);
    cx.read(|cx| assert_eq!(cx.global::<ApplicationNotifications>().0.notices().len(), 1));
}

fn config_warnings(cx: &mut TestAppContext) -> Vec<notifications::Notice> {
    cx.read(|cx| cx.global::<ApplicationNotifications>().0.notices().to_vec())
}

fn assert_config_warning(notice: &notifications::Notice, message: &str) {
    assert!(notice.message.contains(message), "{}", notice.message);
    assert_eq!(notice.severity, Severity::Warning);
    assert!(!notice.auto_dismiss && notice.target.is_none() && !notice.read);
    let actions: Vec<_> = notice
        .actions
        .iter()
        .map(|action| action.command.name.as_str())
        .collect();
    assert_eq!(actions, ["app.open-personal-config", "app.open-log"]);
}

#[gpui::test]
fn a_setting_warning_raises_a_sticky_notice_that_waits_for_the_first_window(
    cx: &mut TestAppContext,
) {
    let documents = install_globals(cx);
    let host = cx.update(crate::app::extensions::host::install);
    host.update(cx, |host, cx| {
        host.report_setting_warning("Setting demo.flag: dropped the value".into(), cx)
    });
    let warnings = config_warnings(cx);
    assert_eq!(warnings.len(), 1);
    assert_config_warning(&warnings[0], "demo.flag");

    let (window, _) = new_window(&documents, cx);
    assert_eq!(shown(&window, cx), [warnings[0].id]);
}

#[gpui::test]
fn a_missing_font_family_raises_one_sticky_notice(cx: &mut TestAppContext) {
    install_globals(cx);
    for _ in 0..3 {
        cx.update(|cx| {
            crate::app::typography::report_replaced(
                "notice-test",
                "Knot Missing Test Family",
                || Some("Menlo".into()),
                cx,
            );
        });
        settle(cx);
    }
    let warnings = config_warnings(cx);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert_config_warning(&warnings[0], "Knot Missing Test Family");
}

#[gpui::test]
fn open_personal_configuration_opens_post_init(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(directory.path().join("post-init.js"), "// personal\n").unwrap();
    *crate::app::personal_config::TEST_ROOT.lock().unwrap() = Some(directory.path().to_path_buf());
    let mut filesystems = FileSystemProviderRegistry::default();
    filesystems
        .register(
            "file",
            Arc::new(
                knot_model::filesystem::LocalFileSystemProvider::unrestricted_with_scratch_trash(),
            ),
        )
        .unwrap();
    cx.set_global(ApplicationFileSystems(Arc::new(filesystems)));
    let (window, native_window) = operations::empty_product_window(&documents, cx);
    let execution = dispatch_product_command(
        &window,
        native_window,
        super::super::commands::OPEN_PERSONAL_CONFIG_COMMAND,
        cx,
    );
    assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
    *crate::app::personal_config::TEST_ROOT.lock().unwrap() = None;
    settle(cx);
    let texts = cx.read(|cx| {
        documents
            .read(cx)
            .documents()
            .map(|document| document.model().read(cx).text())
            .collect::<Vec<_>>()
    });
    assert!(texts.contains(&"// personal\n".to_string()), "{texts:?}");
}

/// A notice for `window` that asks for the system and hides the status bar
/// when clicked.
fn system_spec(window: Option<gpui::AnyWindowHandle>) -> NoticeSpec {
    NoticeSpec {
        title: Some("Build".into()),
        target: window.map(super::super::test_window_id),
        system: Some(SystemDelivery {
            command: Some(StatusCommand {
                name: "workbench.toggle-status-bar".into(),
                arguments: CommandArgumentValue::Null,
            }),
        }),
        ..spec("all green", Severity::Info)
    }
}

pub(super) fn activate(native_window: gpui::AnyWindowHandle, cx: &mut TestAppContext) {
    cx.update_window(native_window, |_, window, _| window.activate_window())
        .unwrap();
    settle(cx);
}

/// Leave Knot for another app.
pub(super) fn deactivate(cx: &mut TestAppContext) {
    if let Some(active) = cx.read(|cx| cx.active_window()) {
        VisualTestContext::from_window(active, cx).deactivate_window();
    }
    settle(cx);
}

fn delivered(cx: &TestAppContext) -> Vec<(String, String)> {
    cx.delivered_system_notifications()
        .into_iter()
        .map(|posted| (posted.title.into(), posted.body.into()))
        .collect()
}

pub(super) fn click_system(tag: gpui::SharedString, cx: &mut TestAppContext) {
    cx.simulate_system_notification_response(gpui::SystemNotificationResponse {
        tag,
        action_id: None,
    });
    settle(cx);
}

fn status_bar(cx: &TestAppContext) -> bool {
    cx.read(|cx| crate::app::settings::boolean(STATUS_BAR_VISIBLE, cx))
}

#[gpui::test]
fn only_an_inactive_knot_posts_the_notices_that_ask_for_it(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    cx.update(super::super::notifications::install_system);
    let (_, native_window) = new_window(&documents, cx);
    activate(native_window, cx);
    raise(system_spec(None), cx);
    assert!(delivered(cx).is_empty());

    deactivate(cx);
    raise(spec("not asked", Severity::Error), cx);
    set_setting(NOTIFICATIONS_SYSTEM, serde_json::json!(false), cx);
    raise(system_spec(None), cx);
    assert!(delivered(cx).is_empty());

    set_setting(NOTIFICATIONS_SYSTEM, serde_json::json!(true), cx);
    set_setting(NOTIFICATIONS_POPUPS, serde_json::json!(false), cx);
    raise(system_spec(None), cx);
    assert_eq!(delivered(cx), [("Build".into(), "all green".into())]);
}

#[gpui::test]
fn activating_any_window_withdraws_the_system_notifications(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    cx.update(super::super::notifications::install_system);
    let (_, first) = new_window(&documents, cx);
    let (_, second) = new_window(&documents, cx);
    activate(first, cx);
    deactivate(cx);
    let ids = [
        raise(system_spec(Some(first)), cx),
        raise(system_spec(None), cx),
    ];
    assert_eq!(delivered(cx).len(), 2);
    activate(second, cx);
    assert!(delivered(cx).is_empty());
    assert!(ids.iter().all(|id| !is_read(*id, cx)));
}

#[gpui::test]
fn a_system_click_opens_the_notices_window_even_after_withdrawal(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    cx.update(super::super::notifications::install_system);
    let (_, first) = new_window(&documents, cx);
    let (_, second) = new_window(&documents, cx);
    activate(first, cx);
    activate(second, cx);

    for returns_first in [false, true] {
        deactivate(cx);
        let bar = status_bar(cx);
        let id = raise(system_spec(Some(first)), cx);
        let tag = cx.delivered_system_notifications()[0].tag.clone();
        if returns_first {
            activate(second, cx);
            assert!(delivered(cx).is_empty());
        }
        click_system(tag, cx);
        assert_eq!(cx.read(|cx| cx.active_window()), Some(first));
        assert!(is_read(id, cx));
        assert_ne!(status_bar(cx), bar);
        assert!(delivered(cx).is_empty());
    }
}

#[gpui::test]
fn a_system_click_without_its_window_or_notice_only_shows_the_last_window(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    cx.update(super::super::notifications::install_system);
    let (_, last) = new_window(&documents, cx);
    let (closing, closing_native) = new_window(&documents, cx);
    activate(last, cx);
    deactivate(cx);
    let id = raise(system_spec(Some(closing_native)), cx);
    let tag = cx.delivered_system_notifications()[0].tag.clone();
    cx.update_window(closing_native, |_, window, _| window.remove_window())
        .unwrap();
    drop(closing);
    settle(cx);
    let bar = status_bar(cx);
    click_system(tag, cx);
    assert_eq!(cx.read(|cx| cx.active_window()), Some(last));
    assert!(is_read(id, cx));

    // A leftover of an earlier run never names a notice of this one.
    deactivate(cx);
    let id = raise(system_spec(None), cx);
    click_system(format!("earlier-run/{id}").into(), cx);
    assert_eq!(cx.read(|cx| cx.active_window()), Some(last));
    assert!(!is_read(id, cx));
    assert_eq!(status_bar(cx), bar);
}

#[gpui::test]
fn an_extension_notice_reaches_the_system_only_when_it_asks(cx: &mut TestAppContext) {
    use knot_protocol::ExtensionKey;
    let documents = install_globals(cx);
    cx.update(super::super::notifications::install_system);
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
            .resolve("notices.clear")
            .is_ok()
    });
    activate(native_window, cx);
    deactivate(cx);
    let raised = dispatch_product_command(&window, native_window, "notices.system", cx);
    assert_eq!(wait_for_command(raised, cx), CommandOutcome::Completed);
    assert_eq!(delivered(cx), [("Push".into(), "rejected".into())]);
}
