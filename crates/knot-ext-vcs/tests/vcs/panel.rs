//! The commit panel of the Changes tool window over the fake backend.
use gpui::TestAppContext;
use serde_json::json;

use super::fake::{Repository, uri};
use knot::test_support::{CommandOutcome, TestWindow, resolved_tempdir, wait_until, wait_until_eq};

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
            ("Commit Message History…".to_owned(), true),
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

/// The name of the repository's folder.
fn name_of(root: &std::path::Path) -> String {
    root.file_name().unwrap().to_string_lossy().into_owned()
}

/// The text of the panel's editor.
fn draft(window: &TestWindow, cx: &mut TestAppContext) -> String {
    window.tool_editors(TOOL, cx).swap_remove(0)
}

/// Whether the panel's Commit button is disabled.
fn commit_disabled(window: &TestWindow, cx: &mut TestAppContext) -> bool {
    let (label, disabled) = window.tool_buttons(TOOL, cx).pop().unwrap();
    assert_eq!(label, "Commit");
    disabled
}

/// Empties the panel's editor.
fn clear_message(window: &TestWindow, cx: &mut TestAppContext) {
    window.focus_tool_editor(TOOL, cx);
    window.run_command("editor.select-all", cx);
    window.press("backspace", cx);
    wait_until_eq(cx, |cx| draft(window, cx), "");
}

/// Toggles the panel's option `option` of the repository, as its checkbox does.
fn toggle(repository: &Repository, option: &str, cx: &mut TestAppContext) {
    let root = uri(repository.root());
    let arguments = [
        ("backend", "fake"),
        ("repository", &root),
        ("option", option),
    ];
    assert_eq!(
        repository
            .window
            .run_command_with("vcs.commit.toggleOption", &arguments, cx),
        CommandOutcome::Completed
    );
}

/// The message and options of each commit the backend was asked for.
fn commits(repository: &Repository, cx: &mut TestAppContext) -> Vec<serde_json::Value> {
    repository
        .calls(cx)
        .iter()
        .map(|call| json!([call["message"], call["options"]]))
        .collect()
}

#[gpui::test]
fn commit_is_enabled_while_there_is_a_message(cx: &mut TestAppContext) {
    let (repository, _tree) = show(cx);
    let window = &repository.window;
    assert!(commit_disabled(window, cx));
    write_message(window, "Fix it", cx);
    wait_until(cx, |cx| !commit_disabled(window, cx));
    clear_message(window, cx);
    wait_until(cx, |cx| commit_disabled(window, cx));
}

#[gpui::test]
fn a_blank_message_is_refused_except_when_amending(cx: &mut TestAppContext) {
    let (repository, _tree) = show(cx);
    let window = &repository.window;
    write_message(window, "  ", cx);
    window.run_command("vcs.commit", cx);
    wait_until_eq(
        cx,
        |cx| window.message(cx).as_deref().map(str::to_owned),
        Some("Enter a commit message.".to_owned()),
    );
    assert!(repository.calls(cx).is_empty());

    toggle(&repository, "amend", cx);
    wait_until_eq(cx, |cx| draft(window, cx), "previous message");
    clear_message(window, cx);
    window.run_command("vcs.commit", cx);
    wait_until_eq(cx, |cx| commits(&repository, cx), [json!(["", ["amend"]])]);
}

#[gpui::test]
fn another_option_keeps_the_suggested_message_and_the_users_draft_behind_it(
    cx: &mut TestAppContext,
) {
    let (repository, _tree) = show(cx);
    let window = &repository.window;
    write_message(window, "my draft", cx);
    toggle(&repository, "amend", cx);
    toggle(&repository, "signoff", cx);
    assert_eq!(draft(window, cx), "previous message");
    toggle(&repository, "amend", cx);
    wait_until_eq(cx, |cx| draft(window, cx), "my draft");
}

#[gpui::test]
fn a_commit_turns_its_options_off(cx: &mut TestAppContext) {
    let (repository, _tree) = show(cx);
    let window = &repository.window;
    toggle(&repository, "signoff", cx);
    for message in ["First", "Second"] {
        write_message(window, message, cx);
        window.run_command("vcs.commit", cx);
        wait_until_eq(cx, |cx| draft(window, cx), "");
    }
    assert_eq!(
        commits(&repository, cx),
        [json!(["First", ["signoff"]]), json!(["Second", []])]
    );
}

#[gpui::test]
fn the_header_follows_the_ref(cx: &mut TestAppContext) {
    let (repository, _tree) = show(cx);
    let window = &repository.window;
    let name = name_of(repository.root());
    let status = json!({ "files": [], "groups": [], "ref": { "label": "feature" } });
    repository.set(json!({ "status": status }), cx);
    wait_until_eq(
        cx,
        |cx| window.tool_labels(TOOL, cx),
        [format!("Commit to {name} on feature")],
    );
}

