//! The stash commands in the launched product, over temporary repositories.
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

/// A repository on `main` with `a.txt` committed and then edited.
fn dirty_repository(directory: &Path) {
    git(directory, &["init", "-q", "-b", "main"]);
    std::fs::write(directory.join("a.txt"), "a\n").unwrap();
    git(directory, &["add", "."]);
    git(directory, &["commit", "-q", "-m", "base"]);
    std::fs::write(directory.join("a.txt"), "edited\n").unwrap();
}

fn launch(cx: &mut TestAppContext) -> (TestProduct, TestWindow) {
    let product = TestProduct::launch_windowed(knot_ext_vcs::PACKAGES, cx);
    let window = product.active_window(cx);
    (product, window)
}

fn read(directory: &Path, name: &str) -> String {
    std::fs::read_to_string(directory.join(name)).unwrap()
}

fn stash_count(directory: &Path) -> usize {
    git(directory, &["stash", "list"]).lines().count()
}

/// Runs `name` with the message `message` typed into its input.
fn stash_with(
    window: &TestWindow,
    directory: &Path,
    name: &str,
    message: &str,
    cx: &mut TestAppContext,
) {
    let command = window.start_command_with_text(name, &[("repository", &uri(directory))], cx);
    wait_until(cx, |cx| window.transient_open(cx));
    if !message.is_empty() {
        window.type_input(message, cx);
    }
    window.press("enter", cx);
    assert_eq!(command.finish(cx), CommandOutcome::Completed);
}

#[gpui::test]
fn stash_saves_the_changes_with_a_message(cx: &mut TestAppContext) {
    let directory = resolved_tempdir();
    dirty_repository(directory.path());
    let (_product, window) = launch(cx);
    stash_with(&window, directory.path(), "git.stash", "wip", cx);
    assert_eq!(read(directory.path(), "a.txt"), "a\n");
    assert!(git(directory.path(), &["stash", "list"]).contains("wip"));
}

#[gpui::test]
fn stash_including_untracked_takes_new_files(cx: &mut TestAppContext) {
    let directory = resolved_tempdir();
    dirty_repository(directory.path());
    std::fs::write(directory.path().join("new.txt"), "new\n").unwrap();
    let (_product, window) = launch(cx);
    stash_with(&window, directory.path(), "git.stashUntracked", "wip", cx);
    wait_until(cx, |_| !directory.path().join("new.txt").exists());
}

#[gpui::test]
fn apply_restores_the_changes_and_keeps_the_stash(cx: &mut TestAppContext) {
    let directory = resolved_tempdir();
    dirty_repository(directory.path());
    git(directory.path(), &["stash"]);
    let (_product, window) = launch(cx);
    let command = window.start_command_with_text(
        "git.applyStash",
        &[("repository", &uri(directory.path()))],
        cx,
    );
    wait_until(cx, |cx| window.picker_labels(cx).len() == 1);
    window.press("enter", cx);
    assert_eq!(command.finish(cx), CommandOutcome::Completed);
    assert_eq!(read(directory.path(), "a.txt"), "edited\n");
    assert_eq!(stash_count(directory.path()), 1);
}

#[gpui::test]
fn pop_restores_the_changes_and_removes_the_stash(cx: &mut TestAppContext) {
    let directory = resolved_tempdir();
    dirty_repository(directory.path());
    git(directory.path(), &["stash"]);
    let (_product, window) = launch(cx);
    let command = window.start_command_with_text(
        "git.popStash",
        &[("repository", &uri(directory.path()))],
        cx,
    );
    wait_until(cx, |cx| window.picker_labels(cx).len() == 1);
    window.press("enter", cx);
    assert_eq!(command.finish(cx), CommandOutcome::Completed);
    assert_eq!(read(directory.path(), "a.txt"), "edited\n");
    assert_eq!(stash_count(directory.path()), 0);
}

#[gpui::test]
fn a_conflicting_pop_keeps_the_stash(cx: &mut TestAppContext) {
    let directory = resolved_tempdir();
    dirty_repository(directory.path());
    git(directory.path(), &["stash"]);
    std::fs::write(directory.path().join("a.txt"), "other\n").unwrap();
    git(directory.path(), &["commit", "-q", "-am", "other"]);
    let (product, window) = launch(cx);
    let command = window.start_command_with_text(
        "git.popStash",
        &[("repository", &uri(directory.path()))],
        cx,
    );
    wait_until(cx, |cx| window.picker_labels(cx).len() == 1);
    window.press("enter", cx);
    command.finish(cx);
    assert_eq!(stash_count(directory.path()), 1);
    assert!(read(directory.path(), "a.txt").contains("<<<<<<<"));
    wait_until(cx, |cx| {
        product
            .notice_messages(cx)
            .iter()
            .any(|message| message.contains("conflicts"))
    });
}

#[gpui::test]
fn drop_confirms_then_removes_the_stash(cx: &mut TestAppContext) {
    let directory = resolved_tempdir();
    dirty_repository(directory.path());
    git(directory.path(), &["stash"]);
    let (_product, window) = launch(cx);

    let command = window.start_command_with_text(
        "git.dropStash",
        &[("repository", &uri(directory.path()))],
        cx,
    );
    wait_until(cx, |cx| window.picker_labels(cx).len() == 1);
    window.press("enter", cx);
    wait_until(cx, |cx| cx.has_pending_prompt());
    cx.simulate_prompt_answer("Cancel");
    assert_eq!(command.finish(cx), CommandOutcome::Completed);
    assert_eq!(stash_count(directory.path()), 1);

    let command = window.start_command_with_text(
        "git.dropStash",
        &[("repository", &uri(directory.path()))],
        cx,
    );
    wait_until(cx, |cx| window.picker_labels(cx).len() == 1);
    window.press("enter", cx);
    wait_until(cx, |cx| cx.has_pending_prompt());
    cx.simulate_prompt_answer("Drop");
    assert_eq!(command.finish(cx), CommandOutcome::Completed);
    assert_eq!(stash_count(directory.path()), 0);
}
