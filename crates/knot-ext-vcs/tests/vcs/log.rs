//! The Git backend's refs and log, as it answers `@knot/vcs`.
use std::path::Path;

use gpui::TestAppContext;
use knot::test_support::TestWindow;
use serde_json::{Value, json};

use super::git::uri;
use super::probe;
use super::repo::{git, git_trimmed, repository};

/// Commits everything in `directory` as `author`, `minute` minutes after a
/// fixed time, and returns the commit's ID.
fn commit(directory: &Path, author: &str, minute: u32, message: &str) -> String {
    let date = format!("2030-01-01T00:{minute:02}:00Z");
    git(directory, &["add", "-A"]);
    git(
        directory,
        &[
            "-c",
            &format!("user.name={author}"),
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            message,
            "--author",
            &format!("{author} <{author}@example.com>"),
            "--date",
            &date,
        ],
    );
    // The log is in the order of the committer dates, which only the
    // environment sets.
    let output = std::process::Command::new("git")
        .args([
            "commit",
            "-q",
            "--amend",
            "--no-edit",
            "--allow-empty",
            "--date",
            &date,
        ])
        .env("GIT_COMMITTER_DATE", &date)
        .current_dir(directory)
        .output()
        .unwrap();
    assert!(output.status.success());
    git_trimmed(directory, &["rev-parse", "HEAD"])
}

/// The page of the log that `query`, without its repository, asks for.
fn log(window: &TestWindow, directory: &Path, mut query: Value, cx: &mut TestAppContext) -> Value {
    query["repository"] = json!(uri(directory));
    probe::ask(window, "log", query, cx)
}

fn summaries(page: &Value) -> Vec<String> {
    let commits = page["commits"].as_array().unwrap();
    commits
        .iter()
        .map(|commit| commit["summary"].as_str().unwrap().to_owned())
        .collect()
}

/// The summaries of every page of `query`, `count` commits at a time.
fn pages(
    window: &TestWindow,
    directory: &Path,
    query: &Value,
    count: usize,
    cx: &mut TestAppContext,
) -> Vec<String> {
    let mut query = query.clone();
    query["count"] = json!(count);
    let mut found = Vec::new();
    loop {
        let page = log(window, directory, query.clone(), cx);
        found.extend(summaries(&page));
        if page["cursor"].is_null() {
            return found;
        }
        query["cursor"] = page["cursor"].clone();
    }
}

/// `main` with a merge of `side`, and `other`, a branch that is not merged:
///
/// ```text
/// merge ── two ── base
///   └─── side ─────┤
///        other ────┘
/// ```
fn branched(directory: &Path) {
    repository(directory, &[]);
    commit(directory, "Ann", 1, "one");
    git(directory, &["switch", "-q", "-c", "side"]);
    commit(directory, "Bob", 3, "side");
    git(directory, &["switch", "-q", "-c", "other", "main"]);
    commit(directory, "Bob", 4, "other");
    git(directory, &["switch", "-q", "main"]);
    commit(directory, "Ann", 2, "two");
    git(
        directory,
        &["merge", "-q", "--no-ff", "--no-commit", "side"],
    );
    commit(directory, "Ann", 5, "merge");
}

#[gpui::test]
fn refs_name_branches_remotes_tags_and_head(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let origin = root.path().join("origin");
    repository(&origin, &[]);
    let base = git_trimmed(&origin, &["rev-parse", "HEAD"]);
    git(root.path(), &["clone", "-q", "origin", "clone"]);
    let clone = root.path().join("clone");
    git(&clone, &["tag", "-a", "v1", "-m", "one"]);
    let next = commit(&clone, "Ann", 1, "next");
    let (_product, window) = probe::launch(cx);

    let refs = json!([
        { "id": "refs/heads/main", "name": "main", "kind": "branch", "commit": next },
        { "id": "refs/remotes/origin/main", "name": "origin/main", "kind": "remote", "commit": base },
        { "id": "refs/tags/v1", "name": "v1", "kind": "tag", "commit": base },
    ]);
    assert_eq!(
        probe::ask(&window, "refs", json!(uri(&clone)), cx),
        json!({ "head": { "commit": next, "ref": "refs/heads/main" }, "refs": refs })
    );

    git(&clone, &["switch", "-q", "--detach", "v1"]);
    let detached = commit(&clone, "Ann", 2, "detached");
    assert_eq!(
        probe::ask(&window, "refs", json!(uri(&clone)), cx),
        json!({ "head": { "commit": detached, "ref": null }, "refs": refs })
    );
    // Only HEAD leads to the detached commit.
    let page = log(&window, &clone, json!({ "count": 10 }), cx);
    assert_eq!(summaries(&page), ["detached", "next", "base"]);
}

