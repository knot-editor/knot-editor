//! Staging, unstaging, and discarding through the Git backend, from the
//! Changes view, the hunk popup, and the editor, over temporary repositories
//! made with the `git` program. Git reports its own writes, so no test needs
//! the file watcher.
use std::path::Path;

use gpui::TestAppContext;

use knot::test_support::git::{git, repository};
use knot::test_support::{
    CommandOutcome, TestProduct, TestTree, TestWindow, advance, resolved_tempdir, wait_until,
    wait_until_eq,
};

const BASE: &str = "a\nb\nc\nd\n";

fn write(directory: &Path, name: &str, content: &str) {
    let path = directory.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, content).unwrap();
}

fn uri(path: &Path) -> String {
    url::Url::from_file_path(path).unwrap().to_string()
}

/// What `git diff --cached` shows for `file`: the added and removed lines.
#[track_caller]
pub(crate) fn cached_changes(directory: &Path, file: &str) -> Vec<String> {
    git(directory, &["diff", "--cached", "--unified=0", "--", file])
        .lines()
        .filter(|line| {
            (line.starts_with('+') || line.starts_with('-'))
                && !line.starts_with("+++")
                && !line.starts_with("---")
        })
        .map(str::to_owned)
        .collect()
}

const TREE: [&str; 8] = [
    "Staged",
    "s.txt",
    "Unstaged",
    "src",
    "b.txt",
    "a.txt",
    "Untracked",
    "new.txt",
];

/// A repository whose `s.txt` is staged, `a.txt` and `src/b.txt` are edited,
/// and `new.txt` is untracked, after `prepare` has run on it, shown in the
/// Changes view of a native window, which prompts need, once its rows are
/// `rows` in the tree layout.
fn show(
    prepare: impl FnOnce(&Path),
    rows: &[&str],
    cx: &mut TestAppContext,
) -> (TestProduct, TestWindow, TestTree, tempfile::TempDir) {
    let directory = resolved_tempdir();
    let root = directory.path();
    git(root, &["init", "-q", "-b", "main"]);
    write(root, "a.txt", "a1\n");
    write(root, "s.txt", "s1\n");
    write(root, "src/b.txt", "b1\n");
    git(root, &["add", "."]);
    git(root, &["commit", "-q", "-m", "base"]);
    write(root, "s.txt", "s2\n");
    git(root, &["add", "s.txt"]);
    write(root, "a.txt", "a2\n");
    write(root, "src/b.txt", "b2\n");
    write(root, "new.txt", "new\n");
    prepare(root);

    let product = TestProduct::launch_windowed(knot_ext_vcs::PACKAGES, cx);
    product.set_setting("vcs.changes.layout", "tree".into(), cx);
    let window = product.active_window(cx);
    window.set_roots(&[&uri(root)], cx);
    let tree = window.tree("vcs.changes.tree", cx);
    wait_until_eq(cx, |cx| crate::change_rows(&tree, cx), rows);
    (product, window, tree, directory)
}

/// `git status --porcelain` of the repository.
fn porcelain(directory: &Path) -> String {
    git(
        directory,
        &["status", "--porcelain", "--untracked-files=all"],
    )
}

/// Runs the action of `row` and, when it asks, answers the prompt with `answer`.
fn act(tree: &TestTree, row: &str, command: &str, answer: Option<&str>, cx: &mut TestAppContext) {
    let id = tree.row_id(row, cx).unwrap();
    let Some(answer) = answer else {
        tree.invoke(&id, command, cx);
        return;
    };
    // An action invoked while the previous one still holds the Git lock is ignored.
    wait_until(cx, |cx| {
        if !cx.has_pending_prompt() {
            tree.invoke(&id, command, cx);
        }
        cx.has_pending_prompt()
    });
    cx.simulate_prompt_answer(answer);
}

/// Runs the action of `row` until `root`'s status is `expected`: an action
/// invoked while the previous one still holds the Git lock is ignored.
fn act_until(
    tree: &TestTree,
    row: &str,
    command: &str,
    root: &Path,
    expected: &str,
    cx: &mut TestAppContext,
) {
    wait_until_eq(
        cx,
        |cx| {
            if porcelain(root) != expected {
                let id = tree.row_id(row, cx).unwrap();
                tree.invoke(&id, command, cx);
            }
            porcelain(root)
        },
        expected,
    );
}

