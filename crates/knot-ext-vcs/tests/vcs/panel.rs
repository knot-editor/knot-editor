//! The commit panel of the Changes tool window over the fake backend.
use gpui::TestAppContext;
use serde_json::json;

use super::fake::{Repository, uri};
use knot::test_support::{TestWindow, wait_until, wait_until_eq};

const TOOL: &str = "vcs.changes";

/// A repository with a staged `a.txt`, with the Changes tool window showing
/// its panel.
fn show(cx: &mut TestAppContext) -> (Repository, knot::test_support::TestTree) {
    let repository = Repository::launch(&[("a.txt", "a2\n")], true, &[], cx);
    repository.set_status(&[("Staged", &[("a.txt", "modified")])], cx);
    let window = &repository.window;
    let tree = window.tree("vcs.changes.tree", cx);
    wait_until_eq(cx, |cx| crate::change_rows(&tree, cx), ["Staged", "a.txt"]);
    wait_until_eq(cx, |cx| window.tool_editors(TOOL, cx).len(), 1);
    (repository, tree)
}

/// Types `message` in the panel's editor.
fn write_message(window: &TestWindow, message: &str, cx: &mut TestAppContext) {
    window.focus_tool_editor(TOOL, cx);
    window.type_input(message, cx);
    wait_until_eq(
        cx,
        |cx| window.tool_editors(TOOL, cx).swap_remove(0),
        message,
    );
}

#[gpui::test]
fn the_focus_command_reaches_the_message_editor(cx: &mut TestAppContext) {
    let (repository, tree) = show(cx);
    let window = &repository.window;
    tree.focus(cx);
    assert!(!window.tool_editor_focused(TOOL, cx));
    window.press(
        if cfg!(target_os = "macos") {
            "secondary-alt-c"
        } else {
            "ctrl-alt-c"
        },
        cx,
    );
    wait_until(cx, |cx| window.tool_editor_focused(TOOL, cx));
}

#[gpui::test]
fn the_history_picker_recalls_an_earlier_message(cx: &mut TestAppContext) {
    let (repository, _tree) = show(cx);
    let window = &repository.window;
    for message in ["First", "Second"] {
        write_message(window, message, cx);
        window.run_command("vcs.commit", cx);
        wait_until(cx, |cx| window.tool_editors(TOOL, cx)[0].is_empty());
    }
    let root = uri(repository.root());
    assert_eq!(
        repository.calls(cx),
        ["First", "Second"].map(|message| {
            json!({ "call": "commit", "repository": root, "message": message, "options": [] })
        })
    );

    window.focus_tool_editor(TOOL, cx);
    window.press("ctrl-m", cx);
    wait_until_eq(cx, |cx| window.picker_labels(cx), ["Second", "First"]);
    window.type_input("First", cx);
    wait_until_eq(cx, |cx| window.picker_labels(cx), ["First"]);
    window.press("enter", cx);
    wait_until_eq(
        cx,
        |cx| window.tool_editors(TOOL, cx).swap_remove(0),
        "First",
    );
}

#[gpui::test]
fn the_header_names_the_repository_above_the_message(cx: &mut TestAppContext) {
    let (repository, _tree) = show(cx);
    let window = &repository.window;
    let name = repository
        .root()
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    wait_until_eq(
        cx,
        |cx| window.tool_labels(TOOL, cx),
        [format!("Commit to {name}")],
    );
    assert_eq!(
        window.tool_buttons(TOOL, cx),
        [
            ("Commit Message History…".to_owned(), false),
            ("Commit".to_owned(), true)
        ]
    );
    assert_eq!(
        window.tool_placeholder(TOOL, cx).as_deref(),
        Some(if cfg!(target_os = "macos") {
            "Commit message (⌘⏎ to commit)"
        } else {
            "Commit message (Ctrl+⏎ to commit)"
        })
    );
}
