use std::time::{Duration, SystemTime};

use super::*;

fn spec(message: &str) -> NoticeSpec {
    NoticeSpec {
        message: message.into(),
        source: "Knot".into(),
        ..NoticeSpec::default()
    }
}

fn at(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)
}

fn messages(popups: &Popups) -> Vec<&str> {
    popups
        .shown
        .iter()
        .map(|notice| notice.message.as_str())
        .collect()
}

#[test]
fn history_keeps_the_last_hundred_notices() {
    let mut store = NotificationStore::default();
    for index in 0..HISTORY_LIMIT + 5 {
        store.raise(spec(&index.to_string()), at(index as u64));
    }
    assert_eq!(store.notices().len(), HISTORY_LIMIT);
    assert_eq!(store.notices()[0].message, "5");
    assert_eq!(store.notices()[HISTORY_LIMIT - 1].message, "104");
}

#[test]
fn auto_dismiss_defaults_to_info_only() {
    let mut store = NotificationStore::default();
    let mut raise = |severity, auto_dismiss| {
        let id = store.raise(
            NoticeSpec {
                severity,
                auto_dismiss,
                ..spec("m")
            },
            at(0),
        );
        store.get(id).unwrap().auto_dismiss
    };
    assert!(raise(Severity::Info, None));
    assert!(!raise(Severity::Warning, None));
    assert!(!raise(Severity::Error, None));
    assert!(!raise(Severity::Info, Some(false)));
    assert!(raise(Severity::Error, Some(true)));
}

#[test]
fn read_state_follows_marking_and_closes_popups() {
    let mut store = NotificationStore::default();
    let first = store.raise(spec("first"), at(0));
    let second = store.raise(spec("second"), at(1));
    assert_eq!(store.unread(), 2);
    assert!(store.mark_read(&[first]));
    assert!(!store.mark_read(&[first]));
    assert_eq!(store.unread(), 1);
    assert_eq!(messages(&store.popups("w", 5)), ["second"]);
    assert!(store.mark_all_read());
    assert!(!store.mark_all_read());
    assert_eq!(store.unread(), 0);
    assert!(store.get(second).unwrap().read);
    assert_eq!(store.popups("w", 5), Popups::default());
}

#[test]
fn dismissing_and_clearing_remove_notices_from_history() {
    let mut store = NotificationStore::default();
    let first = store.raise(spec("first"), at(0));
    store.raise(spec("second"), at(1));
    assert!(store.dismiss(first));
    assert!(!store.dismiss(first));
    assert_eq!(store.notices().len(), 1);
    assert!(store.clear());
    assert!(!store.clear());
    assert!(store.notices().is_empty());
}

#[test]
fn a_targeted_notice_pops_up_only_in_its_window() {
    let mut store = NotificationStore::default();
    store.raise(spec("everywhere"), at(0));
    store.raise(
        NoticeSpec {
            target: Some("w1".into()),
            ..spec("here")
        },
        at(1),
    );
    assert_eq!(messages(&store.popups("w1", 5)), ["here", "everywhere"]);
    assert_eq!(messages(&store.popups("w2", 5)), ["everywhere"]);
    assert_eq!(store.notices().len(), 2);
}

#[test]
fn hiding_a_popup_is_per_window_and_leaves_the_notice_unread() {
    let mut store = NotificationStore::default();
    let id = store.raise(spec("m"), at(0));
    assert!(store.hide_popup(id, "w1"));
    assert!(!store.hide_popup(id, "w1"));
    assert!(!store.hide_popup(99, "w1"));
    assert_eq!(store.popups("w1", 5), Popups::default());
    assert_eq!(messages(&store.popups("w2", 5)), ["m"]);
    assert!(!store.get(id).unwrap().read);
    assert_eq!(store.unread(), 1);
}

#[test]
fn popups_stop_at_the_limit_and_count_the_rest() {
    let mut store = NotificationStore::default();
    for message in ["a", "b", "c", "d", "e"] {
        store.raise(spec(message), at(0));
    }
    let popups = store.popups("w", 3);
    assert_eq!(messages(&popups), ["e", "d", "c"]);
    assert_eq!(popups.more, 2);
    assert_eq!(store.popups("w", 0).more, 5);
    assert_eq!(store.popups("w", 9).more, 0);
}