#[gpui::test]
fn stage_acts_on_a_file_a_folder_and_a_group(cx: &mut TestAppContext) {
    let (_product, _window, tree, directory) = show(|_| {}, &TREE, cx);
    let root = directory.path();

    act_until(
        &tree,
        "a.txt",
        "git.stage",
        root,
        "M  a.txt\nM  s.txt\n M src/b.txt\n?? new.txt\n",
        cx,
    );

    act_until(
        &tree,
        "src",
        "git.stage",
        root,
        "M  a.txt\nM  s.txt\nM  src/b.txt\n?? new.txt\n",
        cx,
    );

    act_until(
        &tree,
        "Untracked",
        "git.stage",
        root,
        "M  a.txt\nA  new.txt\nM  s.txt\nM  src/b.txt\n",
        cx,
    );
    wait_until_eq(
        cx,
        |cx| crate::change_rows(&tree, cx),
        ["Staged", "src", "b.txt", "a.txt", "new.txt", "s.txt"],
    );
}

#[gpui::test]
fn the_stage_key_acts_on_the_selected_rows_of_several_groups(cx: &mut TestAppContext) {
    let (_product, _window, tree, directory) = show(|_| {}, &TREE, cx);
    let rows = ["src", "new.txt"].map(|row| tree.row_id(row, cx).unwrap());
    tree.press_on(&[&rows[0], &rows[1]], "secondary-alt-a", cx);
    wait_until_eq(
        cx,
        |_| porcelain(directory.path()),
        " M a.txt\nA  new.txt\nM  s.txt\nM  src/b.txt\n",
    );
}

#[gpui::test]
fn unstage_acts_on_a_file_and_a_group(cx: &mut TestAppContext) {
    let (_product, _window, tree, directory) = show(
        |root| drop(git(root, &["add", "a.txt", "src"])),
        &[
            "Staged",
            "src",
            "b.txt",
            "a.txt",
            "s.txt",
            "Untracked",
            "new.txt",
        ],
        cx,
    );
    let root = directory.path();

    act_until(
        &tree,
        "s.txt",
        "git.unstage",
        root,
        "M  a.txt\n M s.txt\nM  src/b.txt\n?? new.txt\n",
        cx,
    );

    wait_until_eq(
        cx,
        |cx| crate::change_rows(&tree, cx),
        [
            "Staged",
            "src",
            "b.txt",
            "a.txt",
            "Unstaged",
            "s.txt",
            "Untracked",
            "new.txt",
        ],
    );
    act_until(
        &tree,
        "Staged",
        "git.unstage",
        root,
        " M a.txt\n M s.txt\n M src/b.txt\n?? new.txt\n",
        cx,
    );
}

#[gpui::test]
fn discard_restores_tracked_files_and_deletes_untracked_ones_after_asking(cx: &mut TestAppContext) {
    let (_product, _window, tree, directory) = show(|_| {}, &TREE, cx);
    let root = directory.path();

    act(&tree, "a.txt", "git.discard", Some("Cancel"), cx);
    assert_eq!(std::fs::read_to_string(root.join("a.txt")).unwrap(), "a2\n");

    act(&tree, "a.txt", "git.discard", Some("Discard"), cx);
    wait_until(cx, |_| {
        // `git restore` unlinks the file before it recreates it.
        std::fs::read_to_string(root.join("a.txt")).is_ok_and(|text| text == "a1\n")
    });
    assert_eq!(porcelain(root), "M  s.txt\n M src/b.txt\n?? new.txt\n");
    wait_until(cx, |cx| !tree.labels(cx).contains(&"a.txt".to_owned()));

    act(&tree, "Untracked", "git.discard", Some("Delete"), cx);
    wait_until(cx, |_| !root.join("new.txt").exists());
    assert_eq!(
        std::fs::read_to_string(root.join("src/b.txt")).unwrap(),
        "b2\n"
    );
}

#[gpui::test]
fn discard_including_staged_restores_head_and_unstages_an_added_file(cx: &mut TestAppContext) {
    let (_product, _window, tree, directory) = show(
        |root| drop(git(root, &["add", "new.txt"])),
        &[
            "Staged", "new.txt", "s.txt", "Unstaged", "src", "b.txt", "a.txt",
        ],
        cx,
    );
    let root = directory.path();

    act(
        &tree,
        "Staged",
        "git.discardWithStaged",
        Some("Discard"),
        cx,
    );
    wait_until_eq(
        cx,
        |_| porcelain(root),
        " M a.txt\n M src/b.txt\n?? new.txt\n",
    );
    assert_eq!(std::fs::read_to_string(root.join("s.txt")).unwrap(), "s1\n");
    assert_eq!(
        std::fs::read_to_string(root.join("new.txt")).unwrap(),
        "new\n"
    );
}

