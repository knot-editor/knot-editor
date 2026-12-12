//! Reading an element's laid-out bounds while it paints.

use gpui::{prelude::*, *};

/// Elements that report their laid-out bounds while painting.
pub(crate) trait PrepaintExt: ParentElement + Sized {
    /// Call `callback` during prepaint with this element's bounds.
    ///
    /// `cx.notify()` from the callback is dropped while drawing; to render a
    /// view again after changing its state, notify it from
    /// `window.on_next_frame`.
    fn on_prepaint(
        self,
        callback: impl FnOnce(Bounds<Pixels>, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.child(
            canvas(callback, |_, _, _, _| {})
                // Inset so an absolute child covers the padding box exactly.
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
        )
    }
}

impl<T: ParentElement> PrepaintExt for T {}
