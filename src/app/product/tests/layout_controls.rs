//! How a row of controls places its items.

use crate::app::driver::window_view;
use gpui::{Bounds, Pixels, VisualTestContext, px, size};

use super::*;
use knot_protocol::arguments::decode_test_value;

use crate::app::layout_view::LayoutView;
use crate::app::view_controls::ControlItem;
use crate::app::view_layout::{
    Arrangement, ContentSpec, GroupSpec, LayoutSize, MemberSpec, Sizing,
};
use crate::test_support::settle;

/// The bounds of a label of `text` and of the icon button after it, in a
/// column `width` pixels wide.
fn place(text: &str, wrap: bool, width: f32, cx: &mut TestAppContext) -> [Bounds<Pixels>; 2] {
    let items = decode_test_value::<Vec<ControlItem>>(&serde_json::json!([
        { "type": "label", "text": text, "color": "text", "selectable": true },
        { "type": "button", "label": "Copy", "icon": "edit.copy", "command": "copy" },
    ]))
    .unwrap();
    let (_, mut cx) = window_view(
        |_, cx| {
            let mut view = LayoutView::new("controls", "window", Sizing::Fill, cx);
            let spec = GroupSpec {
                arrangement: Arrangement::Column,
                max_width: None,
                continuous: false,
                dividers: false,
                tabs: Default::default(),
                members: vec![MemberSpec {
                    key: None,
                    size: LayoutSize::Auto,
                    focused: false,
                    title: None,
                    close: None,
                    limit: None,
                    resize: None,
                    content: ContentSpec::Controls {
                        items,
                        align: Default::default(),
                        wrap,
                    },
                }],
            };
            view.update(Some(spec), None, cx);
            view
        },
        cx,
    );
    let cx = &mut cx;
    cx.simulate_resize(size(px(width), px(400.)));
    settle(cx);
    let mut bounds = |name| VisualTestContext::debug_bounds(cx, name).unwrap();
    [bounds("control-0"), bounds("control-1")]
}

#[gpui::test]
fn a_row_that_does_not_wrap_wraps_its_labels_beside_its_buttons(cx: &mut TestAppContext) {
    install_globals(cx);
    let [line, _] = place("Short", false, 300., cx);
    let text = "A subject much too long for the width of the pane ".repeat(4);
    let [label, button] = place(&text, false, 300., cx);
    assert!(label.size.height >= line.size.height * 3.);
    assert!(label.right() <= button.left());
    assert!(button.right() <= px(300.));
    assert_eq!(label.top(), button.top());

    // A short label leaves the button at the same place.
    let [_, beside] = place("Short", false, 300., cx);
    assert_eq!(beside.left(), button.left());

    // A row that wraps moves the button below instead.
    let [label, button] = place(&text, true, 300., cx);
    assert!(button.top() >= label.bottom());
}
