//! The change gutter in the launched product: `@knot/vcs` over the fake
//! backend, whose baseline of `file.txt` is `a`, `b`, `c`, `d` on lines of
//! their own.
use gpui::TestAppContext;
use knot::test_support::{
    CommandOutcome, TestWindow, advance, poll_until, wait_until, wait_until_eq,
};

use super::fake::Repository;

pub(crate) const BASE: &str = "a\nb\nc\nd\n";

/// A window rooted at a repository showing `text` as `file.txt`.
fn show(text: &str, cx: &mut TestAppContext) -> Repository {
    open(text, false, cx)
}

/// As `show`, in a native window, which clicks need.
pub(crate) fn show_windowed(text: &str, cx: &mut TestAppContext) -> Repository {
    open(text, true, cx)
}

fn open(text: &str, windowed: bool, cx: &mut TestAppContext) -> Repository {
    let repository = Repository::launch(&[("file.txt", text)], windowed, &[], cx);
    repository.set_baselines(&[("file.txt", BASE, None)], cx);
    repository
        .window
        .open_path(&repository.root().join("file.txt"), cx);
    repository
}

fn bars(window: &TestWindow, cx: &mut TestAppContext) -> Vec<(usize, &'static str, String)> {
    window.gutter_bars(0, cx)
}

#[gpui::test]
fn modified_added_and_removed_lines_are_marked(cx: &mut TestAppContext) {
    let shown = show("a\nB\nc\nd\ne\n", cx);
    wait_until_eq(
        cx,
        |cx| bars(&shown.window, cx),
        [
            (1, "bar", "diff.modified".to_owned()),
            (4, "bar", "diff.added".to_owned()),
        ],
    );
}

#[gpui::test]
fn marks_carry_a_summary_of_their_hunk(cx: &mut TestAppContext) {
    let shown = show("a\nB\nc\nd\ne\n", cx);
    let window = &shown.window;
    wait_until(cx, |cx| !bars(window, cx).is_empty());
    assert_eq!(
        window.gutter_bar_hovers(0, cx),
        [
            (1, Some("1 line changed".to_owned())),
            (4, Some("1 line added".to_owned())),
        ]
    );
}

#[gpui::test]
fn a_removed_line_is_a_wedge_above_the_line_that_followed_it(cx: &mut TestAppContext) {
    let shown = show("a\nc\nd\n", cx);
    wait_until_eq(
        cx,
        |cx| bars(&shown.window, cx),
        [(1, "deletion", "diff.removed".to_owned())],
    );
}

#[gpui::test]
fn a_hunk_the_staged_text_holds_is_dimmed_and_unstaging_restores_it(cx: &mut TestAppContext) {
    let shown = show("a\nB\nc\nD\n", cx);
    let window = &shown.window;
    let colors = |first: &str, second: &str| {
        vec![(1, "bar", first.to_owned()), (3, "bar", second.to_owned())]
    };
    wait_until_eq(
        cx,
        |cx| bars(window, cx),
        colors("diff.modified", "diff.modified"),
    );
    shown.set_baselines(&[("file.txt", BASE, Some("a\nB\nc\nd\n"))], cx);
    wait_until_eq(
        cx,
        |cx| bars(window, cx),
        colors("diff.modified.staged", "diff.modified"),
    );
    shown.set_baselines(&[("file.txt", BASE, None)], cx);
    wait_until_eq(
        cx,
        |cx| bars(window, cx),
        colors("diff.modified", "diff.modified"),
    );
}

#[gpui::test]
fn a_file_equal_to_its_baseline_shows_nothing_until_it_is_edited(cx: &mut TestAppContext) {
    let shown = show(BASE, cx);
    let window = &shown.window;
    // Let the package see the document before checking that it painted nothing.
    wait_until_eq(cx, |cx| window.document_texts(cx).len(), 1);
    assert!(bars(window, cx).is_empty());

    window.append("e\n", cx);
    advance(cx, super::DEBOUNCE);
    wait_until_eq(
        cx,
        |cx| bars(window, cx),
        [(4, "bar", "diff.added".to_owned())],
    );
}