#[gpui::test]
fn discard_file_restores_the_focused_file_and_reloads_its_document(cx: &mut TestAppContext) {
    let (_product, window, _tree, directory) = show(|_| {}, &TREE, cx);
    let root = directory.path();
    window.open_path(&root.join("a.txt"), cx);
    wait_until_eq(cx, |cx| window.document_texts(cx), ["a2\n"]);
    // The command is unavailable until the file's repository is resolved,
    // which its change mark shows.
    wait_until_eq(cx, |cx| window.gutter_bars(0, cx).len(), 1);
    window.append("unsaved\n", cx);
    window.focus_document(cx);

    let command = window.start_command("vcs.discardFile", cx);
    wait_until(cx, |cx| cx.has_pending_prompt());
    cx.simulate_prompt_answer("Cancel");
    assert_eq!(command.finish(cx), CommandOutcome::Completed);
    assert_eq!(std::fs::read_to_string(root.join("a.txt")).unwrap(), "a2\n");

    let command = window.start_command("vcs.discardFile", cx);
    wait_until(cx, |cx| cx.has_pending_prompt());
    cx.simulate_prompt_answer("Discard");
    assert_eq!(command.finish(cx), CommandOutcome::Completed);
    assert_eq!(std::fs::read_to_string(root.join("a.txt")).unwrap(), "a1\n");
    wait_until_eq(cx, |cx| window.document_texts(cx), ["a1\n"]);
    assert_eq!(window.document_tabs(cx), [("a.txt".to_owned(), false)]);
}

#[gpui::test]
fn staging_logs_the_command_in_the_version_control_output(cx: &mut TestAppContext) {
    let (_product, window, tree, directory) = show(|_| {}, &TREE, cx);

    act(&tree, "a.txt", "git.stage", None, cx);
    wait_until_eq(
        cx,
        |_| porcelain(directory.path()),
        "M  a.txt\nM  s.txt\n M src/b.txt\n?? new.txt\n",
    );
    let root = uri(directory.path());
    let block = format!("[git] {root}\n$ git add -A -- a.txt\nDone\n\n");
    wait_until_eq(cx, |cx| window.tool_text("vcs.output", cx), Some(block));
}

/// A native window, which clicks need, showing `file.txt` of a repository
/// whose HEAD holds `files`, after the working file is written as `text`
/// when given.
fn open(
    files: &[(&str, &[u8])],
    text: Option<&str>,
    cx: &mut TestAppContext,
) -> (TestProduct, TestWindow, tempfile::TempDir) {
    let directory = resolved_tempdir();
    repository(directory.path(), files);
    if let Some(text) = text {
        std::fs::write(directory.path().join("file.txt"), text).unwrap();
    }
    let product = TestProduct::launch_windowed(knot_ext_vcs::PACKAGES, cx);
    let window = product.active_window(cx);
    window.set_roots(&[&uri(directory.path())], cx);
    window.open_path(&directory.path().join("file.txt"), cx);
    (product, window, directory)
}

fn bars(window: &TestWindow, cx: &mut TestAppContext) -> Vec<(usize, &'static str, String)> {
    window.gutter_bars(0, cx)
}

#[gpui::test]
fn stage_hunk_and_unstage_hunk_from_the_popup_change_only_that_hunk(cx: &mut TestAppContext) {
    let (_product, window, directory) =
        open(&[("file.txt", BASE.as_bytes())], Some("a\nB\nc\nD\n"), cx);
    let colors = |first: &str, second: &str| {
        vec![(1, "bar", first.to_owned()), (3, "bar", second.to_owned())]
    };
    wait_until_eq(
        cx,
        |cx| bars(&window, cx),
        colors("diff.modified", "diff.modified"),
    );
    window.focus_document(cx);

    window.click_gutter_bar(1, cx);
    wait_until(cx, |cx| !window.zones(cx).is_empty());
    window.click_zone_button("Stage Hunk", cx);
    wait_until_eq(
        cx,
        |cx| bars(&window, cx),
        colors("diff.modified.staged", "diff.modified"),
    );
    assert_eq!(cached_changes(directory.path(), "file.txt"), ["-b", "+B"]);

    // Unstage Hunk takes clicks once Stage Hunk has finished.
    wait_until(cx, |cx| {
        window.zones(cx).first().is_some_and(|zone| {
            zone.buttons.contains(&"Unstage Hunk".to_owned()) && zone.running.is_none()
        })
    });
    window.click_zone_button("Unstage Hunk", cx);
    wait_until_eq(
        cx,
        |cx| bars(&window, cx),
        colors("diff.modified", "diff.modified"),
    );
    assert!(cached_changes(directory.path(), "file.txt").is_empty());
}

