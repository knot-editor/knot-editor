//! The hunk toolbar in a file's diff tab, over a temporary repository made with `git`.
use knot::test_support::settle;
use std::path::Path;
use std::process::Command;

use gpui::TestAppContext;
use knot::test_support::CommandOutcome;
use knot::test_support::{TestProduct, TestWindow, resolved_tempdir, wait_until};

const BASE: &str = "1\n2\n3\n4\n5\n6\n7\n8\n";
/// Lines 1 and 7 differ from `BASE`.
const CHANGED: &str = "1\nTWO\n3\n4\n5\n6\n7\nEIGHT\n";

/// The toolbar of an unstaged hunk: the popup's, without Compare and Copy.
const UNSTAGED: [&str; 5] = [
    "Unstaged",
    "Previous Hunk",
    "Next Hunk",
    "Stage Hunk",
    "Discard Hunk",
];

fn git(directory: &Path, args: &[&str]) {
    let output = Command::new("git")
        .args(["-c", "user.name=T", "-c", "user.email=t@example.com"])
        .args(["-c", "commit.gpgsign=false"])
        .args(args)
        .current_dir(directory)
        .output()
        .unwrap();
    assert!(output.status.success(), "git {args:?}");
}

/// The diff of `f.txt` open in a native window, whose modified side has two hunks.
fn show(cx: &mut TestAppContext) -> (TestProduct, TestWindow, tempfile::TempDir) {
    show_in("sideBySide", cx)
}

/// `show` with the diff opening in `layout`.
fn show_in(layout: &str, cx: &mut TestAppContext) -> (TestProduct, TestWindow, tempfile::TempDir) {
    show_staged(layout, None, cx)
}

/// `show_in` with `staged`, when given, as the staged text of the file.
fn show_staged(
    layout: &str,
    staged: Option<&str>,
    cx: &mut TestAppContext,
) -> (TestProduct, TestWindow, tempfile::TempDir) {
    let directory = resolved_tempdir();
    let root = directory.path();
    git(root, &["init", "-q", "-b", "main"]);
    std::fs::write(root.join("f.txt"), BASE).unwrap();
    git(root, &["add", "."]);
    git(root, &["commit", "-q", "-m", "base"]);
    if let Some(staged) = staged {
        std::fs::write(root.join("f.txt"), staged).unwrap();
        git(root, &["add", "."]);
    }
    std::fs::write(root.join("f.txt"), CHANGED).unwrap();

    let product = TestProduct::launch_windowed(knot_ext_vcs::PACKAGES, cx);
    product.watch_files(cx);
    product.set_setting("diff.layout", layout.into(), cx);
    let window = product.active_window(cx);
    window.set_roots(&[url::Url::from_directory_path(root).unwrap().as_str()], cx);
    let tree = window.tree("vcs.changes.tree", cx);
    wait_until(cx, |cx| tree.labels(cx).contains(&"f.txt".to_owned()));
    tree.gesture("f.txt", "doubleClick", cx);
    wait_until(cx, |cx| !window.composite_titles(cx).is_empty());
    // The file's change marks, which the toolbar follows, are ready.
    wait_until(cx, |cx| {
        window
            .composite_editors(cx)
            .last()
            .is_some_and(|editor| editor.bands.len() == 2)
    });
    (product, window, directory)
}

/// The zones of the modified editor.
fn zones(window: &TestWindow, cx: &mut TestAppContext) -> Vec<(usize, Vec<String>)> {
    window
        .composite_zones(cx)
        .pop()
        .unwrap()
        .iter()
        .map(|zone| (zone.line, zone.buttons.clone()))
        .collect()
}

#[gpui::test]
fn the_toolbar_follows_the_caret_between_hunks_and_leaves_unchanged_lines(cx: &mut TestAppContext) {
    let (_product, window, _directory) = show(cx);
    // The caret starts on an unchanged line.
    assert!(zones(&window, cx).is_empty());
    let buttons: Vec<String> = UNSTAGED.map(str::to_owned).to_vec();
    // Offsets: "1\n" is 2 bytes, "TWO\n" starts at 2.
    window.set_composite_caret(1, 2, cx);
    wait_until(cx, |cx| zones(&window, cx) == [(1, buttons.clone())]);
    // The second hunk replaces the first's zone.
    window.set_composite_caret(1, CHANGED.find("EIGHT").unwrap(), cx);
    wait_until(cx, |cx| zones(&window, cx) == [(7, buttons.clone())]);
    window.set_composite_caret(1, 0, cx);
    wait_until(cx, |cx| zones(&window, cx).is_empty());
    // The original side has none.
    assert!(window.composite_zones(cx)[0].is_empty());
}

