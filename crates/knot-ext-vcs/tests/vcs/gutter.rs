//! The change gutter in the launched product: `@knot/vcs` over the fake
//! backend, whose baseline of `file.txt` is `a`, `b`, `c`, `d` on lines of
//! their own.
use gpui::TestAppContext;
use knot::test_support::{CommandOutcome, TestWindow, advance, settle, wait_until, wait_until_eq};
use serde_json::json;

use super::fake::{Repository, uri};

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
fn f7_moves_between_changes_and_wraps(cx: &mut TestAppContext) {
    // Against a, b, c, d: line 0 modified, c removed before line 2, line 3 added.
    let shown = show("A\nb\nd\ne\n", cx);
    let window = &shown.window;
    wait_until(cx, |cx| !bars(window, cx).is_empty());
    window.focus_document(cx);
    window.set_view(0, 0, 0, cx);

    // A key runs the extension's command, which finishes after the key.
    for (key, expected) in [
        ("f7", 2),
        ("f7", 3),
        ("f7", 0),
        ("shift-f7", 3),
        ("shift-f7", 2),
        ("shift-f7", 0),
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
    window.press("f7", cx);
    assert_eq!(window.editors(cx)[0].caret, 2);
}

#[gpui::test]
fn show_changes_opens_the_baseline_against_the_file_and_follows_a_new_baseline(
    cx: &mut TestAppContext,
) {
    let shown = show("a\nB\nc\nd\n", cx);
    let window = &shown.window;
    wait_until(cx, |cx| !bars(window, cx).is_empty());
    let status = json!({ "files": [], "groups": [], "ref": { "label": "main" } });
    shown.set(json!({ "status": status }), cx);
    window.focus_document(cx);
    window.set_view(4, 4, 0, cx);

    assert_eq!(
        window.run_command("vcs.showChanges", cx),
        CommandOutcome::Completed
    );
    wait_until_eq(
        cx,
        |cx| super::texts(window, cx),
        [(BASE.to_owned(), "a\nB\nc\nd\n".to_owned())],
    );
    assert_eq!(window.composite_previews(cx), [true]);
    assert_eq!(window.composite_labels(cx), ["main", "Working Copy"]);
    assert_eq!(window.composite_editors(cx)[1].caret_line, 2);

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
    let root = uri(shown.root());

    // Nothing is staged yet: the backend unstages nothing, and says so.
    assert_eq!(
        window.run_command("vcs.unstageFile", cx),
        CommandOutcome::Completed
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
        CommandOutcome::Completed
    );
    wait_until_eq(
        cx,
        |cx| bars(window, cx),
        [
            (1, "bar", "diff.modified.staged".to_owned()),
            (4, "bar", "diff.added.staged".to_owned()),
        ],
    );
    // All of it is staged now.
    assert_eq!(
        window.run_command("vcs.stageFile", cx),
        CommandOutcome::Completed
    );
    wait_until(cx, |cx| {
        window.message(cx).as_deref() == Some("Nothing to stage.")
    });
    assert_eq!(
        window.run_command("vcs.unstageFile", cx),
        CommandOutcome::Completed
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
            serde_json::json!({ "call": "stage", "repository": root, "path": file, "text": "a\nB\nc\nd\ne\n" }),
            serde_json::json!({ "call": "unstage", "repository": root, "path": file }),
        ]
    );
}

#[gpui::test]
fn stage_file_works_while_the_baseline_is_being_fetched(cx: &mut TestAppContext) {
    let shown = show("a\nB\nc\nd\n", cx);
    let window = &shown.window;
    wait_until(cx, |cx| !bars(window, cx).is_empty());
    window.focus_document(cx);
    let fetches = shown.fetched(cx).len();
    shown.run("hold", cx);
    shown.set(json!({}), cx);
    wait_until_eq(cx, |cx| shown.fetched(cx).len(), fetches + 1);

    assert_eq!(
        window.run_command("vcs.stageFile", cx),
        CommandOutcome::Completed
    );
    assert_eq!(shown.calls(cx).len(), 1);
    shown.run("release", cx);
    wait_until_eq(
        cx,
        |cx| bars(window, cx),
        [(1, "bar", "diff.modified.staged".to_owned())],
    );
}

