use crate::app::driver::window_view;
use std::time::Duration;

use gpui::{
    Context, InteractiveElement as _, IntoElement, Modifiers, ParentElement as _, Render,
    StatefulInteractiveElement as _, Styled as _, TestAppContext, Window, div, point, px,
};

use super::tooltip;
use crate::test_support::{advance, settle};

struct Trigger;

impl Render for Trigger {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::app::web_view::begin_frame(window, cx);
        div().size_full().child(
            div()
                .id("trigger")
                .w(px(100.))
                .h(px(30.))
                .tooltip(tooltip("Close the tab")),
        )
    }
}

#[gpui::test]
fn a_hovered_element_shows_its_tooltip_text(cx: &mut TestAppContext) {
    let (_, mut cx) = window_view(|_, _| Trigger, cx);
    let cx = &mut cx;
    settle(cx);
    assert!(cx.debug_bounds("tooltip: Close the tab").is_none());
    cx.simulate_mouse_move(point(px(20.), px(10.)), None, Modifiers::default());
    advance(cx, Duration::from_secs(1));
    assert!(cx.debug_bounds("tooltip: Close the tab").is_some());
    let window = cx.update(|window, _| window.window_handle());
    crate::app::web_view::assert_overlay(window, "tooltip: Close the tab", cx);
}
