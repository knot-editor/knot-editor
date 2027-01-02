//! The bundled bookmarks, run in the real editor.
use gpui::TestAppContext;

use super::bundled::only;
use knot::test_support::{TestProduct, TestTree, TestWindow, wait_until, wait_until_eq};

const TOGGLE: &str = "bookmarks.toggle";
const NEXT: &str = "bookmarks.next";
const PREVIOUS: &str = "bookmarks.previous";
const MARKER: &str = "bookmark.marker";
const OWNER: &str = "@knot/bookmarks";
const CLOSE_TAB: &str = "workbench.close-tab";

fn uri(path: &std::path::Path) -> String {
    url::Url::from_file_path(path).unwrap().to_string()
}

/// A window rooted at a temporary directory showing `text` as `file.txt`.
fn show(text: &str, cx: &mut TestAppContext) -> (TestProduct, TestWindow, tempfile::TempDir) {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(directory.path().join("file.txt"), text).unwrap();
    let product = TestProduct::launch_windowed(
        only(&["@knot/bookmarks", "@knot/projects", "@knot/welcome"]),
        cx,
    );
    let window = product.active_window(cx);
    window.tree(VIEW, cx);
    window.set_roots(&[&uri(directory.path())], cx);
    window.open_path(&directory.path().join("file.txt"), cx);
    window.focus_document(cx);
    (product, window, directory)
}

fn lines(window: &TestWindow, cx: &mut TestAppContext) -> Vec<usize> {
    window
        .gutter_markers(0, cx)
        .into_iter()
        .map(|(line, key)| {
            assert_eq!(key, MARKER);
            line
        })
        .collect()
}

fn caret_at(window: &TestWindow, offset: usize, cx: &mut TestAppContext) {
    window.set_view(offset, offset, 0, cx);
}

fn caret(window: &TestWindow, cx: &mut TestAppContext) -> usize {
    window.editors(cx)[0].caret
}

#[gpui::test]
fn toggle_marks_the_caret_line_and_a_second_toggle_or_a_click_removes_it(cx: &mut TestAppContext) {
    let (_product, window, _directory) = show("one\ntwo\nthree\n", cx);
    caret_at(&window, 5, cx);
    window.run_command(TOGGLE, cx);
    wait_until_eq(cx, |cx| lines(&window, cx), [1]);

    window.run_command(TOGGLE, cx);
    wait_until(cx, |cx| lines(&window, cx).is_empty());

    window.run_command(TOGGLE, cx);
    wait_until_eq(cx, |cx| lines(&window, cx), [1]);
    window.click_gutter_marker(1, cx);
    wait_until(cx, |cx| lines(&window, cx).is_empty());
}

#[gpui::test]
fn a_bookmark_follows_edits_and_a_deleted_line_drops_it(cx: &mut TestAppContext) {
    let (_product, window, _directory) = show("one\ntwo\nthree\n", cx);
    caret_at(&window, 4, cx);
    window.run_command(TOGGLE, cx);
    wait_until_eq(cx, |cx| lines(&window, cx), [1]);

    caret_at(&window, 0, cx);
    window.type_input("zero\n", cx);
    wait_until_eq(cx, |cx| lines(&window, cx), [2]);

    // Select the bookmarked line, its newline included, and delete it.
    window.set_view(9, 13, 0, cx);
    window.press("backspace", cx);
    wait_until_eq(
        cx,
        |cx| window.editors(cx)[0].text.clone(),
        "zero\none\nthree\n",
    );
    wait_until(cx, |cx| lines(&window, cx).is_empty());
}

#[gpui::test]
fn next_and_previous_move_between_bookmarks_and_wrap(cx: &mut TestAppContext) {
    let (_product, window, _directory) = show("a\nb\nc\nd\ne\n", cx);
    for offset in [2, 6] {
        caret_at(&window, offset, cx);
        window.run_command(TOGGLE, cx);
    }
    wait_until_eq(cx, |cx| lines(&window, cx), [1, 3]);

    caret_at(&window, 0, cx);
    window.run_command(NEXT, cx);
    wait_until_eq(cx, |cx| caret(&window, cx), 2);
    window.run_command(NEXT, cx);
    wait_until_eq(cx, |cx| caret(&window, cx), 6);
    window.run_command(NEXT, cx);
    wait_until_eq(cx, |cx| caret(&window, cx), 2);

    window.run_command(PREVIOUS, cx);
    wait_until_eq(cx, |cx| caret(&window, cx), 6);
    window.run_command(PREVIOUS, cx);
    wait_until_eq(cx, |cx| caret(&window, cx), 2);
}

