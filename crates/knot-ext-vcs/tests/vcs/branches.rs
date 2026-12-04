//! The Git picker and the branch commands in the launched product, over
//! temporary repositories with a local bare remote.
use std::path::Path;
use std::process::Command;

use gpui::TestAppContext;
use knot::test_support::{CommandOutcome, TestProduct, TestWindow, resolved_tempdir, wait_until};

fn git(directory: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(["-c", "user.name=T", "-c", "user.email=t@example.com"])
        .args(["-c", "commit.gpgsign=false"])
        .args(args)
        .current_dir(directory)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

fn uri(path: &Path) -> String {
    url::Url::from_file_path(path).unwrap().to_string()
}

/// A repository on `main` with one commit and a branch `other`; with a
/// `remote`, `main` and `remote-only` are also pushed to a bare remote.
fn repository(directory: &Path, remote: Option<&Path>) {
    git(directory, &["init", "-q", "-b", "main"]);
    std::fs::write(directory.join("a.txt"), "a\n").unwrap();
    git(directory, &["add", "."]);
    git(directory, &["commit", "-q", "-m", "base"]);
    git(directory, &["branch", "other"]);
    if let Some(remote) = remote {
        git(remote, &["init", "-q", "--bare", "-b", "main"]);
        git(
            directory,
            &["remote", "add", "origin", remote.to_str().unwrap()],
        );
        git(directory, &["branch", "remote-only"]);
        git(directory, &["push", "-q", "origin", "main", "remote-only"]);
        git(directory, &["branch", "-D", "remote-only"]);
        git(directory, &["fetch", "-q", "origin"]);
    }
}

fn launch(cx: &mut TestAppContext) -> (TestProduct, TestWindow) {
    let product = TestProduct::launch_windowed(knot_ext_vcs::PACKAGES, cx);
    let window = product.active_window(cx);
    (product, window)
}

fn current(directory: &Path) -> String {
    git(directory, &["branch", "--show-current"])
}

fn branches(directory: &Path) -> Vec<String> {
    git(directory, &["branch", "--format=%(refname:short)"])
        .lines()
        .map(str::to_owned)
        .collect()
}

#[gpui::test]
fn the_picker_lists_actions_then_local_then_remote_branches(cx: &mut TestAppContext) {
    let directory = resolved_tempdir();
    let remote = resolved_tempdir();
    repository(directory.path(), Some(remote.path()));
    let (_product, window) = launch(cx);
    let _command =
        window.start_command_with_text("git.menu", &[("repository", &uri(directory.path()))], cx);
    wait_until(cx, |cx| !window.picker_labels(cx).is_empty());
    assert_eq!(
        window.picker_labels(cx),
        [
            "Pull",
            "Push",
            "Fetch",
            "New Branch…",
            "Stash…",
            "main",
            "other",
            "origin/main",
            "origin/remote-only"
        ]
    );
}

/// Opens the menu of `directory` and types `filter`, which leaves its rows.
fn open_menu(
    window: &TestWindow,
    directory: &Path,
    filter: &str,
    cx: &mut TestAppContext,
) -> knot::test_support::TestCommand {
    let command =
        window.start_command_with_text("git.menu", &[("repository", &uri(directory))], cx);
    wait_until(cx, |cx| !window.picker_labels(cx).is_empty());
    window.type_input(filter, cx);
    command
}

#[gpui::test]
fn a_branch_row_lists_its_actions_and_the_current_branch_only_renames(cx: &mut TestAppContext) {
    let directory = resolved_tempdir();
    let remote = resolved_tempdir();
    repository(directory.path(), Some(remote.path()));
    let (_product, window) = launch(cx);
    let _command = open_menu(&window, directory.path(), "other", cx);
    wait_until(cx, |cx| window.picker_labels(cx) == ["other"]);
    window.press("secondary-k", cx);
    assert_eq!(
        window.picker_labels(cx),
        ["Checkout", "Rename…", "Delete", "Merge into Current"]
    );
    window.press("escape", cx);
    window.press("secondary-a", cx);
    window.type_input("origin/remote-only", cx);
    wait_until(cx, |cx| window.picker_labels(cx) == ["origin/remote-only"]);
    window.press("secondary-k", cx);
    assert_eq!(window.picker_labels(cx), ["Checkout", "Merge into Current"]);
}

#[gpui::test]
fn the_merge_action_merges_the_branch_into_the_current_one(cx: &mut TestAppContext) {
    let directory = resolved_tempdir();
    repository(directory.path(), None);
    git(directory.path(), &["switch", "-q", "other"]);
    std::fs::write(directory.path().join("b.txt"), "b\n").unwrap();
    git(directory.path(), &["add", "."]);
    git(directory.path(), &["commit", "-q", "-m", "unmerged"]);
    git(directory.path(), &["switch", "-q", "main"]);
    let (_product, window) = launch(cx);
    let command = open_menu(&window, directory.path(), "other", cx);
    wait_until(cx, |cx| window.picker_labels(cx) == ["other"]);
    window.press("secondary-k", cx);
    window.press_each("down down down", cx);
    window.press("enter", cx);
    assert_eq!(command.finish(cx), CommandOutcome::Completed);
    assert!(directory.path().join("b.txt").exists());
}

#[gpui::test]
fn the_delete_action_removes_the_branch(cx: &mut TestAppContext) {
    let directory = resolved_tempdir();
    repository(directory.path(), None);
    let (_product, window) = launch(cx);
    let command = open_menu(&window, directory.path(), "other", cx);
    wait_until(cx, |cx| window.picker_labels(cx) == ["other"]);
    window.press("secondary-k", cx);
    window.press_each("down down", cx);
    window.press("enter", cx);
    assert_eq!(command.finish(cx), CommandOutcome::Completed);
    assert_eq!(branches(directory.path()), ["main"]);
}

#[gpui::test]
fn the_rename_action_renames_a_branch_that_is_not_current(cx: &mut TestAppContext) {
    let directory = resolved_tempdir();
    repository(directory.path(), None);
    let (_product, window) = launch(cx);
    let command = open_menu(&window, directory.path(), "other", cx);
    wait_until(cx, |cx| window.picker_labels(cx) == ["other"]);
    window.press("secondary-k", cx);
    window.press("down", cx);
    window.press("enter", cx);
    wait_until(cx, |cx| window.transient_open(cx));
    window.press("secondary-a", cx);
    window.type_input("renamed", cx);
    window.press("enter", cx);
    assert_eq!(command.finish(cx), CommandOutcome::Completed);
    assert_eq!(branches(directory.path()), ["main", "renamed"]);
    assert_eq!(current(directory.path()), "main");
}

#[gpui::test]
fn stash_opens_its_choices_as_a_nested_level(cx: &mut TestAppContext) {
    let directory = resolved_tempdir();
    repository(directory.path(), None);
    let (_product, window) = launch(cx);
    let _command = open_menu(&window, directory.path(), "Stash…", cx);
    wait_until(cx, |cx| window.picker_labels(cx) == ["Stash…"]);
    window.press("enter", cx);
    wait_until(cx, |cx| window.picker_labels(cx).len() == 5);
    assert_eq!(
        window.picker_labels(cx),
        [
            "Stash",
            "Stash Including Untracked",
            "Apply Stash…",
            "Pop Stash…",
            "Drop Stash…"
        ]
    );
    window.press("escape", cx);
    wait_until(cx, |cx| window.picker_labels(cx) == ["Stash…"]);
}

/// Two repositories as the roots of the window.
fn two_repositories(
    cx: &mut TestAppContext,
) -> (
    TestProduct,
    TestWindow,
    tempfile::TempDir,
    tempfile::TempDir,
) {
    let first = resolved_tempdir();
    let second = resolved_tempdir();
    repository(first.path(), None);
    repository(second.path(), None);
    git(second.path(), &["switch", "-q", "other"]);
    let (product, window) = launch(cx);
    window.set_roots(&[&uri(first.path()), &uri(second.path())], cx);
    (product, window, first, second)
}

fn name_of(directory: &Path) -> String {
    directory.file_name().unwrap().to_str().unwrap().to_owned()
}

#[gpui::test]
fn the_menu_of_a_multi_repo_window_lists_the_repositories_first(cx: &mut TestAppContext) {
    let (_product, window, first, second) = two_repositories(cx);
    let _command = window.start_command_with_text("git.menu", &[], cx);
    wait_until(cx, |cx| window.picker_labels(cx).len() == 2);
    assert_eq!(
        window.picker_labels(cx),
        [name_of(first.path()), name_of(second.path())]
    );
    window.press("down", cx);
    window.press("enter", cx);
    wait_until(cx, |cx| window.picker_labels(cx).len() > 2);
    assert_eq!(window.picker_labels(cx)[0], "Pull");
    // The second repository is on `other`, so it is the current branch there.
    assert!(window.picker_labels(cx).contains(&"main".to_owned()));
    window.press("left", cx);
    wait_until(cx, |cx| window.picker_labels(cx).len() == 2);
}

#[gpui::test]
fn the_ref_click_opens_the_menu_of_its_repository_above_the_list(cx: &mut TestAppContext) {
    let (_product, window, first, _second) = two_repositories(cx);
    let _command =
        window.start_command_with_text("git.menu", &[("repository", &uri(first.path()))], cx);
    wait_until(cx, |cx| {
        window
            .picker_labels(cx)
            .first()
            .is_some_and(|label| label == "Pull")
    });
    window.press("left", cx);
    wait_until(cx, |cx| window.picker_labels(cx).len() == 2);
}

#[gpui::test]
fn a_palette_command_asks_which_repository_in_a_multi_repo_window(cx: &mut TestAppContext) {
    let (_product, window, _first, second) = two_repositories(cx);
    let command = window.start_command_with_text("git.checkout", &[], cx);
    wait_until(cx, |cx| window.picker_labels(cx).len() == 2);
    window.press("down", cx);
    window.press("enter", cx);
    wait_until(cx, |cx| window.picker_labels(cx) == ["other", "main"]);
    window.press("down", cx);
    window.press("enter", cx);
    assert_eq!(command.finish(cx), CommandOutcome::Completed);
    assert_eq!(current(second.path()), "main");
}

#[gpui::test]
fn a_command_with_a_repository_argument_never_asks(cx: &mut TestAppContext) {
    let (_product, window, first, _second) = two_repositories(cx);
    let _command =
        window.start_command_with_text("git.checkout", &[("repository", &uri(first.path()))], cx);
    wait_until(cx, |cx| window.picker_labels(cx) == ["main", "other"]);
}

#[gpui::test]
fn choosing_a_local_branch_checks_it_out(cx: &mut TestAppContext) {
    let directory = resolved_tempdir();
    repository(directory.path(), None);
    let (product, window) = launch(cx);
    let command =
        window.start_command_with_text("git.menu", &[("repository", &uri(directory.path()))], cx);
    wait_until(cx, |cx| !window.picker_labels(cx).is_empty());
    window.type_input("other", cx);
    wait_until(cx, |cx| window.picker_labels(cx) == ["other"]);
    window.press("enter", cx);
    assert_eq!(command.finish(cx), CommandOutcome::Completed);
    assert_eq!(current(directory.path()), "other");
    wait_until(cx, |cx| {
        product
            .notice_messages(cx)
            .contains(&"Switched to other.".to_owned())
    });
}

#[gpui::test]
fn success_notices_can_be_turned_off(cx: &mut TestAppContext) {
    let directory = resolved_tempdir();
    repository(directory.path(), None);
    let (product, window) = launch(cx);
    product.set_setting("vcs.successNotices", false.into(), cx);
    let command =
        window.start_command_with_text("git.menu", &[("repository", &uri(directory.path()))], cx);
    wait_until(cx, |cx| !window.picker_labels(cx).is_empty());
    window.type_input("other", cx);
    wait_until(cx, |cx| window.picker_labels(cx) == ["other"]);
    window.press("enter", cx);
    assert_eq!(command.finish(cx), CommandOutcome::Completed);
    assert_eq!(current(directory.path()), "other");
    assert!(product.notice_messages(cx).is_empty());
}

#[gpui::test]
fn choosing_a_remote_branch_tracks_it(cx: &mut TestAppContext) {
    let directory = resolved_tempdir();
    let remote = resolved_tempdir();
    repository(directory.path(), Some(remote.path()));
    let (_product, window) = launch(cx);
    let command = window.start_command_with_text(
        "git.checkout",
        &[("repository", &uri(directory.path()))],
        cx,
    );
    wait_until(cx, |cx| !window.picker_labels(cx).is_empty());
    window.type_input("origin/remote-only", cx);
    wait_until(cx, |cx| window.picker_labels(cx) == ["origin/remote-only"]);
    window.press("enter", cx);
    assert_eq!(command.finish(cx), CommandOutcome::Completed);
    assert_eq!(current(directory.path()), "remote-only");
    assert_eq!(
        git(directory.path(), &["rev-parse", "--abbrev-ref", "@{u}"]),
        "origin/remote-only"
    );
}

#[gpui::test]
fn a_remote_branch_with_a_local_namesake_switches_to_it(cx: &mut TestAppContext) {
    let directory = resolved_tempdir();
    let remote = resolved_tempdir();
    repository(directory.path(), Some(remote.path()));
    git(directory.path(), &["switch", "-q", "other"]);
    let (_product, window) = launch(cx);
    let command = window.start_command_with_text(
        "git.checkout",
        &[("repository", &uri(directory.path()))],
        cx,
    );
    wait_until(cx, |cx| !window.picker_labels(cx).is_empty());
    window.type_input("origin/main", cx);
    wait_until(cx, |cx| window.picker_labels(cx) == ["origin/main"]);
    window.press("enter", cx);
    assert_eq!(command.finish(cx), CommandOutcome::Completed);
    assert_eq!(current(directory.path()), "main");
}

#[gpui::test]
fn a_refused_checkout_raises_an_error_notice(cx: &mut TestAppContext) {
    let directory = resolved_tempdir();
    repository(directory.path(), None);
    // `other` has a different a.txt, so the dirty one blocks the switch.
    git(directory.path(), &["switch", "-q", "other"]);
    std::fs::write(directory.path().join("a.txt"), "other\n").unwrap();
    git(directory.path(), &["commit", "-q", "-am", "other"]);
    git(directory.path(), &["switch", "-q", "main"]);
    std::fs::write(directory.path().join("a.txt"), "dirty\n").unwrap();
    let (product, window) = launch(cx);
    let command = window.start_command_with_text(
        "git.checkout",
        &[("repository", &uri(directory.path()))],
        cx,
    );
    wait_until(cx, |cx| !window.picker_labels(cx).is_empty());
    window.type_input("other", cx);
    wait_until(cx, |cx| window.picker_labels(cx) == ["other"]);
    window.press("enter", cx);
    command.finish(cx);
    assert_eq!(current(directory.path()), "main");
    wait_until(cx, |cx| !product.notice_messages(cx).is_empty());
}

#[gpui::test]
fn new_branch_creates_and_switches(cx: &mut TestAppContext) {
    let directory = resolved_tempdir();
    repository(directory.path(), None);
    let (_product, window) = launch(cx);
    let command = window.start_command_with_text(
        "git.newBranch",
        &[("repository", &uri(directory.path()))],
        cx,
    );
    wait_until(cx, |cx| window.transient_open(cx));
    window.type_input("feature/x", cx);
    window.press("enter", cx);
    assert_eq!(command.finish(cx), CommandOutcome::Completed);
    assert_eq!(current(directory.path()), "feature/x");
}

#[gpui::test]
fn rename_branch_renames_the_current_one(cx: &mut TestAppContext) {
    let directory = resolved_tempdir();
    repository(directory.path(), None);
    let (_product, window) = launch(cx);
    let command = window.start_command_with_text(
        "git.renameBranch",
        &[("repository", &uri(directory.path()))],
        cx,
    );
    wait_until(cx, |cx| window.transient_open(cx));
    // The field starts with the current name.
    window.press("secondary-a", cx);
    window.type_input("trunk", cx);
    window.press("enter", cx);
    assert_eq!(command.finish(cx), CommandOutcome::Completed);
    assert_eq!(current(directory.path()), "trunk");
}

#[gpui::test]
fn delete_branch_removes_a_merged_branch(cx: &mut TestAppContext) {
    let directory = resolved_tempdir();
    repository(directory.path(), None);
    let (_product, window) = launch(cx);
    let command = window.start_command_with_text(
        "git.deleteBranch",
        &[("repository", &uri(directory.path()))],
        cx,
    );
    wait_until(cx, |cx| window.picker_labels(cx) == ["other"]);
    window.press("enter", cx);
    assert_eq!(command.finish(cx), CommandOutcome::Completed);
    assert_eq!(branches(directory.path()), ["main"]);
}

#[gpui::test]
fn delete_branch_confirms_before_forcing_an_unmerged_one(cx: &mut TestAppContext) {
    let directory = resolved_tempdir();
    repository(directory.path(), None);
    git(directory.path(), &["switch", "-q", "other"]);
    std::fs::write(directory.path().join("b.txt"), "b\n").unwrap();
    git(directory.path(), &["add", "."]);
    git(directory.path(), &["commit", "-q", "-m", "unmerged"]);
    git(directory.path(), &["switch", "-q", "main"]);
    let (_product, window) = launch(cx);

    let command = window.start_command_with_text(
        "git.deleteBranch",
        &[("repository", &uri(directory.path()))],
        cx,
    );
    wait_until(cx, |cx| window.picker_labels(cx) == ["other"]);
    window.press("enter", cx);
    wait_until(cx, |cx| cx.has_pending_prompt());
    cx.simulate_prompt_answer("Cancel");
    assert_eq!(command.finish(cx), CommandOutcome::Completed);
    assert_eq!(branches(directory.path()), ["main", "other"]);

    let command = window.start_command_with_text(
        "git.deleteBranch",
        &[("repository", &uri(directory.path()))],
        cx,
    );
    wait_until(cx, |cx| window.picker_labels(cx) == ["other"]);
    window.press("enter", cx);
    wait_until(cx, |cx| cx.has_pending_prompt());
    cx.simulate_prompt_answer("Delete");
    assert_eq!(command.finish(cx), CommandOutcome::Completed);
    assert_eq!(branches(directory.path()), ["main"]);
}

/// Opens `a.txt` of `directory` and types `text` at its start, unsaved.
fn edit_a(window: &TestWindow, directory: &Path, text: &str, cx: &mut TestAppContext) {
    window.open_path(&directory.join("a.txt"), cx);
    window.type_input(text, cx);
}

#[gpui::test]
fn a_checkout_saves_the_modified_files_first(cx: &mut TestAppContext) {
    let directory = resolved_tempdir();
    repository(directory.path(), None);
    let (product, window) = launch(cx);
    product.set_setting("files.autoSave.onFocusChange", false.into(), cx);
    edit_a(&window, directory.path(), "typed ", cx);
    assert_eq!(
        std::fs::read_to_string(directory.path().join("a.txt")).unwrap(),
        "a\n"
    );
    let command = window.start_command_with_text(
        "git.checkout",
        &[("repository", &uri(directory.path()))],
        cx,
    );
    wait_until(cx, |cx| !window.picker_labels(cx).is_empty());
    window.type_input("other", cx);
    wait_until(cx, |cx| window.picker_labels(cx) == ["other"]);
    window.press("enter", cx);
    assert_eq!(command.finish(cx), CommandOutcome::Completed);
    assert_eq!(current(directory.path()), "other");
    assert_eq!(
        std::fs::read_to_string(directory.path().join("a.txt")).unwrap(),
        "typed a\n"
    );
}

#[gpui::test]
fn a_checkout_stops_when_a_file_cannot_be_saved(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt;
    let directory = resolved_tempdir();
    repository(directory.path(), None);
    let (product, window) = launch(cx);
    product.set_setting("files.autoSave.onFocusChange", false.into(), cx);
    edit_a(&window, directory.path(), "typed ", cx);
    let permissions =
        |mode| std::fs::set_permissions(directory.path(), PermissionsExt::from_mode(mode));
    permissions(0o555).unwrap();
    let command = window.start_command_with_text(
        "git.checkout",
        &[("repository", &uri(directory.path()))],
        cx,
    );
    wait_until(cx, |cx| !window.picker_labels(cx).is_empty());
    window.type_input("other", cx);
    wait_until(cx, |cx| window.picker_labels(cx) == ["other"]);
    window.press("enter", cx);
    command.finish(cx);
    permissions(0o755).unwrap();
    assert_eq!(current(directory.path()), "main");
    wait_until(cx, |cx| !product.notice_messages(cx).is_empty());
}
