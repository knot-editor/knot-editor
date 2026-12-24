//! The hunk toolbar in a file's diff tab, over the fake backend.
use knot::test_support::settle;

use gpui::TestAppContext;
use serde_json::json;

use super::fake::{Repository, uri};
use knot::test_support::CommandOutcome;
use knot::test_support::{TestWindow, wait_until, wait_until_eq};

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

/// The diff of `f.txt` open in a native window, whose modified side has two hunks.
fn show(cx: &mut TestAppContext) -> Repository {
    show_in("sideBySide", cx)
}

/// `show` with the diff opening in `layout`.
fn show_in(layout: &str, cx: &mut TestAppContext) -> Repository {
    show_staged(layout, None, cx)
}

/// `show_in` with `staged`, when given, as the staged text of the file.
fn show_staged(layout: &str, staged: Option<&str>, cx: &mut TestAppContext) -> Repository {
    let repository = Repository::launch(&[("f.txt", CHANGED)], true, &[], cx);
    repository
        .product
        .set_setting("diff.layout", layout.into(), cx);
    repository.set_baselines(&[("f.txt", BASE, staged)], cx);
    repository.set_status(&[("Unstaged", &[("f.txt", "modified")])], cx);
    let window = &repository.window;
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
    repository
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
    let shown = show(cx);
    let window = &shown.window;
    // The caret starts on an unchanged line.
    assert!(zones(window, cx).is_empty());
    let buttons: Vec<String> = UNSTAGED.map(str::to_owned).to_vec();
    // Offsets: "1\n" is 2 bytes, "TWO\n" starts at 2.
    window.set_composite_caret(1, 2, cx);
    wait_until_eq(cx, |cx| zones(window, cx), [(1, buttons.clone())]);
    // The second hunk replaces the first's zone.
    window.set_composite_caret(1, CHANGED.find("EIGHT").unwrap(), cx);
    wait_until_eq(cx, |cx| zones(window, cx), [(7, buttons.clone())]);
    window.set_composite_caret(1, 0, cx);
    wait_until(cx, |cx| zones(window, cx).is_empty());
    // The original side has none.
    assert!(window.composite_zones(cx)[0].is_empty());
}

#[gpui::test]
fn stage_hunk_from_the_toolbar_runs_on_the_hunk_and_the_button_follows_its_staging(
    cx: &mut TestAppContext,
) {
    let shown = show(cx);
    let window = &shown.window;
    window.set_composite_caret(1, 2, cx);
    wait_until(cx, |cx| !zones(window, cx).is_empty());
    window.click_composite_zone_button("Stage Hunk", cx);
    wait_until_eq(
        cx,
        |cx| shown.calls(cx),
        [json!({
            "call": "stageHunk",
            "repository": uri(shown.root()),
            "file": shown.file("f.txt"),
            "line": 1,
        })],
    );
    // The backend now holds the hunk.
    shown.set_baselines(&[("f.txt", BASE, Some("1\nTWO\n3\n4\n5\n6\n7\n8\n"))], cx);
    wait_until(cx, |cx| {
        zones(window, cx)
            .first()
            .is_some_and(|(_, buttons)| buttons.contains(&"Unstage Hunk".to_owned()))
    });
    // The diff tab stays.
    assert_eq!(window.composite_titles(cx), ["Diff: f.txt"]);
}

#[gpui::test]
fn discard_hunk_from_the_toolbar_restores_the_baseline_lines(cx: &mut TestAppContext) {
    let shown = show(cx);
    let window = &shown.window;
    window.set_composite_caret(1, 2, cx);
    wait_until(cx, |cx| !zones(window, cx).is_empty());
    window.click_composite_zone_button("Discard Hunk", cx);
    wait_until(cx, |cx| {
        window.composite_editors(cx)[1].text == "1\n2\n3\n4\n5\n6\n7\nEIGHT\n"
    });
}

#[gpui::test]
fn inline_the_toolbar_sits_above_the_hunks_original_lines(cx: &mut TestAppContext) {
    let shown = show_in("inline", cx);
    let window = &shown.window;
    window.set_composite_caret(0, 2, cx);
    wait_until_eq(cx, |cx| zones(window, cx).len(), 1);
    assert_eq!(zones(window, cx)[0].0, 1);
    // Rows of a line are its zone's, then its block's, then its text.
    assert_eq!(
        window.composite_editors(cx)[0].blocks[0],
        (1, vec!["2".to_owned()])
    );
}

