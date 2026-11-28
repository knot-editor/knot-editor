//! Fetch in the launched product, over temporary repositories with a local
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