#[gpui::test]
fn a_repository_without_commits_has_no_refs_and_an_empty_log(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    git(directory.path(), &["init", "-q", "-b", "main"]);
    let (_product, window) = probe::launch(cx);
    assert_eq!(
        probe::ask(&window, "refs", json!(uri(directory.path())), cx),
        json!({ "head": null, "refs": [] })
    );
    assert_eq!(
        log(&window, directory.path(), json!({ "count": 10 }), cx),
        json!({ "commits": [], "cursor": null })
    );
}

#[gpui::test]
fn a_log_lists_the_commits_of_every_ref_or_of_one(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let directory = directory.path();
    branched(directory);
    let (_product, window) = probe::launch(cx);

    let page = log(&window, directory, json!({ "count": 10 }), cx);
    // `base` has the time of the test run, before the others.
    assert_eq!(
        summaries(&page),
        ["merge", "other", "side", "two", "one", "base"]
    );
    assert_eq!(page["cursor"], Value::Null);
    let id = |name: &str| git_trimmed(directory, &["rev-parse", name]);
    assert_eq!(
        page["commits"][0],
        json!({
            "id": id("main"),
            "parents": [id("main^1"), id("side")],
            "author": "Ann",
            "email": "Ann@example.com",
            "date": 1893456300000_u64,
            "summary": "merge",
        })
    );

    for reference in ["refs/heads/other".to_owned(), id("other")] {
        let page = log(
            &window,
            directory,
            json!({ "ref": reference, "count": 10 }),
            cx,
        );
        assert_eq!(summaries(&page), ["other", "one", "base"]);
    }
}

#[gpui::test]
fn pages_of_any_size_give_the_same_log(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    branched(directory.path());
    let (_product, window) = probe::launch(cx);
    let all = ["merge", "other", "side", "two", "one", "base"];
    for count in 1..=all.len() {
        assert_eq!(
            pages(&window, directory.path(), &json!({}), count, cx),
            all,
            "{count} at a time"
        );
    }
    let bob = json!({ "author": "bob" });
    assert_eq!(
        pages(&window, directory.path(), &bob, 1, cx),
        ["other", "side"]
    );
}

#[gpui::test]
fn commits_made_while_paging_do_not_shift_later_pages(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let directory = directory.path();
    branched(directory);
    let (_product, window) = probe::launch(cx);
    for (query, first, second) in [
        (json!({ "count": 2 }), ["merge", "other"], ["side", "two"]),
        (
            json!({ "count": 2, "message": "e" }),
            ["merge", "other"],
            ["side", "one"],
        ),
    ] {
        let page = log(&window, directory, query.clone(), cx);
        assert_eq!(summaries(&page), first);
        commit(directory, "Ann", 10, "new");
        let mut next = query;
        next["cursor"] = page["cursor"].clone();
        assert_eq!(summaries(&log(&window, directory, next, cx)), second);
        git(directory, &["reset", "-q", "--hard", "HEAD~1"]);
    }
}

#[gpui::test]
fn filters_match_text_in_any_case_and_literally(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let directory = directory.path();
    repository(directory, &[]);
    commit(directory, "Ann", 1, "Fix a.b");
    commit(directory, "Bob", 2, "fix axb\n\nSee A.B too.");
    commit(directory, "Bob", 3, "fix axb");
    let (_product, window) = probe::launch(cx);
    for (query, expected) in [
        (json!({ "message": "A.B" }), &["fix axb", "Fix a.b"][..]),
        (json!({ "author": "ann" }), &["Fix a.b"]),
        (json!({ "author": "bob", "message": "a.b" }), &["fix axb"]),
        (json!({ "message": "absent" }), &[]),
    ] {
        assert_eq!(
            pages(&window, directory, &query, 10, cx),
            expected,
            "{query}"
        );
    }
}

#[gpui::test]
fn a_file_is_followed_across_a_rename(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let directory = directory.path();
    repository(directory, &[("old.txt", b"a\nb\nc\n"), ("other.txt", b"")]);
    std::fs::write(directory.join("other.txt"), "x\n").unwrap();
    commit(directory, "Ann", 1, "unrelated");
    git(directory, &["mv", "old.txt", "new [1].txt"]);
    commit(directory, "Ann", 2, "rename");
    std::fs::write(directory.join("new [1].txt"), "a\nb\nc\nd\n").unwrap();
    commit(directory, "Ann", 3, "edit");
    commit(directory, "Ann", 4, "empty");
    let (_product, window) = probe::launch(cx);
    let query = json!({ "file": uri(&directory.join("new [1].txt")) });
    for count in [1, 10] {
        assert_eq!(
            pages(&window, directory, &query, count, cx),
            ["edit", "rename", "base"]
        );
    }
    let mut all = query;
    all["count"] = json!(10);
    let page = log(&window, directory, all, cx);
    let names: Vec<&str> = (page["commits"].as_array().unwrap().iter())
        .map(|commit| commit["file"].as_str().unwrap().rsplit('/').next().unwrap())
        .collect();
    assert_eq!(names, ["new%20%5B1%5D.txt", "new%20%5B1%5D.txt", "old.txt"]);
}