#[gpui::test]
fn show_hunk_in_a_diff_leaves_the_toolbar_without_the_baseline_lines(cx: &mut TestAppContext) {
    let shown = show(cx);
    let window = &shown.window;
    window.set_composite_caret(1, CHANGED.find("EIGHT").unwrap(), cx);
    wait_until(cx, |cx| !zones(window, cx).is_empty());
    window.focus_composite_editor(1, cx);
    // The gutter mark's command moves the caret to the hunk; its toolbar follows.
    assert_eq!(
        window.run_command("vcs.showHunk", cx),
        CommandOutcome::Completed
    );
    // The command awaits all it does, so a popup with the baseline lines would
    // already be open: the zone stays the toolbar alone, on the hunk's line.
    settle(cx);
    let buttons: Vec<String> = UNSTAGED.map(str::to_owned).to_vec();
    wait_until_eq(
        cx,
        |cx| {
            let zones = window.composite_zones(cx).pop().unwrap();
            zones
                .iter()
                .map(|zone| (zone.line, zone.buttons.clone(), zone.texts.len()))
                .collect::<Vec<_>>()
        },
        [(7, buttons, 0)],
    );
}

#[gpui::test]
fn against_the_staged_text_the_toolbar_follows_the_hunks_of_the_staged_text(
    cx: &mut TestAppContext,
) {
    // The first change is staged, the second is not.
    let shown = show_staged("sideBySide", Some("1\nTWO\n3\n4\n5\n6\n7\n8\n"), cx);
    let window = &shown.window;
    let root = uri(shown.root());
    let file = shown.file("f.txt");
    let arguments = [("backend", "fake"), ("repository", &root), ("file", &file)];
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
    wait_until_eq(cx, |cx| zones(window, cx), [(7, buttons.clone())]);
    window.set_composite_caret(1, 2, cx);
    wait_until(cx, |cx| zones(window, cx).is_empty());
    // Discarding restores the staged text's lines, not the last commit's.
    window.set_composite_caret(1, CHANGED.find("EIGHT").unwrap(), cx);
    wait_until(cx, |cx| !zones(window, cx).is_empty());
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
        window.composite_labels(cx).contains(&"Baseline".to_owned())
    });
}

/// Forty lines, optionally with `changed` replaced by "X".
fn forty(changed: &[usize]) -> String {
    (1..=40)
        .map(|line| {
            if changed.contains(&line) {
                "X\n".to_owned()
            } else {
                format!("{line}\n")
            }
        })
        .collect()
}

fn modified_hidden(window: &TestWindow, cx: &mut TestAppContext) -> Vec<std::ops::Range<usize>> {
    window.composite_editors(cx)[1].hidden.clone()
}

#[gpui::test]
fn switching_the_base_hides_the_unchanged_runs_of_the_new_comparison(cx: &mut TestAppContext) {
    // Line 5 is staged, line 35 is not: the two comparisons have different runs.
    let repository = Repository::launch(&[("f.txt", &forty(&[5, 35]))], true, &[], cx);
    let (head, staged) = (forty(&[]), forty(&[5]));
    repository.set_baselines(&[("f.txt", &head, Some(&staged))], cx);
    repository.set_status(&[("Unstaged", &[("f.txt", "modified")])], cx);
    let window = &repository.window;
    let tree = window.tree("vcs.changes.tree", cx);
    wait_until(cx, |cx| tree.labels(cx).contains(&"f.txt".to_owned()));
    tree.gesture("f.txt", "doubleClick", cx);
    wait_until(cx, |cx| !window.composite_titles(cx).is_empty());
    wait_until(cx, |cx| {
        window
            .composite_editors(cx)
            .last()
            .is_some_and(|editor| editor.bands.len() == 2 && !editor.hidden.is_empty())
    });
    let against_head = modified_hidden(window, cx);
    let root = uri(repository.root());
    let file = repository.file("f.txt");
    let arguments = [("backend", "fake"), ("repository", &root), ("file", &file)];
    assert_eq!(
        window.run_command_with("vcs.toggleDiffBase", &arguments, cx),
        CommandOutcome::Completed
    );
    wait_until(cx, |cx| {
        let hidden = modified_hidden(window, cx);
        window.composite_labels(cx).contains(&"Staged".to_owned())
            && !hidden.is_empty()
            && hidden != against_head
    });
    let against_staged = modified_hidden(window, cx);
    assert_eq!(against_staged.len(), 1);
    // A fully expanded tab stays expanded across the switch.
    assert_eq!(
        window.run_command("diff.toggleCollapseUnchanged", cx),
        CommandOutcome::Completed
    );
    wait_until(cx, |cx| modified_hidden(window, cx).is_empty());
    assert_eq!(
        window.run_command_with("vcs.toggleDiffBase", &arguments, cx),
        CommandOutcome::Completed
    );
    wait_until(cx, |cx| {
        window.composite_labels(cx).contains(&"Baseline".to_owned())
    });
    settle(cx);
    assert!(modified_hidden(window, cx).is_empty());
}

