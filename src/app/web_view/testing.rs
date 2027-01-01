//! Controls through which tests drive and observe a web view.

use super::*;

impl WebView {
    pub(crate) fn posted(&self) -> &[String] {
        &self.posted
    }

    /// Deliver an event as the page would.
    pub(crate) fn deliver(&self, event: WebEvent) {
        if let Some(events) = &self.events {
            let _ = events.unbounded_send(event);
        }
    }
}

#[cfg(test)]
impl WebView {
    pub(crate) fn html(&self) -> &str {
        &self.html
    }
}

#[cfg(test)]
/// Assert that an overlay was reported over the element `selector` names in
/// `window`'s last frame.
pub(crate) fn assert_overlay(
    window: AnyWindowHandle,
    selector: &'static str,
    cx: &mut TestAppContext,
) {
    let bounds = VisualTestContext::from_window(window, cx)
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is not painted"));
    assert_overlay_over(window, bounds, cx);
}

#[cfg(test)]
/// Assert that an overlay was reported over all of `bounds` in `window`'s
/// last frame.
pub(crate) fn assert_overlay_over(
    window: AnyWindowHandle,
    bounds: Bounds<Pixels>,
    cx: &TestAppContext,
) {
    let reported =
        cx.read(|cx| overlays(window, cx).any(|overlay| overlay.intersect(&bounds) == bounds));
    assert!(reported, "no overlay was reported over {bounds:?}");
}