/// The lines of the bookmarks in the stored record, in order.
fn stored_lines(product: &TestProduct) -> Vec<f64> {
    product
        .stored_record(OWNER, "bookmarks")
        .map(|record| {
            record["bookmarks"]
                .as_array()
                .unwrap()
                .iter()
                .map(|bookmark| bookmark["line"].as_f64().unwrap())
                .collect()
        })
        .unwrap_or_default()
}

#[gpui::test]
fn a_bookmark_returns_when_its_file_opens_again(cx: &mut TestAppContext) {
    let (_product, window, directory) = show("one\ntwo\nthree\n", cx);
    caret_at(&window, 5, cx);
    window.run_command(TOGGLE, cx);
    wait_until_eq(cx, |cx| lines(&window, cx), [1]);

    window.run_command(CLOSE_TAB, cx);
    wait_until(cx, |cx| window.editors(cx).is_empty());
    window.open_path(&directory.path().join("file.txt"), cx);
    wait_until_eq(cx, |cx| lines(&window, cx), [1]);
}

#[gpui::test]
fn bookmarks_survive_a_reload_at_the_lines_unsaved_edits_moved_them_to(cx: &mut TestAppContext) {
    let (product, window, _directory) = show("one\ntwo\nthree\n", cx);
    caret_at(&window, 5, cx);
    window.run_command(TOGGLE, cx);
    wait_until_eq(cx, |cx| lines(&window, cx), [1]);
    caret_at(&window, 0, cx);
    window.type_input("zero\n", cx);
    wait_until_eq(cx, |cx| lines(&window, cx), [2]);
    wait_until_eq(cx, |_| stored_lines(&product), [2.0]);

    // The dirty document stays open while the package starts again.
    product.stop_package(OWNER, cx);
    wait_until(cx, |cx| lines(&window, cx).is_empty());
    product.reload_packages(cx);
    wait_until_eq(cx, |cx| lines(&window, cx), [2]);
}

#[gpui::test]
fn closing_without_saving_returns_bookmarks_to_the_saved_lines(cx: &mut TestAppContext) {
    let (product, window, directory) = show("one\ntwo\nthree\n", cx);
    caret_at(&window, 5, cx);
    window.run_command(TOGGLE, cx);
    wait_until_eq(cx, |cx| lines(&window, cx), [1]);
    caret_at(&window, 0, cx);
    window.type_input("zero\n", cx);
    wait_until_eq(cx, |cx| lines(&window, cx), [2]);

    let close = window.start_command(CLOSE_TAB, cx);
    wait_until(cx, |cx| cx.has_pending_prompt());
    cx.simulate_prompt_answer("Don't Save");
    close.finish(cx);
    wait_until_eq(cx, |_| stored_lines(&product), [1.0]);
    window.open_path(&directory.path().join("file.txt"), cx);
    wait_until_eq(cx, |cx| lines(&window, cx), [1]);
}

#[gpui::test]
fn a_shorter_file_clamps_a_bookmark_to_its_last_line(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("file.txt");
    std::fs::write(&path, "one\ntwo\nthree").unwrap();
    let product =
        TestProduct::launch_windowed(only(&[OWNER, "@knot/projects", "@knot/welcome"]), cx);
    product.write_record(
        OWNER,
        "bookmarks",
        serde_json::json!({ "schema": 1, "bookmarks": [
            { "uri": uri(&path), "line": 40, "column": 0, "text": "gone" },
        ] }),
    );
    product.stop_package(OWNER, cx);
    product.reload_packages(cx);
    let window = product.active_window(cx);
    window.tree(VIEW, cx);
    window.open_path(&path, cx);
    window.focus_document(cx);
    wait_until_eq(cx, |cx| lines(&window, cx), [2]);
}