#[gpui::test]
fn a_file_whose_baseline_goes_loses_its_marks(cx: &mut TestAppContext) {
    let shown = show("a\nB\nc\nd\n", cx);
    let window = &shown.window;
    wait_until(cx, |cx| !bars(window, cx).is_empty());
    shown.set_baselines(&[], cx);
    wait_until(cx, |cx| bars(window, cx).is_empty());
}

/// The line holding the caret of the first editor.
fn caret_line(window: &TestWindow, cx: &mut TestAppContext) -> usize {
    let editor = window.editors(cx).remove(0);
    editor.text[..editor.caret].matches('\n').count()
}

#[gpui::test]
fn alt_f5_moves_between_changes_and_wraps(cx: &mut TestAppContext) {
    // Against a, b, c, d: line 0 modified, c removed before line 2, line 3 added.
    let shown = show("A\nb\nd\ne\n", cx);
    let window = &shown.window;
    wait_until(cx, |cx| !bars(window, cx).is_empty());
    window.focus_document(cx);
    window.set_view(0, 0, 0, cx);

    // A key runs the extension's command, which finishes after the key.
    for (key, expected) in [
        ("alt-f5", 2),
        ("alt-f5", 3),
        ("alt-f5", 0),
        ("alt-shift-f5", 3),
        ("alt-shift-f5", 2),
        ("alt-shift-f5", 0),
    ] {
        window.press(key, cx);
        wait_until_eq(cx, |cx| caret_line(window, cx), expected);
    }
}

#[gpui::test]
fn navigation_does_nothing_without_changes(cx: &mut TestAppContext) {
    let shown = show(BASE, cx);
    let window = &shown.window;
    window.focus_document(cx);
    window.set_view(2, 2, 0, cx);
    window.press("alt-f5", cx);
    assert_eq!(window.editors(cx)[0].caret, 2);
}

#[gpui::test]
fn show_changes_opens_the_baseline_against_the_file_and_follows_a_new_baseline(
    cx: &mut TestAppContext,
) {
    let shown = show("a\nB\nc\nd\n", cx);
    let window = &shown.window;
    wait_until(cx, |cx| !bars(window, cx).is_empty());
    window.focus_document(cx);

    assert_eq!(
        window.run_command("vcs.showChanges", cx),
        knot::test_support::CommandOutcome::Completed
    );
    wait_until_eq(
        cx,
        |cx| super::texts(window, cx),
        [(BASE.to_owned(), "a\nB\nc\nd\n".to_owned())],
    );
    assert_eq!(window.composite_previews(cx), [true]);

    // A commit makes the file its own baseline.
    shown.set_baselines(&[("file.txt", "a\nB\nc\nd\n", None)], cx);
    wait_until_eq(
        cx,
        |cx| super::texts(window, cx),
        [("a\nB\nc\nd\n".to_owned(), "a\nB\nc\nd\n".to_owned())],
    );
    assert_eq!(window.composite_titles(cx).len(), 1);
}

