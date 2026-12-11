//! The bundled welcome surface, shown in a window whose center is empty.
use gpui::TestAppContext;

use super::bundled::only;
use knot::test_support::{TestProduct, settle, wait_until};

#[gpui::test]
fn an_empty_window_shows_the_tree_and_a_row_runs_its_command(cx: &mut TestAppContext) {
    let product = TestProduct::launch_windowed(only(&["@knot/welcome"]), cx);
    let window = product.active_window(cx);
    let tree = window.tree("welcome.tree", cx);
    wait_until(cx, |cx| tree.labels(cx).len() > 1);
    assert_eq!(tree.labels(cx)[0], "Commands");
    assert!(tree.labels(cx).contains(&"New Document".to_owned()));
    assert!(!window.has_center_pane(cx));

    // A setting change rebuilds the tree.
    product.set_setting("welcome.commands", serde_json::json!(["file.new"]), cx);
    wait_until(cx, |cx| tree.labels(cx).len() == 2);
    let row = tree.row_id("New Document", cx).expect("the row");
    tree.activate_row(&row, cx);
    wait_until(cx, |cx| window.document_tabs(cx).len() == 1);
}

#[gpui::test]
fn a_recently_opened_file_shows_in_recent_files_and_its_row_opens_it(cx: &mut TestAppContext) {
    let directory = knot::test_support::resolved_tempdir();
    std::fs::write(directory.path().join("notes.md"), "# notes").unwrap();

    let product = TestProduct::launch_windowed(
        only(&["@knot/welcome", "@knot/search-everywhere", "@knot/projects"]),
        cx,
    );
    let window = product.active_window(cx);
    window.set_roots(&[&super::projects::file_uri(directory.path())], cx);
    window.open_path(&directory.path().join("notes.md"), cx);
    wait_until(cx, |cx| window.document_tabs(cx).len() == 1);
    // The file is recorded once the extension has seen its tab.
    settle(cx);
    window.run_command("workbench.close-tab", cx);
    wait_until(cx, |cx| window.document_tabs(cx).is_empty());

    let tree = window.tree("welcome.tree", cx);
    wait_until(cx, |cx| tree.labels(cx).contains(&"notes.md".to_owned()));
    assert!(tree.labels(cx).contains(&"Recent Files".to_owned()));
    let row = tree.row_id("notes.md", cx).expect("the row");
    tree.activate_row(&row, cx);
    wait_until(cx, |cx| window.document_texts(cx) == ["# notes".to_owned()]);
}

#[gpui::test]
fn a_recent_project_row_replaces_the_windows_session(cx: &mut TestAppContext) {
    let product = TestProduct::launch_windowed(only(&["@knot/welcome", "@knot/projects"]), cx);
    let first_dir = tempfile::tempdir().unwrap();
    let second_dir = tempfile::tempdir().unwrap();
    let first_uri = super::projects::file_uri(first_dir.path());
    let second_uri = super::projects::file_uri(second_dir.path());
    let window = product.active_window(cx);
    let window = super::projects::create_project(&product, &window, first_dir.path(), "First", cx);
    let window =
        super::projects::create_project(&product, &window, second_dir.path(), "Second", cx);
    assert_eq!(window.roots(cx), [second_uri]);

    let tree = window.tree("welcome.tree", cx);
    wait_until(cx, |cx| tree.labels(cx).contains(&"First".to_owned()));
    assert!(tree.labels(cx).contains(&"Recent Projects".to_owned()));
    assert!(!tree.labels(cx).contains(&"Second".to_owned()));
    let row = tree.row_id("First", cx).expect("the row");
    tree.activate_row(&row, cx);
    wait_until(cx, |cx| {
        product.active_window(cx).roots(cx) == [first_uri.clone()]
    });
}