#[gpui::test]
fn an_edit_that_races_the_marks_does_not_lose_them(cx: &mut TestAppContext) {
    let shown = show(BASE, cx);
    let window = &shown.window;
    wait_until_eq(cx, |cx| shown.fetched(cx).len(), 1);
    settle(cx);
    shown
        .product
        .hold_requests("replaceEditorContributions", cx);
    shown.set_baselines(&[("file.txt", "a\nb\nc\n", None)], cx);
    shown.product.wait_for_held_requests(1, cx);
    window.append("e\n", cx);
    shown.product.release_held_requests(cx);
    // The clock stands still, so the edit's own delayed comparison never runs.
    wait_until_eq(
        cx,
        |cx| bars(window, cx),
        [
            (3, "bar", "diff.added".to_owned()),
            (4, "bar", "diff.added".to_owned()),
        ],
    );
}

#[gpui::test]
fn a_backend_that_registers_again_takes_its_files_over_from_its_earlier_registration(
    cx: &mut TestAppContext,
) {
    let shown = show("a\nB\nc\nd\n", cx);
    let window = &shown.window;
    wait_until_eq(
        cx,
        |cx| bars(window, cx),
        [(1, "bar", "diff.modified".to_owned())],
    );
    let files = json!({ shown.file("file.txt"): { "text": "a\nB\nc\n" } });
    shown.set(json!({ "files": files, "quiet": true }), cx);
    shown.run("register", cx);
    let added = [(3, "bar", "diff.added".to_owned())];
    wait_until_eq(cx, |cx| bars(window, cx), added.clone());

    // The earlier registration no longer holds the ID.
    shown.run("withdraw", cx);
    settle(cx);
    assert_eq!(bars(window, cx), added);
}

#[gpui::test]
fn saving_fetches_the_baseline_again(cx: &mut TestAppContext) {
    let shown = show(BASE, cx);
    let window = &shown.window;
    window.append("e\n", cx);
    advance(cx, super::DEBOUNCE);
    wait_until_eq(
        cx,
        |cx| bars(window, cx),
        [(4, "bar", "diff.added".to_owned())],
    );
    let files = json!({ shown.file("file.txt"): { "text": "a\nb\nc\nd\ne\n" } });
    shown.set(json!({ "files": files, "quiet": true }), cx);
    let save = window.start_command("file.save", cx);
    assert_eq!(save.finish(cx), CommandOutcome::Completed);
    wait_until(cx, |cx| bars(window, cx).is_empty());
}

#[gpui::test]
fn a_moved_file_compares_with_the_baseline_of_its_new_repository(cx: &mut TestAppContext) {
    let shown = show("a\nB\nc\nd\n", cx);
    let window = &shown.window;
    wait_until(cx, |cx| !bars(window, cx).is_empty());
    let inner = shown.root().join("inner");
    std::fs::create_dir(&inner).unwrap();
    let moved = uri(&inner.join("moved.txt"));
    let files = json!({ moved.as_str(): { "text": "a\nB\nc\n" } });
    shown.set(json!({ "repository": uri(&inner), "files": files }), cx);
    assert_eq!(
        window.run_command_with(
            "test.vcs.rename",
            &[("from", &shown.file("file.txt")), ("to", &moved)],
            cx
        ),
        CommandOutcome::Completed
    );
    wait_until_eq(
        cx,
        |cx| bars(window, cx),
        [(3, "bar", "diff.added".to_owned())],
    );
}

#[gpui::test]
fn a_closed_file_is_not_followed(cx: &mut TestAppContext) {
    let shown = show("a\nB\nc\nd\n", cx);
    let window = &shown.window;
    std::fs::write(shown.root().join("other.txt"), "x\n").unwrap();
    window.open_path(&shown.root().join("other.txt"), cx);
    wait_until_eq(cx, |cx| shown.fetched(cx), ["file.txt", "other.txt"]);
    assert_eq!(
        window.run_command("workbench.close-tab", cx),
        CommandOutcome::Completed
    );
    settle(cx);
    shown.set(json!({}), cx);
    wait_until_eq(
        cx,
        |cx| shown.fetched(cx),
        ["file.txt", "other.txt", "file.txt"],
    );
}