#[gpui::test]
fn a_renamed_file_keeps_its_bookmark(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(directory.path().join("file.txt"), "one\ntwo\nthree\n").unwrap();
    let product = TestProduct::launch_windowed(
        only(&[OWNER, "@knot/explorer", "@knot/projects", "@knot/welcome"]),
        cx,
    );
    let window = product.active_window(cx);
    window.tree(VIEW, cx);
    window.set_roots(&[&uri(directory.path())], cx);
    let tree = window.tree("builtin.explorer", cx);
    window.open_path(&directory.path().join("file.txt"), cx);
    window.focus_document(cx);
    caret_at(&window, 5, cx);
    window.run_command(TOGGLE, cx);
    wait_until_eq(cx, |cx| lines(&window, cx), [1]);

    tree.focus(cx);
    window.press("f2", cx);
    wait_until(cx, |cx| tree.is_editing(cx));
    window.type_input("moved", cx);
    window.press("enter", cx);
    wait_until(cx, |_| directory.path().join("moved.txt").is_file());
    wait_until_eq(cx, |cx| lines(&window, cx), [1]);
    wait_until(cx, |_| {
        product
            .stored_record(OWNER, "bookmarks")
            .is_some_and(|record| {
                record["bookmarks"][0]["uri"] == uri(&directory.path().join("moved.txt"))
            })
    });
}

const VIEW: &str = "builtin.bookmarks";
/// Shows the tool window and returns its tree, leaving the editor focused.
fn tool_tree(window: &TestWindow, cx: &mut TestAppContext) -> TestTree {
    window.click_tool_button(VIEW, cx);
    let tree = window.tree(VIEW, cx);
    window.focus_document(cx);
    tree
}

const REMOVE: &str = "bookmarks.remove";
const REMOVE_ALL: &str = "bookmarks.remove-all";

/// Files `a.txt` and `b.txt` under the window's root and `c.txt` outside it,
/// each with a stored bookmark (IDs `bookmark-1` to `bookmark-3`), and the
/// window showing `a.txt`.
fn seeded(
    cx: &mut TestAppContext,
) -> (
    TestProduct,
    TestWindow,
    tempfile::TempDir,
    tempfile::TempDir,
) {
    let root = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let a = root.path().join("a.txt");
    let b = root.path().join("b.txt");
    let c = outside.path().join("c.txt");
    std::fs::write(&a, "one\ntwo\nthree\n").unwrap();
    std::fs::write(&b, "x\ny\nz\n").unwrap();
    std::fs::write(&c, "c\n").unwrap();
    let product =
        TestProduct::launch_windowed(only(&[OWNER, "@knot/projects", "@knot/welcome"]), cx);
    product.write_record(
        OWNER,
        "bookmarks",
        serde_json::json!({ "schema": 1, "bookmarks": [
            { "uri": uri(&a), "line": 1, "column": 0, "text": "two" },
            { "uri": uri(&b), "line": 2, "column": 0, "text": "z" },
            { "uri": uri(&c), "line": 0, "column": 0, "text": "c" },
        ] }),
    );
    product.stop_package(OWNER, cx);
    product.reload_packages(cx);
    let window = product.active_window(cx);
    window.tree(VIEW, cx);
    window.set_roots(&[&uri(root.path())], cx);
    window.open_path(&a, cx);
    window.focus_document(cx);
    (product, window, root, outside)
}

#[gpui::test]
fn the_tool_window_lists_each_category_and_follows_the_focused_file(cx: &mut TestAppContext) {
    let (_product, window, root, _outside) = seeded(cx);
    let tree = tool_tree(&window, cx);
    wait_until(cx, |cx| {
        tree.labels(cx)
            == [
                "Current file",
                "2 · two",
                "Other files in workspace",
                "b.txt",
                "3 · z",
                "Other bookmarks",
                "c.txt",
                "1 · c",
            ]
    });

    window.open_path(&root.path().join("b.txt"), cx);
    window.focus_document(cx);
    wait_until(cx, |cx| {
        tree.labels(cx)
            == [
                "Current file",
                "3 · z",
                "Other files in workspace",
                "a.txt",
                "2 · two",
                "Other bookmarks",
                "c.txt",
                "1 · c",
            ]
    });
}

