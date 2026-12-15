//! The Changes view over the fake backend.
use gpui::TestAppContext;
use serde_json::json;

use super::fake::{Repository, uri};
use super::{change_rows, texts};
use knot::test_support::{CommandOutcome, TestTree, resolved_tempdir, wait_until, wait_until_eq};

const LIST: [&str; 7] = [
    "Staged",
    "s.txt",
    "Unstaged",
    "a.txt",
    "b.txt",
    "Untracked",
    "new.txt",
];

const STAGED: (&str, &[(&str, &str)]) = ("Staged", &[("s.txt", "modified")]);
const UNSTAGED: (&str, &[(&str, &str)]) = (
    "Unstaged",
    &[("a.txt", "modified"), ("src/b.txt", "modified")],
);
const UNTRACKED: (&str, &[(&str, &str)]) = ("Untracked", &[("new.txt", "untracked")]);

/// A repository whose `s.txt` is staged, `a.txt` and `src/b.txt` are edited,
/// and `new.txt` is untracked, shown in the Changes view.
fn show(cx: &mut TestAppContext) -> (Repository, TestTree) {
    let repository = Repository::launch(
        &[
            ("a.txt", "a2\n"),
            ("s.txt", "s2\n"),
            ("src/b.txt", "b2\n"),
            ("new.txt", "new\n"),
        ],
        false,
        &[],
        cx,
    );
    repository.set_baselines(
        &[
            ("a.txt", "a1\n", None),
            ("s.txt", "s1\n", Some("s2\n")),
            ("src/b.txt", "b1\n", None),
        ],
        cx,
    );
    repository.set_status(&[STAGED, UNSTAGED, UNTRACKED], cx);
    let tree = repository.window.tree("vcs.changes.tree", cx);
    wait_until_eq(cx, |cx| change_rows(&tree, cx), LIST);
    (repository, tree)
}

#[gpui::test]
fn the_groups_list_their_files_and_a_window_without_repository_says_so(cx: &mut TestAppContext) {
    let (shown, tree) = show(cx);
    let outside = resolved_tempdir();
    shown.window.set_roots(&[&uri(outside.path())], cx);
    wait_until_eq(cx, |cx| tree.labels(cx), ["No repository"]);
    shown.window.set_roots(&[&uri(shown.root())], cx);
    wait_until_eq(cx, |cx| change_rows(&tree, cx), LIST);
}

#[gpui::test]
fn the_toggle_switches_between_a_flat_list_and_folders(cx: &mut TestAppContext) {
    let (shown, tree) = show(cx);
    let window = &shown.window;
    assert_eq!(
        window.tool_toolbar("vcs.changes", cx),
        ["vcs.changes.toggleLayout", "vcs.toggleOutput"]
    );
    assert_eq!(
        window.run_command("vcs.changes.toggleLayout", cx),
        CommandOutcome::Completed
    );
    wait_until_eq(
        cx,
        |cx| change_rows(&tree, cx),
        [
            "Staged",
            "s.txt",
            "Unstaged",
            "src",
            "b.txt",
            "a.txt",
            "Untracked",
            "new.txt",
        ],
    );
    window.run_command("vcs.changes.toggleLayout", cx);
    wait_until_eq(cx, |cx| change_rows(&tree, cx), LIST);
}

#[gpui::test]
fn a_new_status_moves_the_file_between_groups(cx: &mut TestAppContext) {
    let (shown, tree) = show(cx);
    shown.set_status(
        &[
            ("Staged", &[("a.txt", "modified"), ("s.txt", "modified")]),
            ("Unstaged", &[("src/b.txt", "modified")]),
            UNTRACKED,
        ],
        cx,
    );
    wait_until_eq(
        cx,
        |cx| change_rows(&tree, cx),
        [
            "Staged",
            "a.txt",
            "s.txt",
            "Unstaged",
            "b.txt",
            "Untracked",
            "new.txt",
        ],
    );
}

#[gpui::test]
fn click_opens_a_preview_diff_that_keeps_the_tree_focused_and_the_next_click_replaces(
    cx: &mut TestAppContext,
) {
    let (shown, tree) = show(cx);
    let window = &shown.window;
    tree.gesture("s.txt", "click", cx);
    wait_until_eq(
        cx,
        |cx| texts(window, cx),
        [("s1\n".to_owned(), "s2\n".to_owned())],
    );
    assert_eq!(window.composite_previews(cx), [true]);
    assert!(tree.is_focused(cx), "a click keeps the tree focused");
    assert_eq!(window.composite_titles(cx), ["Diff: s.txt"]);

    // The working file has no tab of its own.
    tree.gesture("b.txt", "click", cx);
    wait_until_eq(
        cx,
        |cx| texts(window, cx),
        [("b1\n".to_owned(), "b2\n".to_owned())],
    );
    assert_eq!(window.composite_titles(cx).len(), 1);
    assert_eq!(window.composite_previews(cx), [true]);
    assert!(window.document_texts(cx).is_empty());
}

