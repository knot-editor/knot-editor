//! The Git backend's blame of a file, called as `@knot/vcs` does.
use gpui::TestAppContext;
use knot::test_support::{CommandOutcome, TestProduct, TestWindow};
use serde_json::{Value, json};

use super::git::uri;
use super::repo::{git, repository};

const PROBE_MANIFEST: &str = r#"{ "name": "@knot/test-probe", "apiVersion": 1, "version": "0.1.0", "main": "dist/main.js", "requires": ["@knot/vcs"] }"#;
const PROBE: &str = r#"
import { backendContract } from "@knot/vcs";
import { commands, workbench } from "knot";
await commands.register("probe.blame", async ({ arguments: given }) => {
  const answer = await (await backendContract("git").client()).blame(given);
  await workbench.writeClipboardText(JSON.stringify(answer));
});
"#;

fn launch(cx: &mut TestAppContext) -> (TestProduct, TestWindow) {
    let mut packages = knot_ext_vcs::PACKAGES.to_vec();
    packages.push(knot_bundled::BundledSource {
        manifest: PROBE_MANIFEST,
        assets: &[],
        sources: &[("dist/main.js", PROBE)],
    });
    let product = TestProduct::launch(Box::leak(packages.into_boxed_slice()), cx);
    let window = product.active_window(cx);
    (product, window)
}

fn blame(
    window: &TestWindow,
    directory: &std::path::Path,
    file: &str,
    cx: &mut TestAppContext,
) -> Value {
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(String::new()));
    let arguments = json!({ "repository": uri(directory), "file": uri(&directory.join(file)) });
    assert_eq!(
        window.run_command_json("probe.blame", arguments, cx),
        CommandOutcome::Completed
    );
    let text = cx.read(|cx| cx.read_from_clipboard().unwrap().text().unwrap());
    serde_json::from_str(&text).unwrap()
}

fn commit(directory: &std::path::Path, author: &str, date: &str, message: &str) -> String {
    git(
        directory,
        &[
            "commit",
            "-q",
            "-a",
            "-m",
            message,
            "--author",
            &format!("{author} <{}@example.com>", author.to_lowercase()),
            "--date",
            date,
        ],
    );
    git(directory, &["rev-parse", "HEAD"]).trim().to_owned()
}

#[gpui::test]
fn runs_name_the_commit_that_last_changed_their_lines(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    repository(directory.path(), &[("file.txt", b"a\nb\nc\n")]);
    std::fs::write(directory.path().join("file.txt"), "a\nB\nc\n").unwrap();
    let second = commit(
        directory.path(),
        "Bob",
        "2020-01-02T03:04:05Z",
        "Change b\n\nBecause.",
    );
    let first = git(directory.path(), &["rev-parse", "HEAD~1"])
        .trim()
        .to_owned();
    // A working-tree edit is not in HEAD's blame.
    std::fs::write(directory.path().join("file.txt"), "a\nB\nc\nd\n").unwrap();
    let (_product, window) = launch(cx);

    let answer = blame(&window, directory.path(), "file.txt", cx);
    assert_eq!(
        answer["runs"],
        json!([
            { "start": 0, "end": 1, "commit": first },
            { "start": 1, "end": 2, "commit": second },
            { "start": 2, "end": 3, "commit": first },
        ])
    );
    let commits = answer["commits"].as_array().unwrap();
    let bob = commits.iter().find(|c| c["id"] == second).unwrap();
    assert_eq!(
        *bob,
        json!({
            "id": second,
            "author": "Bob",
            "email": "bob@example.com",
            "date": 1577934245000_u64,
            "summary": "Change b",
            "message": "Change b\n\nBecause.",
        })
    );
    assert_eq!(commits.len(), 2);
    assert_eq!(
        commits.iter().find(|c| c["id"] == first).unwrap()["author"],
        "T"
    );
}

#[gpui::test]
fn a_file_without_a_head_version_has_no_blame(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    git(directory.path(), &["init", "-q", "-b", "main"]);
    std::fs::write(directory.path().join("file.txt"), "a\n").unwrap();
    git(directory.path(), &["add", "file.txt"]);
    let (_product, window) = launch(cx);
    assert_eq!(
        blame(&window, directory.path(), "file.txt", cx),
        Value::Null
    );

    // With a HEAD, a file it lacks has none either.
    git(directory.path(), &["commit", "-q", "-m", "one"]);
    std::fs::write(directory.path().join("new.txt"), "n\n").unwrap();
    git(directory.path(), &["add", "new.txt"]);
    assert_eq!(blame(&window, directory.path(), "new.txt", cx), Value::Null);
}

#[gpui::test]
fn a_staged_rename_is_blamed_under_its_old_path(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    repository(directory.path(), &[("old.txt", b"a\nb\n")]);
    let first = git(directory.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();
    git(directory.path(), &["mv", "old.txt", "new.txt"]);
    let (_product, window) = launch(cx);
    let answer = blame(&window, directory.path(), "new.txt", cx);
    assert_eq!(
        answer["runs"],
        json!([{ "start": 0, "end": 2, "commit": first }])
    );
}

#[gpui::test]
fn crlf_lines_and_a_missing_final_newline_count_as_lines(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    repository(directory.path(), &[("file.txt", b"a\r\nb\r\nc")]);
    let first = git(directory.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();
    let (_product, window) = launch(cx);
    let answer = blame(&window, directory.path(), "file.txt", cx);
    assert_eq!(
        answer["runs"],
        json!([{ "start": 0, "end": 3, "commit": first }])
    );
}
