//! The bundled start surface, shown in a window whose center is empty.
use gpui::TestAppContext;

use super::bundled::only;
use knot::test_support::{TestProduct, wait_until};

#[gpui::test]
fn an_empty_window_shows_the_surface_and_enter_runs_a_command(cx: &mut TestAppContext) {
    let product = TestProduct::launch_windowed(only(&["@knot/start"]), cx);
    let window = product.active_window(cx);
    wait_until(cx, |cx| window.empty_center_text(cx).is_some());
    let text = window.empty_center_text(cx).unwrap();
    assert!(
        text.starts_with("# Start\n\n## Commands\n\nNew Document"),
        "{text}"
    );
    assert!(!window.has_center_pane(cx));

    // A setting change rebuilds the surface.
    product.set_setting("start.commands", serde_json::json!(["file.new"]), cx);
    wait_until(cx, |cx| {
        window
            .empty_center_text(cx)
            .is_some_and(|text| text.lines().count() == 5)
    });
    window.paint(cx);
    window.press("down down down down enter", cx);
    wait_until(cx, |cx| window.document_tabs(cx).len() == 1);
}
