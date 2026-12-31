//! Dragging the width of a member of a row.

use crate::app::driver::window_view;
use gpui::{Bounds, Modifiers, MouseButton, Pixels, VisualTestContext, point, px, size};

use super::*;
use crate::app::layout_sizes::{MAX_WIDTH, MIN_SIZE, remember, remembered};
use crate::app::layout_view::LayoutView;
use crate::app::view_layout::{
    Arrangement, ContentSpec, GroupSpec, LayoutSize, MemberSpec, Sizing,
};
use crate::app::zoom;
use crate::test_support::settle;
use knot_model::buffer::BufferModel;

const HANDLE: &str = "layout-resize-details";
const DETAILS: &str = "layout-member-details";
const LIST: &str = "layout-member-list";

fn editor(key: &str, size: LayoutSize, resize: Option<&str>, cx: &mut gpui::App) -> MemberSpec {
    MemberSpec {
        key: Some(key.to_owned()),
        size,
        focused: false,
        title: None,
        close: None,
        limit: None,
        resize: resize.map(str::to_owned),
        content: ContentSpec::Editor {
            buffer: cx.new(|_| Buffer::new(BufferModel::from_text("text"))),
            document: None,
            placeholder: None,
            view: None,
            frame: false,
            follow: false,
        },
    }
}

/// A row 1000 pixels wide: a list, and details 200 pixels wide that resize.
fn row(sizing: Sizing, cx: &mut TestAppContext) -> VisualTestContext {
    install_globals(cx);
    let (_, mut visual) = window_view(
        |_, cx| {
            let mut view = LayoutView::new("row", "window", sizing, cx);
            let members = vec![
                editor("list", LayoutSize::Weight(1.), None, cx),
                editor("details", LayoutSize::Pixels(200.), Some("details"), cx),
            ];
            let spec = GroupSpec {
                arrangement: Arrangement::Row,
                max_width: None,
                continuous: false,
                dividers: true,
                tabs: Default::default(),
                members,
            };
            view.update(Some(spec), None, cx);
            view
        },
        cx,
    );
    let cx = &mut visual;
    resize(1000., cx);
    visual
}

fn resize(width: f32, cx: &mut VisualTestContext) {
    cx.simulate_resize(size(px(width), px(400.)));
    settle(cx);
}

fn bounds(selector: &'static str, cx: &mut VisualTestContext) -> Bounds<Pixels> {
    cx.debug_bounds(selector).expect(selector)
}

fn width(selector: &'static str, cx: &mut VisualTestContext) -> f32 {
    f32::from(bounds(selector, cx).size.width)
}

/// Drag the handle `by` pixels to the left.
fn drag(by: f32, cx: &mut VisualTestContext) {
    let from = bounds(HANDLE, cx).center();
    let to = from - point(px(by), px(0.));
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    // The first move starts the drag.
    cx.simulate_mouse_move(
        from - point(px(3.), px(0.)),
        MouseButton::Left,
        Modifiers::default(),
    );
    cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
    settle(cx);
}

fn assert_near(actual: f32, expected: f32) {
    assert!((actual - expected).abs() <= 4., "{actual}, not {expected}");
}

#[gpui::test]
fn dragging_the_left_edge_of_a_member_sets_and_remembers_its_width(cx: &mut TestAppContext) {
    let mut cx = row(Sizing::Fill, cx);
    let cx = &mut cx;
    assert_eq!(width(DETAILS, cx), 200.);
    drag(400., cx);
    assert_near(width(DETAILS, cx), 600.);
    let stored = cx.read(|cx| remembered("details", cx)).unwrap();
    assert_near(stored, 600.);
    drag(-100., cx);
    assert_near(width(DETAILS, cx), stored - 100.);
}

#[gpui::test]
fn a_dragged_width_stays_within_its_limits(cx: &mut TestAppContext) {
    let mut cx = row(Sizing::Fill, cx);
    let cx = &mut cx;
    resize(3000., cx);
    drag(2500., cx);
    assert_eq!(width(DETAILS, cx), MAX_WIDTH);
    drag(-1700., cx);
    assert_eq!(width(DETAILS, cx), MIN_SIZE);
}

#[gpui::test]
fn a_wide_member_leaves_room_for_the_others_and_drags_from_its_painted_width(
    cx: &mut TestAppContext,
) {
    let mut cx = row(Sizing::Fill, cx);
    let cx = &mut cx;
    cx.update(|_, cx| remember("details", 1500., MAX_WIDTH, cx));
    resize(900., cx);
    assert_eq!(width(LIST, cx), MIN_SIZE);
    assert_eq!(width(DETAILS, cx), 860.);
    drag(-100., cx);
    assert_near(width(DETAILS, cx), 760.);
}

#[gpui::test]
fn a_width_that_scales_with_zoom_follows_the_pointer(cx: &mut TestAppContext) {
    let mut cx = row(Sizing::Natural, cx);
    let cx = &mut cx;
    cx.update(|_, cx| zoom::set_level(1, cx));
    settle(cx);
    assert_near(width(DETAILS, cx), 240.);
    drag(120., cx);
    assert_near(width(DETAILS, cx), 360.);
    let stored = cx.read(|cx| remembered("details", cx)).unwrap();
    assert_near(stored, 300.);
}

#[gpui::test]
fn a_width_in_window_pixels_ignores_zoom(cx: &mut TestAppContext) {
    let mut cx = row(Sizing::Fill, cx);
    let cx = &mut cx;
    cx.update(|_, cx| zoom::set_level(1, cx));
    settle(cx);
    assert_eq!(width(DETAILS, cx), 200.);
    drag(100., cx);
    assert_near(width(DETAILS, cx), 300.);
}