#[gpui::test]
fn the_message_keys_work_only_in_the_changes_tool_window(cx: &mut TestAppContext) {
    let (repository, _tree) = show(cx);
    let window = &repository.window;
    write_message(window, "Message", cx);
    window.open_path(&repository.root().join("a.txt"), cx);
    window.focus_document(cx);
    for command in [
        "vcs.commit.fromMessage",
        "vcs.commitMessageHistory.fromMessage",
    ] {
        assert_eq!(
            window.run_command(command, cx),
            CommandOutcome::Unavailable,
            "{command}"
        );
    }
    assert!(repository.calls(cx).is_empty());
}

#[gpui::test]
fn the_history_command_says_so_without_an_earlier_message(cx: &mut TestAppContext) {
    let (repository, _tree) = show(cx);
    let window = &repository.window;
    window.run_command("vcs.commitMessageHistory", cx);
    wait_until(cx, |cx| {
        window.message(cx).as_deref() == Some("No earlier commit messages.")
    });
}

/// `show` with a second repository in a root of its own, whose `b.txt` is staged.
fn show_two(
    cx: &mut TestAppContext,
) -> (Repository, knot::test_support::TestTree, tempfile::TempDir) {
    let (repository, tree) = show(cx);
    let other = resolved_tempdir();
    std::fs::write(other.path().join("b.txt"), "b2\n").unwrap();
    let root = uri(other.path());
    let file = uri(&other.path().join("b.txt"));
    let status = json!({
        "files": [{ "file": file, "status": "modified" }],
        "groups": [{ "id": "staged", "label": "Staged", "files": [file], "actions": [] }],
    });
    repository.set(
        json!({
            "repository": root,
            "files": { file.as_str(): { "text": "b1\n" } },
            "status": status,
        }),
        cx,
    );
    repository
        .window
        .set_roots(&[&uri(repository.root()), &root], cx);
    wait_until(cx, |cx| tree.labels(cx).contains(&"b.txt".to_owned()));
    (repository, tree, other)
}

/// Waits until the panel commits to the repository at `root`.
fn wait_for_repository(window: &TestWindow, root: &std::path::Path, cx: &mut TestAppContext) {
    let label = format!("Commit to {}", name_of(root));
    wait_until_eq(cx, |cx| window.tool_labels(TOOL, cx), [label]);
}

#[gpui::test]
fn choosing_a_repository_shows_its_own_draft_and_commits_to_it(cx: &mut TestAppContext) {
    let (repository, _tree, other) = show_two(cx);
    let window = &repository.window;
    wait_for_repository(window, repository.root(), cx);
    write_message(window, "first", cx);
    let choose = |root: &std::path::Path, cx: &mut TestAppContext| {
        let id = format!("fake\0{}", uri(root).trim_end_matches('/'));
        window.run_command_with("vcs.commit.chooseRepository", &[("choice", &id)], cx);
        wait_for_repository(window, root, cx);
    };
    choose(other.path(), cx);
    assert_eq!(draft(window, cx), "");
    write_message(window, "second", cx);
    window.run_command("vcs.commit", cx);
    wait_until_eq(cx, |cx| repository.calls(cx).len(), 1);
    let call = repository.calls(cx).remove(0);
    let root = uri(other.path());
    assert_eq!(call["message"], "second");
    assert_eq!(
        call["repository"].as_str().unwrap().trim_end_matches('/'),
        root.trim_end_matches('/')
    );
    choose(repository.root(), cx);
    assert_eq!(draft(window, cx), "first");
}

#[gpui::test]
fn the_palettes_choose_repository_asks_with_a_picker(cx: &mut TestAppContext) {
    let (repository, _tree, other) = show_two(cx);
    let window = &repository.window;
    let names = [name_of(repository.root()), name_of(other.path())];
    let command = window.start_command("vcs.commit.chooseRepository", cx);
    wait_until_eq(cx, |cx| window.picker_labels(cx), names.clone());
    window.type_input(&names[1], cx);
    wait_until_eq(cx, |cx| window.picker_labels(cx), [names[1].clone()]);
    window.press("enter", cx);
    assert_eq!(command.finish(cx), CommandOutcome::Completed);
    wait_for_repository(window, other.path(), cx);
}

#[gpui::test]
fn the_panel_commits_to_the_repository_of_the_last_chosen_file(cx: &mut TestAppContext) {
    let (repository, tree, other) = show_two(cx);
    let window = &repository.window;
    wait_for_repository(window, repository.root(), cx);
    tree.gesture("b.txt", "click", cx);
    wait_for_repository(window, other.path(), cx);
}