#[gpui::test]
fn an_untitled_document_has_no_marks(cx: &mut TestAppContext) {
    let shown = show(BASE, cx);
    let window = &shown.window;
    window.new_document(cx);
    window.append("x\n", cx);
    advance(cx, super::DEBOUNCE);
    assert!(window.gutter_bars(1, cx).is_empty());
    assert_eq!(shown.fetched(cx), ["file.txt"]);
}

#[gpui::test]
fn show_diff_says_so_when_the_file_does_not_differ_from_the_base(cx: &mut TestAppContext) {
    let shown = show(BASE, cx);
    let window = &shown.window;
    wait_until_eq(cx, |cx| shown.fetched(cx).len(), 1);
    settle(cx);
    window.focus_document(cx);
    let show_diff = |base: &str, cx: &mut TestAppContext| {
        assert_eq!(
            window.run_command_with("vcs.showChanges", &[("base", base)], cx),
            CommandOutcome::Completed
        );
        window.message(cx)
    };
    assert_eq!(
        show_diff("head", cx).as_deref(),
        Some("No changes from the last commit.")
    );
    // The file is all staged: it differs from the last commit only.
    shown.set_baselines(&[("file.txt", "a\nb\nc\n", Some(BASE))], cx);
    wait_until(cx, |cx| !bars(window, cx).is_empty());
    assert_eq!(
        show_diff("index", cx).as_deref(),
        Some("No changes from the staged text.")
    );
    assert!(window.composite_titles(cx).is_empty());
    show_diff("head", cx);
    wait_until_eq(
        cx,
        |cx| super::texts(window, cx),
        [("a\nb\nc\n".to_owned(), BASE.to_owned())],
    );
}

#[gpui::test]
fn show_diff_is_unavailable_without_a_baseline(cx: &mut TestAppContext) {
    let shown = Repository::launch(&[("file.txt", BASE)], false, &[], cx);
    let window = &shown.window;
    window.open_path(&shown.root().join("file.txt"), cx);
    wait_until_eq(cx, |cx| shown.fetched(cx).len(), 1);
    window.focus_document(cx);
    assert_eq!(
        window.run_command("vcs.showChanges", cx),
        CommandOutcome::Unavailable
    );
}

/// `show` with the file's diff open against its baseline.
fn show_diff(cx: &mut TestAppContext) -> Repository {
    let shown = show("a\nB\nc\nd\n", cx);
    let window = &shown.window;
    wait_until(cx, |cx| !bars(window, cx).is_empty());
    window.focus_document(cx);
    window.run_command("vcs.showChanges", cx);
    wait_until_eq(cx, |cx| super::texts(window, cx).len(), 1);
    shown
}

#[gpui::test]
fn an_open_diff_closes_when_the_baseline_goes(cx: &mut TestAppContext) {
    let shown = show_diff(cx);
    // A command ends with the tab it ran in, so the backend's runs in the file's.
    shown.window.open_path(&shown.root().join("file.txt"), cx);
    shown.set_baselines(&[], cx);
    wait_until(cx, |cx| shown.window.composite_titles(cx).is_empty());
}

#[gpui::test]
fn an_open_diff_outlives_a_restart_of_its_backend_and_then_follows_it_again(
    cx: &mut TestAppContext,
) {
    let shown = show_diff(cx);
    let window = &shown.window;
    shown.run("withdraw", cx);
    wait_until(cx, |cx| bars(window, cx).is_empty());
    assert_eq!(super::texts(window, cx)[0].0, BASE);

    let files = json!({ shown.file("file.txt"): { "text": "a\nx\nc\nd\n" } });
    shown.set(json!({ "files": files, "quiet": true }), cx);
    shown.run("register", cx);
    wait_until(cx, |cx| super::texts(window, cx)[0].0 == "a\nx\nc\nd\n");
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
    if let Some(baseline) = baseline {
        repository.set_baselines(&[("file.txt", baseline, None)], cx);
    }
    let window = &repository.window;
    window.open_path(&repository.root().join("file.txt"), cx);
    window.type_input("x", cx);
    window.press("down", cx);
    // An edit after the first paint is diffed once the delay elapses.
    advance(cx, super::DEBOUNCE);
    if baseline.is_some() {
        wait_until_eq(cx, |cx| bars(window, cx), marked.to_vec());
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
