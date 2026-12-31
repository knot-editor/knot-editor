//! The current ref: the ref the Git backend's `status` reports, and the
//! status bar item in the launched product, over temporary repositories made
//! with the `git` program.
use std::path::Path;

use gpui::TestAppContext;

use super::probe;
use knot::test_support::git::{git_trimmed as git, repository};
use knot::test_support::{TestWindow, resolved_tempdir, wait_until};

fn uri(path: &Path) -> String {
    url::Url::from_file_path(path).unwrap().to_string()
}

/// The backend's answer for `directory`, as JSON.
fn answer(window: &TestWindow, directory: &Path, cx: &mut TestAppContext) -> serde_json::Value {
    probe::ask(window, "status", uri(directory).into(), cx)["ref"].take()
}

#[gpui::test]
fn a_branch_is_named(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    repository(directory.path(), &[("a.txt", b"a\n")]);
    git(directory.path(), &["checkout", "-q", "-b", "feature/x"]);
    let (_product, window) = probe::launch(cx);
    let found = answer(&window, directory.path(), cx);
    assert_eq!(found["label"], "feature/x");
}

#[gpui::test]
fn an_unborn_branch_is_named(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    git(directory.path(), &["init", "-q", "-b", "fresh"]);
    let (_product, window) = probe::launch(cx);
    assert_eq!(answer(&window, directory.path(), cx)["label"], "fresh");
}

#[gpui::test]
fn a_detached_head_is_the_short_commit(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    repository(directory.path(), &[("a.txt", b"a\n")]);
    git(directory.path(), &["checkout", "-q", "--detach"]);
    let short = git(directory.path(), &["rev-parse", "--short", "HEAD"]);
    let (_product, window) = probe::launch(cx);
    assert_eq!(
        answer(&window, directory.path(), cx)["label"],
        short.as_str()
    );
}

#[gpui::test]
fn the_answer_carries_the_command_the_item_runs(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    repository(directory.path(), &[("a.txt", b"a\n")]);
    let (_product, window) = probe::launch(cx);
    let found = answer(&window, directory.path(), cx);
    assert_eq!(found["command"]["name"], "git.menu");
    assert_eq!(
        found["command"]["arguments"]["repository"],
        uri(directory.path()).trim_end_matches('/')
    );
}

#[gpui::test]
fn the_label_counts_commits_ahead_of_and_behind_the_upstream(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let remote = tempfile::tempdir().unwrap();
    repository(directory.path(), &[("a.txt", b"a\n")]);
    git(remote.path(), &["init", "-q", "--bare", "-b", "main"]);
    git(
        directory.path(),
        &["remote", "add", "origin", remote.path().to_str().unwrap()],
    );
    git(directory.path(), &["push", "-q", "-u", "origin", "main"]);
    let (_product, window) = probe::launch(cx);
    assert_eq!(answer(&window, directory.path(), cx)["label"], "main");

    // One commit here, and two that only the remote has.
    std::fs::write(directory.path().join("b.txt"), "b\n").unwrap();
    git(directory.path(), &["add", "."]);
    git(directory.path(), &["commit", "-q", "-m", "local"]);
    let other = tempfile::tempdir().unwrap();
    git(
        other.path(),
        &["clone", "-q", remote.path().to_str().unwrap(), "."],
    );
    for name in ["x.txt", "y.txt"] {
        std::fs::write(other.path().join(name), "x\n").unwrap();
        git(other.path(), &["add", "."]);
        git(other.path(), &["commit", "-q", "-m", name]);
    }
    git(other.path(), &["push", "-q", "origin", "main"]);
    git(directory.path(), &["fetch", "-q"]);

    let found = answer(&window, directory.path(), cx);
    assert_eq!(found["label"], "main ↑1 ↓2");
    assert_eq!(
        found["tooltip"],
        "Branch main, 1 ahead, 2 behind of origin/main"
    );
}

#[gpui::test]
fn a_workspace_with_several_repositories_names_the_repository(cx: &mut TestAppContext) {
    let first = resolved_tempdir();
    let second = resolved_tempdir();
    repository(first.path(), &[("a.txt", b"a\n")]);
    repository(second.path(), &[("a.txt", b"a\n")]);
    let (_product, window) = probe::launch(cx);
    window.set_roots(&[&uri(first.path()), &uri(second.path())], cx);
    let name = first.path().file_name().unwrap().to_str().unwrap();
    let expected = format!("{name} › main");
    wait_until(cx, |cx| {
        window
            .status_bar(cx)
            .1
            .last()
            .is_some_and(|item| *item == expected)
    });
}