#[gpui::test]
fn stage_hunk_on_a_staged_rename_stages_only_the_edit(cx: &mut TestAppContext) {
    let directory = resolved_tempdir();
    repository(directory.path(), &[("old.txt", BASE.as_bytes())]);
    git(directory.path(), &["mv", "old.txt", "file.txt"]);
    write(directory.path(), "file.txt", "a\nB\nc\nd\n");
    let product = TestProduct::launch_windowed(knot_ext_vcs::PACKAGES, cx);
    let window = product.active_window(cx);
    window.set_roots(&[&uri(directory.path())], cx);
    window.open_path(&directory.path().join("file.txt"), cx);
    wait_until_eq(
        cx,
        |cx| bars(&window, cx),
        [(1, "bar", "diff.modified".to_owned())],
    );
    window.focus_document(cx);
    window.click_gutter_bar(1, cx);
    wait_until(cx, |cx| !window.zones(cx).is_empty());
    window.click_zone_button("Stage Hunk", cx);
    wait_until_eq(
        cx,
        |cx| bars(&window, cx),
        [(1, "bar", "diff.modified.staged".to_owned())],
    );
    assert_eq!(
        git(directory.path(), &["show", ":file.txt"]),
        "a\nB\nc\nd\n"
    );
}

#[gpui::test]
fn stage_hunk_stages_an_unsaved_edit_as_the_editor_shows_it(cx: &mut TestAppContext) {
    let (_product, window, directory) = open(&[("file.txt", BASE.as_bytes())], None, cx);
    window.focus_document(cx);
    window.press("X", cx);
    advance(cx, super::DEBOUNCE);
    wait_until_eq(
        cx,
        |cx| bars(&window, cx),
        [(0, "bar", "diff.modified".to_owned())],
    );
    window.click_gutter_bar(0, cx);
    wait_until(cx, |cx| !window.zones(cx).is_empty());
    window.click_zone_button("Stage Hunk", cx);
    wait_until_eq(
        cx,
        |cx| bars(&window, cx),
        [(0, "bar", "diff.modified.staged".to_owned())],
    );
    assert_eq!(cached_changes(directory.path(), "file.txt"), ["-a", "+Xa"]);
    assert_eq!(
        std::fs::read_to_string(directory.path().join("file.txt")).unwrap(),
        BASE
    );
}

#[gpui::test]
fn stage_hunk_stores_the_index_entry_as_the_clean_filters_make_it(cx: &mut TestAppContext) {
    let (_product, window, directory) = open(
        &[
            (".gitattributes", b"*.txt text eol=crlf\n"),
            ("file.txt", BASE.as_bytes()),
        ],
        Some("a\r\nB\r\nc\r\nd\r\n"),
        cx,
    );
    wait_until_eq(
        cx,
        |cx| bars(&window, cx),
        [(1, "bar", "diff.modified".to_owned())],
    );
    window.focus_document(cx);
    window.click_gutter_bar(1, cx);
    wait_until(cx, |cx| !window.zones(cx).is_empty());
    window.click_zone_button("Stage Hunk", cx);
    wait_until_eq(
        cx,
        |cx| bars(&window, cx),
        [(1, "bar", "diff.modified.staged".to_owned())],
    );
    // The index holds LF text, so the staged change is the one line.
    assert_eq!(cached_changes(directory.path(), "file.txt"), ["-b", "+B"]);
}