#[gpui::test]
fn stage_hunk_from_the_toolbar_stages_it_and_swaps_the_button(cx: &mut TestAppContext) {
    let (_product, window, directory) = show(cx);
    window.set_composite_caret(1, 2, cx);
    wait_until(cx, |cx| !zones(&window, cx).is_empty());
    window.click_composite_zone_button("Stage Hunk", cx);
    wait_until(cx, |cx| {
        zones(&window, cx)
            .first()
            .is_some_and(|(_, buttons)| buttons.contains(&"Unstage Hunk".to_owned()))
    });
    let output = Command::new("git")
        .args(["diff", "--cached", "--numstat"])
        .current_dir(directory.path())
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&output.stdout), "1\t1\tf.txt\n");
    // The diff tab stays.
    assert_eq!(window.composite_titles(cx), ["Diff: f.txt"]);
}

#[gpui::test]
fn discard_hunk_from_the_toolbar_restores_the_baseline_lines(cx: &mut TestAppContext) {
    let (_product, window, _directory) = show(cx);
    window.set_composite_caret(1, 2, cx);
    wait_until(cx, |cx| !zones(&window, cx).is_empty());
    window.click_composite_zone_button("Discard Hunk", cx);
    wait_until(cx, |cx| {
        window.composite_editors(cx)[1].text == "1\n2\n3\n4\n5\n6\n7\nEIGHT\n"
    });
}

#[gpui::test]
fn inline_the_toolbar_sits_above_the_hunks_original_lines(cx: &mut TestAppContext) {
    let (_product, window, _directory) = show_in("inline", cx);
    window.set_composite_caret(0, 2, cx);
    wait_until(cx, |cx| zones(&window, cx).len() == 1);
    assert_eq!(zones(&window, cx)[0].0, 1);
    // Rows of a line are its zone's, then its block's, then its text.
    assert_eq!(
        window.composite_editors(cx)[0].blocks[0],
        (1, vec!["2".to_owned()])
    );
}

#[gpui::test]
fn show_hunk_in_a_diff_leaves_the_toolbar_without_the_baseline_lines(cx: &mut TestAppContext) {
    let (_product, window, _directory) = show(cx);
    window.set_composite_caret(1, CHANGED.find("EIGHT").unwrap(), cx);
    wait_until(cx, |cx| !zones(&window, cx).is_empty());
    window.focus_composite_editor(1, cx);
    // The gutter mark's command moves the caret to the hunk; its toolbar follows.
    assert_eq!(
        window.run_command("vcs.showHunk", cx),
        CommandOutcome::Completed
    );
    // Let anything the command started finish.
    for _ in 0..30 {
        settle(cx);
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    let zones = window.composite_zones(cx).pop().unwrap();
    assert_eq!(zones.len(), 1);
    assert_eq!(zones[0].buttons, UNSTAGED);
    assert!(zones[0].texts.is_empty());
}

#[gpui::test]
fn against_the_staged_text_the_toolbar_follows_the_hunks_of_the_staged_text(
    cx: &mut TestAppContext,
) {
    // The first change is staged, the second is not.
    let (_product, window, directory) =
        show_staged("sideBySide", Some("1\nTWO\n3\n4\n5\n6\n7\n8\n"), cx);
    let root = url::Url::from_file_path(directory.path())
        .unwrap()
        .to_string();
    let file = url::Url::from_file_path(directory.path().join("f.txt"))
        .unwrap()
        .to_string();
    let arguments = [("backend", "git"), ("repository", &root), ("file", &file)];
    assert_eq!(
        window.run_command_with("vcs.toggleDiffBase", &arguments, cx),
        CommandOutcome::Completed
    );
    wait_until(cx, |cx| {
        window.composite_labels(cx).contains(&"Staged".to_owned())
    });
    // Only the unstaged change differs from the staged text, and it has no badge or Unstage.
    window.set_composite_caret(1, CHANGED.find("EIGHT").unwrap(), cx);
    let buttons: Vec<String> = ["Previous Hunk", "Next Hunk", "Stage Hunk", "Discard Hunk"]
        .map(str::to_owned)
        .to_vec();
    wait_until(cx, |cx| zones(&window, cx) == [(7, buttons.clone())]);
    window.set_composite_caret(1, 2, cx);
    wait_until(cx, |cx| zones(&window, cx).is_empty());
    // Discarding restores the staged text's lines, not the last commit's.
    window.set_composite_caret(1, CHANGED.find("EIGHT").unwrap(), cx);
    wait_until(cx, |cx| !zones(&window, cx).is_empty());
    window.click_composite_zone_button("Discard Hunk", cx);
    wait_until(cx, |cx| {
        window.composite_editors(cx)[1].text == "1\nTWO\n3\n4\n5\n6\n7\n8\n"
    });
    // The setting is untouched: the button switches back.
    assert_eq!(
        window.run_command_with("vcs.toggleDiffBase", &arguments, cx),
        CommandOutcome::Completed
    );
    wait_until(cx, |cx| {
        window.composite_labels(cx).contains(&"main".to_owned())
    });
}