#[gpui::test]
fn stage_file_and_unstage_file_send_the_editors_text_and_follow_the_answer(
    cx: &mut TestAppContext,
) {
    let shown = show("a\nB\nc\nd\n", cx);
    let window = &shown.window;
    wait_until(cx, |cx| !bars(window, cx).is_empty());
    window.focus_document(cx);
    let file = shown.file("file.txt");
    let root = super::fake::uri(shown.root());

    // Nothing is staged yet: the backend unstages nothing, and says so.
    assert_eq!(
        window.run_command("vcs.unstageFile", cx),
        knot::test_support::CommandOutcome::Completed
    );
    wait_until(cx, |cx| {
        window.message(cx).as_deref() == Some("Nothing to unstage.")
    });

    // The unsaved edit is what is staged.
    window.append("e\n", cx);
    advance(cx, super::DEBOUNCE);
    wait_until_eq(cx, |cx| bars(window, cx).len(), 2);
    assert_eq!(
        window.run_command("vcs.stageFile", cx),
        knot::test_support::CommandOutcome::Completed
    );
    wait_until_eq(
        cx,
        |cx| bars(window, cx),
        [
            (1, "bar", "diff.modified.staged".to_owned()),
            (4, "bar", "diff.added.staged".to_owned()),
        ],
    );
    assert_eq!(
        window.run_command("vcs.unstageFile", cx),
        knot::test_support::CommandOutcome::Completed
    );
    wait_until_eq(
        cx,
        |cx| bars(window, cx),
        [
            (1, "bar", "diff.modified".to_owned()),
            (4, "bar", "diff.added".to_owned()),
        ],
    );
    assert_eq!(
        shown.calls(cx),
        [
            serde_json::json!({ "call": "unstage", "repository": root, "path": file }),
            serde_json::json!({ "call": "stage", "repository": root, "path": file, "text": "a\nB\nc\nd\ne\n" }),
            serde_json::json!({ "call": "unstage", "repository": root, "path": file }),
        ]
    );
}

/// Opens `file.txt` holding `text` against `baseline` (none: no baseline),
/// types `x` at its start, moves the caret off that line, and saves.
fn save_after_typing(
    baseline: Option<&str>,
    text: &str,
    marked: &[(usize, &'static str, String)],
    cx: &mut TestAppContext,
) -> String {
    let repository = Repository::launch(&[("file.txt", text)], false, &[], cx);
    // Its traces show which gutter step stalled when the bars never come.
    repository
        .product
        .set_setting("vcs.debug", serde_json::json!(true), cx);
    if let Some(baseline) = baseline {
        repository.set_baselines(&[("file.txt", baseline, None)], cx);
    }
    let window = &repository.window;
    window.open_path(&repository.root().join("file.txt"), cx);
    window.type_input("x", cx);
    window.press("down", cx);
    if baseline.is_some() {
        let mut observed = Vec::new();
        let held = poll_until(cx, |cx| {
            observed = bars(window, cx);
            observed == marked
        });
        assert!(
            held,
            "the bars never came\n  expected: {marked:?}\n  observed: {observed:?}\n  output:\n{}",
            window.tool_text("vcs.output", cx).unwrap_or_default()
        );
    }
    let save = window.start_command("file.save", cx);
    assert_eq!(save.finish(cx), CommandOutcome::Completed);
    std::fs::read_to_string(repository.root().join("file.txt")).unwrap()
}

#[gpui::test]
fn saving_trims_only_the_lines_changed_from_the_baseline(cx: &mut TestAppContext) {
    let text = "a  \nb\nc  \nd  \n";
    assert_eq!(
        save_after_typing(
            Some(text),
            text,
            &[(0, "bar", "diff.modified".to_owned())],
            cx
        ),
        "xa\nb\nc  \nd  \n"
    );
}

#[gpui::test]
fn saving_an_untracked_file_trims_every_line_but_the_cursors(cx: &mut TestAppContext) {
    assert_eq!(
        save_after_typing(
            Some(""),
            "a  \nb  \nc  \n",
            &[
                (0, "bar", "diff.added".to_owned()),
                (1, "bar", "diff.added".to_owned()),
                (2, "bar", "diff.added".to_owned())
            ],
            cx
        ),
        "xa\nb  \nc\n"
    );
}

#[gpui::test]
fn saving_a_file_outside_any_repository_trims_nothing(cx: &mut TestAppContext) {
    assert_eq!(
        save_after_typing(None, "a  \nb  \nc  \n", &[], cx),
        "xa  \nb  \nc  \n"
    );
}
