//! The application's notification store, shared by every window. The notices
//! and their history rules live in [`knot_model::notifications`]; windows
//! show their popups. A notice that asks for it is also posted to the
//! system's notification center while no Knot window is active.

use std::time::SystemTime;

use gpui::{App, BorrowAppContext as _, Global, SharedString, SystemNotification};

pub(crate) use knot_model::notifications::*;
use knot_model::status_bar::StatusCommand;

#[derive(Default)]
pub(crate) struct ApplicationNotifications(pub(crate) NotificationStore);

impl Global for ApplicationNotifications {}

/// The system notifications posted since a Knot window was last active.
struct SystemNotifications {
    /// Names this run in tags, since a notification can outlive the run that
    /// posted it.
    launch: uuid::Uuid,
    posted: Vec<SharedString>,
}

impl Default for SystemNotifications {
    fn default() -> Self {
        Self {
            launch: uuid::Uuid::new_v4(),
            posted: Vec::new(),
        }
    }
}

impl Global for SystemNotifications {}

/// Change the store, which redraws every window's popups and lets extensions
/// observe the new history.
pub(crate) fn update<R>(cx: &mut App, change: impl FnOnce(&mut NotificationStore) -> R) -> R {
    if !cx.has_global::<ApplicationNotifications>() {
        cx.set_global(ApplicationNotifications::default());
    }
    let result = cx.update_global::<ApplicationNotifications, _>(|notifications, _| {
        change(&mut notifications.0)
    });
    super::application_observation::changed(cx);
    result
}

/// Record a notice, post it to the system when it qualifies, and return its
/// ID.
pub(crate) fn raise(spec: NoticeSpec, cx: &mut App) -> u64 {
    let id = update(cx, |store| store.raise(spec, SystemTime::now()));
    let enabled = super::settings::boolean(super::settings::NOTIFICATIONS_SYSTEM, cx);
    let active = cx.active_window().is_some();
    let text = cx
        .global::<ApplicationNotifications>()
        .0
        .get(id)
        .and_then(|notice| notice.system_text(enabled, active));
    if let Some(text) = text {
        let system = cx.default_global::<SystemNotifications>();
        let tag = SharedString::from(format!("{}/{id}", system.launch));
        system.posted.push(tag.clone());
        cx.show_system_notification(SystemNotification {
            tag,
            title: text.title.into(),
            body: text.body.into(),
            actions: Vec::new(),
        });
    }
    id
}

/// Remove this run's system notifications, which the popups and the history
/// replace once a Knot window is active. The notices stay, so a click that
/// arrives after the activation it caused still finds its own.
pub(crate) fn withdraw_system(cx: &mut App) {
    for tag in std::mem::take(&mut cx.default_global::<SystemNotifications>().posted) {
        cx.dismiss_system_notification(&tag).detach();
    }
}

/// Mark read the notices whose system notification runs one of `commands`
/// when clicked.
pub(crate) fn mark_opening_read(commands: &[StatusCommand], cx: &mut App) {
    let ids = cx
        .try_global::<ApplicationNotifications>()
        .map(|notifications| notifications.0.unread_opening(commands))
        .unwrap_or_default();
    if !ids.is_empty() {
        update(cx, |store| store.mark_read(&ids));
    }
}

/// Mark the notice of the clicked system notification `tag` read and return
/// what the click opens; none when the notice is gone or from another run.
pub(crate) fn click_system(tag: &str, cx: &mut App) -> Option<SystemClick> {
    let (launch, id) = tag.split_once('/')?;
    if launch
        != cx
            .default_global::<SystemNotifications>()
            .launch
            .to_string()
    {
        return None;
    }
    let id = id.parse().ok()?;
    update(cx, |store| store.click_system(id))
}

/// An action that runs the command `name` without arguments.
pub(crate) fn action(title: &str, name: &str) -> NoticeAction {
    NoticeAction {
        title: title.into(),
        command: StatusCommand {
            name: name.into(),
            arguments: knot_protocol::CommandArgumentValue::Null,
        },
    }
}

/// Record a sticky `warning` notice for a configuration problem the user can
/// fix, with actions that open the personal configuration and the log. It has
/// no target, so every window shows it, and one raised before any window
/// exists pops up when the first opens.
pub(crate) fn raise_config_warning(message: String, cx: &mut App) -> u64 {
    raise(
        NoticeSpec {
            message,
            title: Some("Configuration warning".into()),
            severity: Severity::Warning,
            auto_dismiss: Some(false),
            actions: vec![
                action("Open Personal Configuration", "app.open-personal-config"),
                action("Open Log", "app.open-log"),
            ],
            target: None,
            source: "Knot".into(),
            system: None,
        },
        cx,
    )
}