#[gpui::test]
fn a_file_is_followed_on_one_branch_past_newer_commits_of_another(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let directory = directory.path();
    repository(directory, &[("old.txt", b"a\nb\nc\n")]);
    git(directory, &["branch", "topic"]);
    git(directory, &["mv", "old.txt", "new.txt"]);
    commit(directory, "Ann", 1, "rename");
    // A newer commit of a branch that still has the old name.
    git(directory, &["switch", "-q", "topic"]);
    commit(directory, "Bob", 2, "elsewhere");
    let (_product, window) = probe::launch(cx);
    let query = json!({ "ref": "refs/heads/main", "file": uri(&directory.join("new.txt")) });
    assert_eq!(
        pages(&window, directory, &query, 10, cx),
        ["rename", "base"]
    );
}

#[gpui::test]
fn commit_details_compare_with_the_first_parent(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let directory = directory.path();
    repository(
        directory,
        &[("old.txt", b"a\nb\nc\n"), ("gone.txt", b"x\n")],
    );
    git(directory, &["switch", "-q", "-c", "side"]);
    git(directory, &["mv", "old.txt", "new [1].txt"]);
    commit(directory, "Bob", 1, "rename");
    git(directory, &["switch", "-q", "main"]);
    std::fs::remove_file(directory.join("gone.txt")).unwrap();
    commit(directory, "Ann", 2, "delete\n\nNo one read it.");
    git(
        directory,
        &["merge", "-q", "--no-ff", "--no-commit", "side"],
    );
    commit(directory, "Ann", 3, "merge");
    // A root commit has its files, and a merge those of its first parent.
    git(directory, &["config", "log.showRoot", "false"]);
    git(directory, &["config", "log.diffMerges", "off"]);

    let (_product, window) = probe::launch(cx);
    let id = |name: &str| git_trimmed(directory, &["rev-parse", name]);
    let file = |name: &str| {
        uri(&directory.join(name))
            .replace('[', "%5B")
            .replace(']', "%5D")
    };
    let renamed = json!([{
        "file": file("new [1].txt"),
        "status": "renamed",
        "oldFile": file("old.txt"),
    }]);
    for (name, message, parent, files) in [
        ("main", "merge", json!(id("main^1")), renamed.clone()),
        ("side", "rename", json!(id("main~2")), renamed),
        (
            "main^1",
            "delete\n\nNo one read it.",
            json!(id("main~2")),
            json!([{ "file": file("gone.txt"), "status": "deleted" }]),
        ),
        (
            "main~2",
            "base",
            Value::Null,
            json!([
                { "file": file("gone.txt"), "status": "added" },
                { "file": file("old.txt"), "status": "added" },
            ]),
        ),
    ] {
        let query = json!({ "repository": uri(directory), "commit": id(name) });
        assert_eq!(
            probe::ask(&window, "commitDetails", query, cx),
            json!({ "message": message, "parent": parent, "files": files }),
            "{name}"
        );
    }
}

#[gpui::test]
fn the_text_at_a_commit_is_the_checked_out_one_or_null(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let directory = directory.path();
    repository(
        directory,
        &[
            (".gitattributes", b"*.txt text eol=crlf\n"),
            ("a [1].txt", b"one\n"),
            ("empty.rs", b""),
            ("data.bin", b"a\0b"),
        ],
    );
    std::fs::write(directory.join("a [1].txt"), "two\n").unwrap();
    std::fs::remove_file(directory.join("empty.rs")).unwrap();
    commit(directory, "Ann", 1, "edit");
    // Neither the index nor the working tree has a say.
    std::fs::write(directory.join("a [1].txt"), "three\n").unwrap();
    git(directory, &["add", "-A"]);

    let (_product, window) = probe::launch(cx);
    for (name, file, text) in [
        ("main", "a [1].txt", json!("two\r\n")),
        ("main~1", "a [1].txt", json!("one\r\n")),
        ("main~1", "empty.rs", json!("")),
        ("main", "empty.rs", Value::Null),
        ("main", "data.bin", Value::Null),
    ] {
        let query = json!({
            "repository": uri(directory),
            "commit": git_trimmed(directory, &["rev-parse", name]),
            "file": uri(&directory.join(file)),
        });
        assert_eq!(
            probe::ask(&window, "textAt", query, cx),
            text,
            "{name} {file}"
        );
    }
}
