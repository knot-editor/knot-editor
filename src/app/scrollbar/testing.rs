//! Controls through which tests observe scrollbars.

use super::*;

impl Scrollbars {
    pub(crate) fn bar(&self, axis: Axis) -> Bar {
        *self.bars.iter().find(|bar| bar.axis == axis).unwrap()
    }

    pub(crate) fn hovered(&self) -> Option<Axis> {
        self.hovered
    }

    pub(crate) fn dragging(&self) -> bool {
        self.drag.is_some()
    }
}

/// Drag the thumb of the list that tracks `handle`, at its top in
/// `native_window`, to the end, then press the track's top to go back.
pub(crate) fn assert_drags(
    native_window: gpui::AnyWindowHandle,
    handle: &ScrollHandle,
    cx: &mut gpui::TestAppContext,
) {
    use gpui::Modifiers;

    cx.refresh().unwrap();
    crate::test_support::settle(cx);
    let (list, end) = (handle.bounds(), handle.max_offset().y);
    assert!(end > px(0.));
    assert_eq!(handle.offset().y, px(0.));
    let grab = point(list.right() - px(5.), list.top() + px(5.));
    let below = point(grab.x, list.bottom() + px(20.));
    let mut visual = gpui::VisualTestContext::from_window(native_window, cx);
    visual.simulate_mouse_down(grab, MouseButton::Left, Modifiers::default());
    visual.simulate_mouse_move(below, MouseButton::Left, Modifiers::default());
    assert_eq!(handle.offset().y, -end);
    visual.simulate_mouse_up(below, MouseButton::Left, Modifiers::default());
    // The released thumb no longer follows the pointer.
    visual.simulate_mouse_move(grab, None, Modifiers::default());
    assert_eq!(handle.offset().y, -end);
    visual.simulate_click(grab, Modifiers::default());
    crate::test_support::settle(&mut visual);
    assert_eq!(handle.offset().y, px(0.));
}