#[gpui::test]
fn activating_a_row_opens_the_file_at_the_bookmark(cx: &mut TestAppContext) {
    let (_product, window, _root, _outside) = seeded(cx);
    let tree = tool_tree(&window, cx);
    wait_until(cx, |cx| tree.has_row("line:bookmark-2", cx));

    tree.gesture("3 · z", "click", cx);
    wait_until(cx, |cx| {
        window
            .editors(cx)
            .iter()
            .any(|editor| editor.text == "x\ny\nz\n" && editor.caret == 4)
    });
}

#[gpui::test]
fn a_row_and_a_group_remove_their_bookmarks(cx: &mut TestAppContext) {
    let (_product, window, _root, _outside) = seeded(cx);
    let tree = tool_tree(&window, cx);
    wait_until(cx, |cx| tree.has_row("line:bookmark-3", cx));

    tree.invoke("line:bookmark-3", REMOVE, cx);
    wait_until(cx, |cx| {
        tree.labels(cx)
            == [
                "Current file",
                "2 · two",
                "Other files in workspace",
                "b.txt",
                "3 · z",
            ]
    });

    tree.invoke("group:workspace", REMOVE_ALL, cx);
    wait_until_eq(cx, |cx| tree.labels(cx), ["Current file", "2 · two"]);

    tree.invoke("group:current", REMOVE_ALL, cx);
    wait_until_eq(cx, |cx| tree.labels(cx), ["No bookmarks"]);
    wait_until(cx, |cx| lines(&window, cx).is_empty());
}

#[gpui::test]
fn the_delete_key_removes_the_selected_bookmarks(cx: &mut TestAppContext) {
    let (_product, window, _root, _outside) = seeded(cx);
    let tree = tool_tree(&window, cx);
    wait_until(cx, |cx| tree.has_row("line:bookmark-3", cx));

    tree.press_on(&["line:bookmark-1", "line:bookmark-3"], "delete", cx);
    wait_until_eq(
        cx,
        |cx| tree.labels(cx),
        ["Other files in workspace", "b.txt", "3 · z"],
    );
}

#[gpui::test]
fn the_tool_window_updates_after_a_toggle_in_an_editor(cx: &mut TestAppContext) {
    let (_product, window, _root, _outside) = show_empty(cx);
    let tree = tool_tree(&window, cx);
    wait_until_eq(cx, |cx| tree.labels(cx), ["No bookmarks"]);

    caret_at(&window, 4, cx);
    window.run_command(TOGGLE, cx);
    wait_until_eq(cx, |cx| tree.labels(cx), ["Current file", "2 · two"]);
}

#[gpui::test]
fn the_generated_toggle_command_shows_the_tool_window(cx: &mut TestAppContext) {
    let (_product, window, _root, _outside) = show_empty(cx);
    window.run_command("builtin.bookmarks.toggle", cx);
    let tree = window.tree(VIEW, cx);
    wait_until_eq(cx, |cx| tree.labels(cx), ["No bookmarks"]);
}

fn show_empty(
    cx: &mut TestAppContext,
) -> (
    TestProduct,
    TestWindow,
    tempfile::TempDir,
    tempfile::TempDir,
) {
    let (product, window, directory) = show("one\ntwo\nthree\n", cx);
    (product, window, directory, tempfile::tempdir().unwrap())
}

#[gpui::test]
fn opening_a_row_from_the_tool_window_makes_its_file_current(cx: &mut TestAppContext) {
    let (_product, window, root, _outside) = seeded(cx);
    window.open_path(&root.path().join("b.txt"), cx);
    window.focus_document(cx);
    let tree = tool_tree(&window, cx);
    wait_until(cx, |cx| {
        tree.labels(cx)
            .first()
            .is_some_and(|label| label == "Current file")
    });
    wait_until_eq(cx, |cx| tree.labels(cx)[1].clone(), "3 · z");

    // The click leaves the tool window focused.
    tree.gesture("2 · two", "click", cx);
    wait_until_eq(cx, |cx| tree.labels(cx)[1].clone(), "2 · two");
}

