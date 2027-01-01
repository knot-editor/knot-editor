//! Controls through which tests drive and observe window launches.

use super::*;

pub(in crate::app::product) fn open_tab_transfer_window(
    cx: &mut App,
) -> Task<Result<WindowHandle<KnotWindow>>> {
    let bounds = Bounds::centered(None, size(px(1000.), px(720.)), cx);
    open_tab_transfer_window_with_bounds(bounds, cx)
}
