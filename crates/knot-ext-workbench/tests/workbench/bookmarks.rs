//! The bundled bookmarks, run in the real editor.
use gpui::TestAppContext;

use super::bundled::only;
use knot::test_support::{TestProduct, TestWindow, wait_until};

const TOGGLE: &str = "bookmarks.toggle";
const NEXT: &str = "bookmarks.next";
const PREVIOUS: &str = "bookmarks.previous";
const MARKER: &str = "bookmark.marker";

fn uri(path: &std::path::Path) -> String {
    url::Url::from_file_path(path).unwrap().to_string()
}

/// A window rooted at a temporary directory showing `text` as `file.txt`.
fn show(text: &str, cx: &mut TestAppContext) -> (TestProduct, TestWindow, tempfile::TempDir) {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(directory.path().join("file.txt"), text).unwrap();
    let product = TestProduct::launch_windowed(only(&["@knot/bookmarks"]), cx);
    let window = product.active_window(cx);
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
    wait_until(cx, |cx| lines(&window, cx) == [1]);

    window.run_command(TOGGLE, cx);
    wait_until(cx, |cx| lines(&window, cx).is_empty());

    window.run_command(TOGGLE, cx);
    wait_until(cx, |cx| lines(&window, cx) == [1]);
    window.click_gutter_marker(1, cx);
    wait_until(cx, |cx| lines(&window, cx).is_empty());
}

#[gpui::test]
fn a_bookmark_follows_edits_and_a_deleted_line_drops_it(cx: &mut TestAppContext) {
    let (_product, window, _directory) = show("one\ntwo\nthree\n", cx);
    caret_at(&window, 4, cx);
    window.run_command(TOGGLE, cx);
    wait_until(cx, |cx| lines(&window, cx) == [1]);

    caret_at(&window, 0, cx);
    window.type_input("zero\n", cx);
    wait_until(cx, |cx| lines(&window, cx) == [2]);

    // Select the bookmarked line, its newline included, and delete it.
    window.set_view(9, 13, 0, cx);
    window.press("backspace", cx);
    wait_until(cx, |cx| window.editors(cx)[0].text == "zero\none\nthree\n");
    wait_until(cx, |cx| lines(&window, cx).is_empty());
}

#[gpui::test]
fn next_and_previous_move_between_bookmarks_and_wrap(cx: &mut TestAppContext) {
    let (_product, window, _directory) = show("a\nb\nc\nd\ne\n", cx);
    for offset in [2, 6] {
        caret_at(&window, offset, cx);
        window.run_command(TOGGLE, cx);
    }
    wait_until(cx, |cx| lines(&window, cx) == [1, 3]);

    caret_at(&window, 0, cx);
    window.run_command(NEXT, cx);
    wait_until(cx, |cx| caret(&window, cx) == 2);
    window.run_command(NEXT, cx);
    wait_until(cx, |cx| caret(&window, cx) == 6);
    window.run_command(NEXT, cx);
    wait_until(cx, |cx| caret(&window, cx) == 2);

    window.run_command(PREVIOUS, cx);
    wait_until(cx, |cx| caret(&window, cx) == 6);
    window.run_command(PREVIOUS, cx);
    wait_until(cx, |cx| caret(&window, cx) == 2);
}