const SHOW: &str = "bookmarks.show";

#[gpui::test]
fn the_picker_lists_sections_previews_and_opens(cx: &mut TestAppContext) {
    let (_product, window, _root, _outside) = seeded(cx);
    let command = window.start_command(SHOW, cx);
    // Rows come in section order: current file, workspace, other.
    wait_until_eq(cx, |cx| window.picker_labels(cx), ["two", "z", "c"]);

    // Highlighting a row previews its file at the bookmark.
    window.press("down", cx);
    wait_until(cx, |cx| {
        window
            .editors(cx)
            .iter()
            .any(|editor| editor.text == "x\ny\nz\n" && editor.caret == 4)
    });

    // Filtering narrows within the sections.
    window.type_input("c", cx);
    wait_until_eq(cx, |cx| window.picker_labels(cx), ["c"]);

    // Enter opens the file at the line.
    window.press("enter", cx);
    wait_until(cx, |cx| !window.transient_open(cx));
    wait_until(cx, |cx| {
        window
            .editors(cx)
            .iter()
            .any(|editor| editor.text == "c\n" && editor.caret == 0)
    });
    command.finish(cx);
}

#[gpui::test]
fn the_picker_removes_a_bookmark_and_reopens(cx: &mut TestAppContext) {
    let (product, window, _root, _outside) = seeded(cx);
    let command = window.start_command(SHOW, cx);
    wait_until_eq(cx, |cx| window.picker_labels(cx).len(), 3);
    window.press("secondary-k", cx);
    wait_until_eq(cx, |cx| window.picker_labels(cx), ["Remove"]);
    window.press("enter", cx);
    wait_until_eq(cx, |cx| window.picker_labels(cx), ["z", "c"]);
    window.press("escape", cx);
    wait_until(cx, |cx| !window.transient_open(cx));
    command.finish(cx);
    window.run_command(CLOSE_TAB, cx);
    // Closing the file settles the stored record.
    wait_until_eq(cx, |_| stored_lines(&product), [2.0, 0.0]);
}

#[gpui::test]
fn escape_after_a_preview_restores_the_original_file_and_closes_the_preview(
    cx: &mut TestAppContext,
) {
    let (_product, window, _root, _outside) = seeded(cx);
    let command = window.start_command(SHOW, cx);
    wait_until_eq(cx, |cx| window.picker_labels(cx), ["two", "z", "c"]);
    window.press("down", cx);
    wait_until(cx, |cx| {
        window
            .editors(cx)
            .iter()
            .any(|editor| editor.text == "x\ny\nz\n")
    });
    window.press("escape", cx);
    wait_until(cx, |cx| !window.transient_open(cx));
    command.finish(cx);
    wait_until(cx, |cx| {
        let editors = window.editors(cx);
        editors.len() == 1 && editors[0].text == "one\ntwo\nthree\n"
    });
}

#[gpui::test]
fn a_file_row_already_loaded_shows_bookmarks_added_while_another_file_was_current(
    cx: &mut TestAppContext,
) {
    let (_product, window, root, _outside) = seeded(cx);
    let tree = tool_tree(&window, cx);
    wait_until(cx, |cx| tree.labels(cx).contains(&"3 · z".to_owned()));

    window.open_path(&root.path().join("b.txt"), cx);
    window.focus_document(cx);
    caret_at(&window, 0, cx);
    window.run_command(TOGGLE, cx);
    wait_until(cx, |cx| tree.labels(cx).contains(&"1 · x".to_owned()));

    window.open_path(&root.path().join("a.txt"), cx);
    window.focus_document(cx);
    wait_until(cx, |cx| {
        tree.labels(cx)
            == [
                "Current file",
                "2 · two",
                "Other files in workspace",
                "b.txt",
                "1 · x",
                "3 · z",
                "Other bookmarks",
                "c.txt",
                "1 · c",
            ]
    });
}