#[gpui::test]
fn double_click_opens_a_regular_diff_and_a_second_request_reuses_it(cx: &mut TestAppContext) {
    let (shown, tree) = show(cx);
    let window = &shown.window;
    tree.gesture("s.txt", "doubleClick", cx);
    wait_until_eq(
        cx,
        |cx| texts(window, cx),
        [("s1\n".to_owned(), "s2\n".to_owned())],
    );
    assert_eq!(window.composite_previews(cx), [false]);
    assert!(!tree.is_focused(cx), "a double click focuses the diff");

    // Another file keeps its own diff, and the same file has one at most.
    tree.gesture("b.txt", "doubleClick", cx);
    wait_until_eq(cx, |cx| window.composite_titles(cx).len(), 2);
    tree.gesture("s.txt", "enter", cx);
    wait_until_eq(cx, |cx| texts(window, cx).len(), 1);
    assert_eq!(window.composite_titles(cx).len(), 2);
}

#[gpui::test]
fn a_gesture_on_a_row_whose_preview_is_open_activates_or_keeps_it(cx: &mut TestAppContext) {
    let (shown, tree) = show(cx);
    let window = &shown.window;
    tree.gesture("s.txt", "click", cx);
    wait_until_eq(cx, |cx| window.composite_previews(cx), [true]);

    // A click on the same row leaves the one preview as it is, and the tree
    // focused.
    tree.gesture("s.txt", "click", cx);
    assert_eq!(window.composite_previews(cx), [true]);
    assert!(tree.is_focused(cx));

    // Double-click keeps that diff instead of opening another.
    tree.gesture("s.txt", "doubleClick", cx);
    wait_until_eq(cx, |cx| window.composite_previews(cx), [false]);
    assert_eq!(window.composite_titles(cx).len(), 1);

    // A new preview does not replace the kept diff.
    tree.gesture("b.txt", "click", cx);
    wait_until_eq(cx, |cx| window.composite_titles(cx).len(), 2);
    assert_eq!(window.composite_previews(cx), [false, true]);
}

#[gpui::test]
fn an_untracked_diff_compares_nothing_with_the_working_file(cx: &mut TestAppContext) {
    let (shown, tree) = show(cx);
    tree.gesture("new.txt", "enter", cx);
    wait_until_eq(
        cx,
        |cx| texts(&shown.window, cx),
        [(String::new(), "new\n".to_owned())],
    );
}

#[gpui::test]
fn an_open_diff_follows_a_commit_in_place(cx: &mut TestAppContext) {
    let (shown, tree) = show(cx);
    let window = &shown.window;
    tree.gesture("a.txt", "doubleClick", cx);
    wait_until(cx, |cx| !texts(window, cx).is_empty());
    shown.set_baselines(&[("a.txt", "a2\n", None)], cx);
    wait_until_eq(
        cx,
        |cx| texts(window, cx),
        [("a2\n".to_owned(), "a2\n".to_owned())],
    );
    assert_eq!(window.composite_titles(cx).len(), 1);
}

#[gpui::test]
fn a_chain_of_changed_folders_is_one_row_and_its_action_gets_the_deepest_folder(
    cx: &mut TestAppContext,
) {
    let (shown, tree) = show(cx);
    shown.window.run_command("vcs.changes.toggleLayout", cx);
    std::fs::create_dir_all(shown.root().join("x/y")).unwrap();
    shown.set_status(
        &[
            STAGED,
            (
                "Unstaged",
                &[
                    ("a.txt", "modified"),
                    ("src/b.txt", "modified"),
                    ("x/y/z.txt", "modified"),
                ],
            ),
            UNTRACKED,
        ],
        cx,
    );
    wait_until(cx, |cx| tree.labels(cx).contains(&"x/y".to_owned()));

    let id = tree.row_id("x/y", cx).unwrap();
    tree.invoke(&id, "test.vcs.act", cx);
    wait_until_eq(
        cx,
        |cx| shown.calls(cx),
        [json!({
            "call": "act",
            "repository": uri(shown.root()),
            "group": "unstaged",
            "path": uri(&shown.root().join("x/y")),
        })],
    );
}
