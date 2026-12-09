//! The bundled start surface, shown in a window whose center is empty.
use gpui::TestAppContext;

use super::bundled::only;
use knot::test_support::{TestProduct, wait_until};

#[gpui::test]
fn an_empty_window_shows_the_tree_and_a_row_runs_its_command(cx: &mut TestAppContext) {
    let product = TestProduct::launch_windowed(only(&["@knot/start"]), cx);
    let window = product.active_window(cx);
    let tree = window.tree("start.tree", cx);
    wait_until(cx, |cx| tree.labels(cx).len() > 1);
    assert_eq!(tree.labels(cx)[0], "Commands");
    assert!(tree.labels(cx).contains(&"New Document".to_owned()));
    assert!(!window.has_center_pane(cx));

    // A setting change rebuilds the tree.
    product.set_setting("start.commands", serde_json::json!(["file.new"]), cx);
    wait_until(cx, |cx| tree.labels(cx).len() == 2);
    let row = tree.row_id("New Document", cx).expect("the row");
    tree.activate_row(&row, cx);
    wait_until(cx, |cx| window.document_tabs(cx).len() == 1);
}
