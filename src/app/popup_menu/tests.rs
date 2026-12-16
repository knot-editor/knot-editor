use std::{cell::RefCell, rc::Rc};

use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext, point};

use super::*;
use crate::test_support::settle;

#[test]
fn selection_skips_disabled_rows_and_wraps() {
    let enabled = [true, false, true, false];
    assert_eq!(step(&enabled, None, true), Some(0));
    assert_eq!(step(&enabled, None, false), Some(2));
    assert_eq!(step(&enabled, Some(0), true), Some(2));
    assert_eq!(step(&enabled, Some(2), true), Some(0));
    assert_eq!(step(&enabled, Some(0), false), Some(2));
    assert_eq!(step(&[false, false], None, true), None);
    assert_eq!(step(&[], None, true), None);
}

/// A view that opens a menu over a field that can take focus, and records
/// what the menu runs and when it closes.
struct Host {
    menu: Option<PopupMenu>,
    field: FocusHandle,
    log: Rc<RefCell<Vec<String>>>,
}

impl Host {
    fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let entry = |title: &str, disabled: bool| {
            let log = self.log.clone();
            let name = title.to_owned();
            MenuEntry::new(
                MenuRow {
                    icons: false,
                    checks: true,
                    checked: title == "One",
                    icon: None,
                    title: title.to_owned(),
                    keys: None,
                    disabled,
                    busy: false,
                },
                move |_| log.borrow_mut().push(name.clone()),
            )
        };
        let groups = vec![
            vec![entry("One", false), entry("Off", true)],
            vec![],
            vec![entry("Two", false)],
        ];
        self.menu = Some(PopupMenu::open(
            window,
            cx,
            point(px(20.), px(20.)),
            groups,
            None,
            |this: &mut Self, cx| {
                if this.menu.take().is_some() {
                    this.log.borrow_mut().push("closed".to_owned());
                    cx.notify();
                }
            },
        ));
        cx.notify();
    }
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .track_focus(&self.field)
            .when_some(self.menu.as_ref(), |host, menu| host.child(menu.element()))
    }
}

fn open_host(
    cx: &mut TestAppContext,
) -> (Entity<Host>, VisualTestContext, Rc<RefCell<Vec<String>>>) {
    let log = Rc::new(RefCell::new(Vec::new()));
    let window = cx.add_window({
        let log = log.clone();
        move |_, cx| Host {
            menu: None,
            field: cx.focus_handle(),
            log,
        }
    });
    let host = window.root(cx).unwrap();
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    // Focus events reach only an active window.
    visual.update(|window, _| window.activate_window());
    host.update_in(&mut visual, |host, window, cx| host.open(window, cx));
    settle(&mut visual);
    (host, visual, log)
}

fn press(host: &Entity<Host>, key: &str, visual: &mut VisualTestContext) -> bool {
    let keystroke = Keystroke::parse(key).unwrap();
    let taken = host.update(visual, |host, cx| {
        host.menu
            .as_ref()
            .is_some_and(|menu| menu.key_down(&keystroke, cx))
    });
    settle(visual);
    taken
}

#[gpui::test]
fn keys_select_enabled_rows_and_enter_runs_one_and_closes(cx: &mut TestAppContext) {
    let (host, mut visual, log) = open_host(cx);
    // The disabled row and the empty group's separator are skipped.
    assert!(press(&host, "down", &mut visual));
    assert!(press(&host, "down", &mut visual));
    assert!(!press(&host, "a", &mut visual));
    assert!(press(&host, "enter", &mut visual));
    assert_eq!(*log.borrow(), ["closed", "Two"]);
}

#[gpui::test]
fn a_click_runs_its_row_and_a_disabled_row_ignores_it(cx: &mut TestAppContext) {
    let (_, mut visual, log) = open_host(cx);
    let off = visual.debug_bounds("menu-row-Off").unwrap().center();
    visual.simulate_click(off, Modifiers::default());
    settle(&mut visual);
    assert!(log.borrow().is_empty());
    let one = visual.debug_bounds("menu-row-One").unwrap().center();
    visual.simulate_click(one, Modifiers::default());
    settle(&mut visual);
    assert_eq!(*log.borrow(), ["closed", "One"]);
}

#[gpui::test]
fn escape_closes_the_menu_without_running_a_row(cx: &mut TestAppContext) {
    let (host, mut visual, log) = open_host(cx);
    press(&host, "down", &mut visual);
    assert!(press(&host, "escape", &mut visual));
    assert_eq!(*log.borrow(), ["closed"]);
}

#[gpui::test]
fn a_click_outside_closes_the_menu(cx: &mut TestAppContext) {
    let (_, mut visual, log) = open_host(cx);
    let card = visual.debug_bounds("popup-menu").unwrap();
    let outside = point(card.right() + px(40.), card.bottom() + px(40.));
    visual.simulate_mouse_down(outside, MouseButton::Left, Modifiers::default());
    settle(&mut visual);
    assert_eq!(*log.borrow(), ["closed"]);
}

#[gpui::test]
fn losing_focus_closes_the_menu(cx: &mut TestAppContext) {
    let (host, mut visual, log) = open_host(cx);
    host.update_in(&mut visual, |host, window, cx| {
        host.field.focus(window, cx);
    });
    settle(&mut visual);
    assert_eq!(*log.borrow(), ["closed"]);
}

#[gpui::test]
fn a_separator_spans_the_rows(cx: &mut TestAppContext) {
    let (_, mut visual, _) = open_host(cx);
    let row = visual.debug_bounds("menu-row-Two").unwrap();
    let line = visual.debug_bounds("menu-separator").unwrap();
    assert!(line.size.height > px(0.));
    assert_eq!((line.left(), line.right()), (row.left(), row.right()));
}

#[gpui::test]
fn a_checked_row_draws_a_mark_and_the_gutter_aligns_the_others(cx: &mut TestAppContext) {
    let (_, mut visual, _) = open_host(cx);
    let on = visual.debug_bounds("menu-check-One").unwrap();
    let off = visual.debug_bounds("menu-unchecked-Two").unwrap();
    assert!(visual.debug_bounds("menu-check-Two").is_none());
    assert_eq!(on.size, off.size);
    assert_eq!(on.left(), off.left());
}
