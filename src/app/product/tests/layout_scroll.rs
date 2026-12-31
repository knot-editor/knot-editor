//! The scroll position of a column whose members all keep their size.

use crate::app::driver::window_view;
use gpui::{ScrollDelta, ScrollEvent, VisualTestContext, point, px, size};

use super::*;
use crate::app::layout_view::LayoutView;
use crate::app::view_layout::{
    Arrangement, ContentSpec, GroupSpec, LayoutSize, MemberSpec, Sizing,
};
use crate::test_support::settle;
use knot_model::buffer::BufferModel;

const FIRST: &str = "layout-member-first";

fn column(members: Vec<MemberSpec>) -> GroupSpec {
    GroupSpec {
        arrangement: Arrangement::Column,
        max_width: None,
        continuous: false,
        dividers: false,
        tabs: Default::default(),
        members,
    }
}

fn member(key: &str, size: LayoutSize, content: ContentSpec) -> MemberSpec {
    MemberSpec {
        key: Some(key.to_owned()),
        size,
        focused: false,
        title: None,
        close: None,
        limit: None,
        resize: None,
        content,
    }
}

/// A column keyed `key` in a place 200 pixels tall, with 600 pixels of members.
fn layout(key: &str, cx: &mut gpui::App) -> GroupSpec {
    let members = ["first", "second"].map(|name| {
        let content = ContentSpec::Editor {
            buffer: cx.new(|_| Buffer::new(BufferModel::from_text("text"))),
            document: None,
            placeholder: None,
            view: None,
            frame: false,
            follow: false,
        };
        member(name, LayoutSize::Pixels(300.), content)
    });
    column(vec![member(
        key,
        LayoutSize::Pixels(200.),
        ContentSpec::Group(column(members.into())),
    )])
}

fn top(cx: &mut VisualTestContext) -> f32 {
    settle(cx);
    f32::from(cx.debug_bounds(FIRST).expect(FIRST).top())
}

#[gpui::test]
fn an_update_keeps_the_scroll_of_a_keyed_column_and_another_key_starts_at_the_top(
    cx: &mut TestAppContext,
) {
    install_globals(cx);
    let (view, mut cx) = window_view(
        |_, cx| {
            let mut view = LayoutView::new("scroll", "window", Sizing::Fill, cx);
            let spec = layout("one", cx);
            view.update(Some(spec), None, cx);
            view
        },
        cx,
    );
    let cx = &mut cx;
    cx.simulate_resize(size(px(400.), px(200.)));
    assert_eq!(top(cx), 0.);
    cx.simulate_event(ScrollEvent {
        position: point(px(100.), px(100.)),
        delta: ScrollDelta::Pixels(point(px(0.), px(-150.))),
        ..Default::default()
    });
    assert_eq!(top(cx), -150.);

    let update = |key: &str, cx: &mut VisualTestContext| {
        view.update(cx, |view, cx| {
            let spec = layout(key, cx);
            view.update(Some(spec), None, cx);
        });
    };
    update("one", cx);
    assert_eq!(top(cx), -150.);
    update("two", cx);
    assert_eq!(top(cx), 0.);
}