#[test]
fn positions_parse_and_fall_back_to_the_bottom_right() {
    assert_eq!(Position::parse("topCenter"), Position::TopCenter);
    assert_eq!(Position::parse("bottomLeft"), Position::BottomLeft);
    assert_eq!(Position::parse("middle"), Position::BottomRight);
    assert!(Position::parse("topLeft").is_top());
    assert!(!Position::parse("bottomRight").is_top());
}

#[test]
fn observed_info_carries_the_notice_as_data() {
    let mut store = NotificationStore::default();
    let id = store.raise(
        NoticeSpec {
            message: "Disk full".into(),
            title: Some("Save failed".into()),
            severity: Severity::Error,
            actions: vec![NoticeAction {
                title: "Open Log".into(),
                command: StatusCommand {
                    name: "app.open-log".into(),
                    arguments: knot_protocol::CommandArgumentValue::Null,
                },
            }],
            target: Some("window-1".into()),
            source: "@knot/explorer".into(),
            ..NoticeSpec::default()
        },
        at(3),
    );
    let info = store.get(id).unwrap().info();
    assert_eq!(info.severity, "error");
    assert!(!info.auto_dismiss);
    assert_eq!(info.time, 3000);
    assert_eq!(info.actions[0].command, "app.open-log");
    assert_eq!(info.target.unwrap().window, "window-1");
    assert!(!info.read);
}

#[test]
fn only_a_notice_that_asks_reaches_the_system_while_knot_is_inactive() {
    let mut store = NotificationStore::default();
    let asking = store.raise(
        NoticeSpec {
            system: Some(SystemDelivery::default()),
            ..spec("asking")
        },
        at(0),
    );
    let silent = store.raise(spec("silent"), at(0));
    let asking = store.get(asking).unwrap();
    assert!(asking.system_text(true, false).is_some());
    assert_eq!(asking.system_text(true, true), None);
    assert_eq!(asking.system_text(false, false), None);
    assert_eq!(store.get(silent).unwrap().system_text(true, false), None);
}

#[test]
fn system_text_is_titled_by_the_notice_or_its_source() {
    let mut store = NotificationStore::default();
    let mut text = |title: Option<&str>| {
        let id = store.raise(
            NoticeSpec {
                title: title.map(Into::into),
                system: Some(SystemDelivery::default()),
                ..spec("all green")
            },
            at(0),
        );
        let text = store.get(id).unwrap().system_text(true, false).unwrap();
        (text.title, text.body)
    };
    assert_eq!(text(Some("Build")), ("Build".into(), "all green".into()));
    assert_eq!(text(None), ("Knot".into(), "all green".into()));
}

#[test]
fn a_system_click_marks_its_notice_read_and_names_what_to_open() {
    let mut store = NotificationStore::default();
    let command = StatusCommand {
        name: "terminal.show".into(),
        arguments: knot_protocol::CommandArgumentValue::Null,
    };
    let id = store.raise(
        NoticeSpec {
            target: Some("w1".into()),
            system: Some(SystemDelivery {
                command: Some(command.clone()),
            }),
            ..spec("m")
        },
        at(0),
    );
    let click = SystemClick {
        window: Some("w1".into()),
        command: Some(command),
    };
    assert_eq!(store.click_system(id), Some(click));
    assert!(store.get(id).unwrap().read);
    store.dismiss(id);
    assert_eq!(store.click_system(id), None);
}

#[test]
fn unread_notices_are_found_by_what_their_click_runs() {
    let mut store = NotificationStore::default();
    let show = |terminal: f64| StatusCommand {
        name: "terminal.show".into(),
        arguments: knot_protocol::CommandArgumentValue::Number(terminal),
    };
    let mut raise = |command: Option<StatusCommand>| {
        store.raise(
            NoticeSpec {
                system: Some(SystemDelivery { command }),
                ..spec("m")
            },
            at(0),
        )
    };
    let first = raise(Some(show(1.)));
    let read = raise(Some(show(1.)));
    let second = raise(Some(show(2.)));
    raise(Some(show(3.)));
    raise(None);
    store.mark_read(&[read]);
    assert_eq!(store.unread_opening(&[show(1.), show(2.)]), [first, second]);
    assert!(store.unread_opening(&[]).is_empty());
}

#[test]
fn severity_names_round_trip() {
    for severity in [Severity::Info, Severity::Warning, Severity::Error] {
        assert_eq!(
            knot_protocol::arguments::decode_test_value(&severity.name().into()),
            Ok(severity)
        );
    }
}
