//! Activation of windows whose native window is still opening.
use super::super::launch::{open_product_window_with, show_native_window};
use super::super::{active_window, windows_by_activation};
use super::*;
use crate::app::product::driver::headless::HeadlessWindows;
use gpui::WindowOptions;

#[gpui::test]
fn a_window_is_not_active_before_its_native_window_attaches(cx: &mut TestAppContext) {
    install_globals(cx);
    let first = cx.update(|cx| open_product_window_with(None, None, cx));
    first.update(cx, |window, cx| window.activate_window(cx));
    settle(cx);
    let second = cx.update(|cx| {
        let second = open_product_window_with(None, None, cx);
        second.update(cx, |window, cx| window.activate_window(cx));
        second
    });
    cx.read(|cx| {
        assert!(second.read(cx).native_window.is_none());
        assert!(active_window(cx).as_ref() == Some(&first));
        assert!(windows_by_activation(cx)[0] == first);
    });
    settle(cx);
    cx.read(|cx| {
        assert!(second.read(cx).native_window.is_some());
        assert!(active_window(cx).as_ref() == Some(&second));
        assert!(windows_by_activation(cx)[0] == second);
    });
}

#[gpui::test]
fn a_headless_host_leaves_an_opening_native_window_inactive(cx: &mut TestAppContext) {
    install_globals(cx);
    cx.update(HeadlessWindows::install);
    let headless = cx.update(|cx| open_product_window_with(None, None, cx));
    let opening = cx.update(|cx| {
        let workbench = cx.new(|_| Workbench::empty());
        let window = cx.new(|cx| KnotWindow::new(workbench, cx));
        show_native_window(window.clone(), WindowOptions::default(), cx).detach();
        window.update(cx, |window, cx| window.activate_window(cx));
        window
    });
    cx.read(|cx| {
        assert!(opening.read(cx).native_window.is_none());
        assert!(active_window(cx).as_ref() == Some(&headless));
    });
    settle(cx);
    cx.read(|cx| assert!(active_window(cx).as_ref() == Some(&opening)));
}
