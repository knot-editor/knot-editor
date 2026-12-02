//! Fetch, pull, and push in the launched product, over temporary repositories with a local
//! bare remote.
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

/// A repository on `main` tracking `origin`, a bare remote with the same commit.
fn repository(directory: &Path, remote: &Path) {
    git(directory, &["init", "-q", "-b", "main"]);
    std::fs::write(directory.join("a.txt"), "a\n").unwrap();
    git(directory, &["add", "."]);
    git(directory, &["commit", "-q", "-m", "base"]);
    git(remote, &["init", "-q", "--bare", "-b", "main"]);
    git(
        directory,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    git(directory, &["push", "-q", "-u", "origin", "main"]);
}

fn launch(cx: &mut TestAppContext) -> (TestProduct, TestWindow) {
    let product = TestProduct::launch_windowed(knot_ext_vcs::PACKAGES, cx);
    let window = product.active_window(cx);
    (product, window)
}

#[gpui::test]
fn fetch_picks_up_a_remote_commit(cx: &mut TestAppContext) {
    let directory = resolved_tempdir();
    let remote = resolved_tempdir();
    repository(directory.path(), remote.path());
    let other = resolved_tempdir();
    git(
        other.path(),
        &["clone", "-q", remote.path().to_str().unwrap(), "."],
    );
    std::fs::write(other.path().join("b.txt"), "b\n").unwrap();
    git(other.path(), &["add", "."]);
    git(other.path(), &["commit", "-q", "-m", "remote"]);
    git(other.path(), &["push", "-q", "origin", "main"]);

    let (product, window) = launch(cx);
    let command =
        window.start_command_with_text("git.fetch", &[("repository", &uri(directory.path()))], cx);
    assert_eq!(command.finish(cx), CommandOutcome::Completed);
    assert_eq!(
        git(
            directory.path(),
            &["rev-list", "--count", "main..origin/main"]
        ),
        "1"
    );
    wait_until(cx, |cx| {
        product
            .notice_messages(cx)
            .iter()
            .any(|message| message.contains("Fetched"))
    });
}

#[gpui::test]
fn a_failing_fetch_raises_an_error_notice(cx: &mut TestAppContext) {
    let directory = resolved_tempdir();
    let remote = resolved_tempdir();
    repository(directory.path(), remote.path());
    git(
        directory.path(),
        &["remote", "set-url", "origin", "/nonexistent/remote"],
    );
    let (product, window) = launch(cx);
    let command =
        window.start_command_with_text("git.fetch", &[("repository", &uri(directory.path()))], cx);
    command.finish(cx);
    wait_until(cx, |cx| !product.notice_messages(cx).is_empty());
    assert!(
        product
            .notice_messages(cx)
            .iter()
            .all(|message| !message.contains("Fetched"))
    );
}

fn notice_containing(product: &TestProduct, cx: &mut TestAppContext, text: &str) {
    wait_until(cx, |cx| {
        product
            .notice_messages(cx)
            .iter()
            .any(|message| message.contains(text))
    });
}

/// Commits `file` in a fresh clone of `remote` and pushes it to `main`.
fn remote_commit(remote: &Path, file: &str) {
    let other = resolved_tempdir();
    git(
        other.path(),
        &["clone", "-q", remote.to_str().unwrap(), "."],
    );
    std::fs::write(other.path().join(file), "x\n").unwrap();
    git(other.path(), &["add", "."]);
    git(other.path(), &["commit", "-q", "-m", "remote"]);
    git(other.path(), &["push", "-q", "origin", "main"]);
}

#[gpui::test]
fn push_sends_commits_to_the_upstream(cx: &mut TestAppContext) {
    let directory = resolved_tempdir();
    let remote = resolved_tempdir();
    repository(directory.path(), remote.path());
    std::fs::write(directory.path().join("b.txt"), "b\n").unwrap();
    git(directory.path(), &["add", "."]);
    git(directory.path(), &["commit", "-q", "-m", "local"]);
    let (product, window) = launch(cx);
    let command =
        window.start_command_with_text("git.push", &[("repository", &uri(directory.path()))], cx);
    assert_eq!(command.finish(cx), CommandOutcome::Completed);
    notice_containing(&product, cx, "Pushed");
    assert_eq!(
        git(remote.path(), &["log", "-1", "--format=%s", "main"]),
        "local"
    );
}

#[gpui::test]
fn push_without_an_upstream_sets_it(cx: &mut TestAppContext) {
    let directory = resolved_tempdir();
    let remote = resolved_tempdir();
    repository(directory.path(), remote.path());
    git(directory.path(), &["switch", "-q", "-c", "topic"]);
    let (product, window) = launch(cx);
    let command =
        window.start_command_with_text("git.push", &[("repository", &uri(directory.path()))], cx);
    assert_eq!(command.finish(cx), CommandOutcome::Completed);
    notice_containing(&product, cx, "Pushed");
    assert_eq!(
        git(
            directory.path(),
            &["rev-parse", "--abbrev-ref", "topic@{u}"]
        ),
        "origin/topic"
    );
    git(remote.path(), &["rev-parse", "--verify", "topic"]);
}

#[gpui::test]
fn push_with_two_remotes_asks_which(cx: &mut TestAppContext) {
    let directory = resolved_tempdir();
    let remote = resolved_tempdir();
    let second = resolved_tempdir();
    repository(directory.path(), remote.path());
    git(second.path(), &["init", "-q", "--bare", "-b", "main"]);
    git(
        directory.path(),
        &["remote", "add", "backup", second.path().to_str().unwrap()],
    );
    git(directory.path(), &["switch", "-q", "-c", "topic"]);
    let (_product, window) = launch(cx);
    let command =
        window.start_command_with_text("git.push", &[("repository", &uri(directory.path()))], cx);
    wait_until(cx, |cx| window.picker_labels(cx) == ["backup", "origin"]);
    window.type_input("backup", cx);
    wait_until(cx, |cx| window.picker_labels(cx) == ["backup"]);
    window.press("enter", cx);
    assert_eq!(command.finish(cx), CommandOutcome::Completed);
    git(second.path(), &["rev-parse", "--verify", "topic"]);
    assert_eq!(
        git(
            directory.path(),
            &["rev-parse", "--abbrev-ref", "topic@{u}"]
        ),
        "backup/topic"
    );
}

#[gpui::test]
fn a_rejected_push_raises_an_error_notice(cx: &mut TestAppContext) {
    let directory = resolved_tempdir();
    let remote = resolved_tempdir();
    repository(directory.path(), remote.path());
    remote_commit(remote.path(), "b.txt");
    std::fs::write(directory.path().join("c.txt"), "c\n").unwrap();
    git(directory.path(), &["add", "."]);
    git(directory.path(), &["commit", "-q", "-m", "local"]);
    let (product, window) = launch(cx);
    let command =
        window.start_command_with_text("git.push", &[("repository", &uri(directory.path()))], cx);
    command.finish(cx);
    wait_until(cx, |cx| !product.notice_messages(cx).is_empty());
    assert!(
        product
            .notice_messages(cx)
            .iter()
            .all(|message| !message.contains("Pushed"))
    );
}

#[gpui::test]
fn pull_brings_in_a_remote_commit(cx: &mut TestAppContext) {
    let directory = resolved_tempdir();
    let remote = resolved_tempdir();
    repository(directory.path(), remote.path());
    remote_commit(remote.path(), "b.txt");
    let (product, window) = launch(cx);
    let command =
        window.start_command_with_text("git.pull", &[("repository", &uri(directory.path()))], cx);
    assert_eq!(command.finish(cx), CommandOutcome::Completed);
    notice_containing(&product, cx, "Pulled");
    assert!(directory.path().join("b.txt").exists());
}

#[gpui::test]
fn pull_without_an_upstream_raises_an_error_notice(cx: &mut TestAppContext) {
    let directory = resolved_tempdir();
    let remote = resolved_tempdir();
    repository(directory.path(), remote.path());
    git(directory.path(), &["switch", "-q", "-c", "topic"]);
    let (product, window) = launch(cx);
    let command =
        window.start_command_with_text("git.pull", &[("repository", &uri(directory.path()))], cx);
    command.finish(cx);
    wait_until(cx, |cx| !product.notice_messages(cx).is_empty());
    assert!(
        product
            .notice_messages(cx)
            .iter()
            .all(|message| !message.contains("Pulled"))
    );
}

#[gpui::test]
fn a_workspace_with_several_repositories_names_the_repository_pushed(cx: &mut TestAppContext) {
    let directory = resolved_tempdir();
    let remote = resolved_tempdir();
    let other = resolved_tempdir();
    let other_remote = resolved_tempdir();
    repository(directory.path(), remote.path());
    repository(other.path(), other_remote.path());
    std::fs::write(directory.path().join("b.txt"), "b\n").unwrap();
    git(directory.path(), &["add", "."]);
    git(directory.path(), &["commit", "-q", "-m", "local"]);
    let (product, window) = launch(cx);
    window.set_roots(&[&uri(directory.path()), &uri(other.path())], cx);
    let command =
        window.start_command_with_text("git.push", &[("repository", &uri(directory.path()))], cx);
    assert_eq!(command.finish(cx), CommandOutcome::Completed);
    let name = directory.path().file_name().unwrap().to_str().unwrap();
    notice_containing(&product, cx, &format!("Pushed {name}."));
}