#[gpui::test]
fn stage_file_and_unstage_file_move_the_whole_file_through_the_index(cx: &mut TestAppContext) {
    let (_product, window, directory) =
        open(&[("file.txt", BASE.as_bytes())], Some("a\nB\nc\nD\n"), cx);
    let both = |color: &str| vec![(1, "bar", color.to_owned()), (3, "bar", color.to_owned())];
    wait_until_eq(cx, |cx| bars(&window, cx), both("diff.modified"));
    window.focus_document(cx);

    assert_eq!(
        window.run_command("vcs.stageFile", cx),
        CommandOutcome::Completed
    );
    wait_until_eq(cx, |cx| bars(&window, cx), both("diff.modified.staged"));
    assert_eq!(
        cached_changes(directory.path(), "file.txt"),
        ["-b", "+B", "-d", "+D"]
    );

    assert_eq!(
        window.run_command("vcs.unstageFile", cx),
        CommandOutcome::Completed
    );
    wait_until_eq(cx, |cx| bars(&window, cx), both("diff.modified"));
    assert!(cached_changes(directory.path(), "file.txt").is_empty());
}

#[gpui::test]
fn stage_file_stages_an_unsaved_edit_and_an_untracked_file(cx: &mut TestAppContext) {
    let (_product, window, directory) = open(&[("file.txt", BASE.as_bytes())], None, cx);
    std::fs::write(directory.path().join("new.txt"), "n\n").unwrap();
    window.focus_document(cx);
    window.press("X", cx);
    advance(cx, super::DEBOUNCE);
    wait_until(cx, |cx| !bars(&window, cx).is_empty());
    assert_eq!(
        window.run_command("vcs.stageFile", cx),
        CommandOutcome::Completed
    );
    wait_until_eq(
        cx,
        |_| cached_changes(directory.path(), "file.txt"),
        ["-a", "+Xa"],
    );
    assert_eq!(
        std::fs::read_to_string(directory.path().join("file.txt")).unwrap(),
        BASE
    );

    window.open_path(&directory.path().join("new.txt"), cx);
    window.focus_document(cx);
    wait_until_eq(
        cx,
        |cx| window.run_command("vcs.stageFile", cx),
        CommandOutcome::Completed,
    );
    assert!(!git(directory.path(), &["ls-files", "--stage", "--", "new.txt"]).is_empty());
}

#[gpui::test]
fn the_stage_file_keys_stage_and_unstage_the_focused_file(cx: &mut TestAppContext) {
    let (_product, window, directory) =
        open(&[("file.txt", BASE.as_bytes())], Some("a\nB\nc\nD\n"), cx);
    wait_until_eq(cx, |cx| bars(&window, cx).len(), 2);
    window.focus_document(cx);

    window.press("secondary-alt-a", cx);
    wait_until(cx, |_| {
        cached_changes(directory.path(), "file.txt") == ["-b", "+B", "-d", "+D"]
    });
    // The keys are skipped while Git is busy staging, which is over once the
    // gutter shows the staged change.
    let staged = |line| (line, "bar", "diff.modified.staged".to_owned());
    wait_until_eq(cx, |cx| bars(&window, cx), vec![staged(1), staged(3)]);
    window.press("secondary-alt-shift-a", cx);
    wait_until(cx, |_| {
        cached_changes(directory.path(), "file.txt").is_empty()
    });
}

#[gpui::test]
fn the_stage_file_keys_act_on_the_selected_changes_row(cx: &mut TestAppContext) {
    let (_product, window, tree, directory) = show(|_| {}, &TREE, cx);
    let root = directory.path();

    tree.gesture("a.txt", "click", cx);
    window.press("secondary-alt-a", cx);
    wait_until_eq(
        cx,
        |_| porcelain(root),
        "M  a.txt\nM  s.txt\n M src/b.txt\n?? new.txt\n".to_owned(),
    );
}

#[gpui::test]
fn the_stage_hunk_key_stages_the_hunk_and_moves_to_the_next(cx: &mut TestAppContext) {
    let (_product, window, directory) =
        open(&[("file.txt", BASE.as_bytes())], Some("a\nB\nc\nD\n"), cx);
    wait_until_eq(cx, |cx| bars(&window, cx).len(), 2);
    window.focus_document(cx);
    window.set_view(2, 2, 0, cx);

    window.press(
        if cfg!(target_os = "macos") {
            "secondary-y"
        } else {
            "ctrl-alt-y"
        },
        cx,
    );
    wait_until_eq(cx, |cx| window.editors(cx)[0].caret, 6);
    assert_eq!(cached_changes(directory.path(), "file.txt"), ["-b", "+B"]);
}