/// The Changes view over `a.txt` and `b.txt`, with the preview diff of the
/// first focused at its last hunk.
fn show_pair(cx: &mut TestAppContext) -> Repository {
    let repository = Repository::launch(&[("a.txt", CHANGED), ("b.txt", CHANGED)], true, &[], cx);
    repository.set_baselines(&[("a.txt", BASE, None), ("b.txt", BASE, None)], cx);
    repository.set_status(
        &[("Unstaged", &[("a.txt", "modified"), ("b.txt", "modified")])],
        cx,
    );
    let window = &repository.window;
    let tree = window.tree("vcs.changes.tree", cx);
    wait_until(cx, |cx| tree.labels(cx).contains(&"a.txt".to_owned()));
    tree.gesture("a.txt", "click", cx);
    wait_until_eq(cx, |cx| window.composite_titles(cx), ["Diff: a.txt"]);
    window.focus_composite_editor(1, cx);
    window.set_composite_caret(1, CHANGED.find("EIGHT").unwrap(), cx);
    wait_until(cx, |cx| !zones(window, cx).is_empty());
    repository
}

#[gpui::test]
fn the_difference_commands_walk_across_the_files_of_the_group(cx: &mut TestAppContext) {
    let shown = show_pair(cx);
    let window = &shown.window;
    let tree = window.tree("vcs.changes.tree", cx);
    let run = |command: &str, cx: &mut TestAppContext| {
        assert_eq!(window.run_command(command, cx), CommandOutcome::Completed);
        settle(cx);
    };
    // The step replaces the preview tab the command ran in.
    let step = |command: &str, cx: &mut TestAppContext| {
        assert_eq!(
            window.run_command(command, cx),
            CommandOutcome::InvalidTarget
        );
    };
    let caret = |cx: &mut TestAppContext| window.composite_editors(cx)[1].caret_line;

    run("diff.nextHunk", cx);
    assert_eq!(
        window.message(cx).as_deref(),
        Some("Last difference. Press again for the next file (b.txt)")
    );
    assert_eq!(window.composite_titles(cx), ["Diff: a.txt"]);

    // The next file replaces the preview, focused at its first hunk.
    step("diff.nextHunk", cx);
    wait_until_eq(cx, |cx| window.composite_titles(cx), ["Diff: b.txt"]);
    assert_eq!(window.composite_previews(cx), [true]);
    wait_until_eq(cx, caret, 1);
    wait_until(cx, |cx| tree.selected(cx).as_deref() == Some("b.txt"));

    // The commands go on in it without a click, to the end of the group.
    run("diff.nextHunk", cx);
    assert_eq!(caret(cx), 7);
    run("diff.nextHunk", cx);
    assert_eq!(
        window.message(cx).as_deref(),
        Some("Last difference in the last file")
    );

    // And back, landing on the last hunk.
    run("diff.previousHunk", cx);
    run("diff.previousHunk", cx);
    step("diff.previousHunk", cx);
    wait_until_eq(cx, |cx| window.composite_titles(cx), ["Diff: a.txt"]);
    wait_until_eq(cx, caret, 7);
    wait_until(cx, |cx| tree.selected(cx).as_deref() == Some("a.txt"));
}

#[gpui::test]
fn the_toolbars_hunk_buttons_step_to_the_next_file(cx: &mut TestAppContext) {
    let shown = show_pair(cx);
    let window = &shown.window;
    window.click_composite_zone_button("Next Hunk", cx);
    assert_eq!(
        window.message(cx).as_deref(),
        Some("Last difference. Press again for the next file (b.txt)")
    );
    window.click_composite_zone_button("Next Hunk", cx);
    wait_until_eq(cx, |cx| window.composite_titles(cx), ["Diff: b.txt"]);
    // Its first hunk has the caret, and with it the toolbar.
    wait_until_eq(
        cx,
        |cx| zones(window, cx).first().map(|zone| zone.0),
        Some(1),
    );
    window.click_composite_zone_button("Previous Hunk", cx);
    window.click_composite_zone_button("Previous Hunk", cx);
    wait_until_eq(cx, |cx| window.composite_titles(cx), ["Diff: a.txt"]);
}
