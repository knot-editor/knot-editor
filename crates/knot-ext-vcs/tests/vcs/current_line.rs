//! The blame of the caret line, shown after it, over the fake backend.
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gpui::TestAppContext;
use knot::test_support::{CommandOutcome, advance, wait_until_eq};
use serde_json::json;

use super::fake::Repository;

const TEXT: &str = "a\nb\nc\nd\n";
const REST: Duration = Duration::from_millis(300);

/// `file.txt` equal to its baseline, blamed to Alice (lines 0-1, 100 days
/// ago) and Bob (lines 2-3, an hour ago), with the caret on its first line.
fn show(cx: &mut TestAppContext) -> Repository {
    let repository = Repository::launch(&[("file.txt", TEXT)], false, &[], cx);
    repository.set_baselines(&[("file.txt", TEXT, None)], cx);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    repository.set_blame(
        "file.txt",
        json!({
            "runs": [
                { "start": 0, "end": 2, "commit": "aaaa" },
                { "start": 2, "end": 4, "commit": "bbbb" },
            ],
            "commits": [
                { "id": "aaaa", "author": "Alice", "email": "alice@example.com", "date": now - 100 * 86_400_000, "summary": "Start", "message": "Start\n\nFirst." },
                { "id": "bbbb", "author": "Bob", "email": "bob@example.com", "date": now - 3_600_000, "summary": "Tweak", "message": "Tweak" },
            ],
        }),
        cx,
    );
    repository
        .window
        .open_path(&repository.root().join("file.txt"), cx);
    repository.window.focus_document(cx);
    repository.window.set_view(0, 0, 0, cx);
    repository
}

fn shown(repository: &Repository, line: usize, cx: &mut TestAppContext) -> Vec<String> {
    repository
        .window
        .virtual_texts(0, line, cx)
        .into_iter()
        .map(|(text, _)| text)
        .collect()
}

#[gpui::test]
fn the_caret_line_shows_its_commit_after_a_rest_with_the_full_message_on_hover(
    cx: &mut TestAppContext,
) {
    let repository = show(cx);
    advance(cx, REST);
    wait_until_eq(
        cx,
        |cx| shown(&repository, 0, cx),
        ["Alice, 3 months ago \u{2022} Start"],
    );
    let hover = repository.window.virtual_texts(0, 0, cx)[0]
        .1
        .clone()
        .unwrap();
    assert!(hover.starts_with("aaaa\nAlice <alice@example.com>\n"));
    assert!(hover.ends_with("\n\nStart\n\nFirst."));
}

#[gpui::test]
fn the_text_follows_the_caret(cx: &mut TestAppContext) {
    let repository = show(cx);
    advance(cx, REST);
    wait_until_eq(cx, |cx| shown(&repository, 0, cx).len(), 1);
    repository.window.press("down", cx);
    repository.window.press("down", cx);
    assert!(shown(&repository, 0, cx).is_empty());
    advance(cx, REST);
    wait_until_eq(
        cx,
        |cx| shown(&repository, 2, cx),
        ["Bob, 1 hour ago \u{2022} Tweak"],
    );
    assert!(shown(&repository, 0, cx).is_empty());
}

#[gpui::test]
fn an_edited_line_is_not_committed_yet(cx: &mut TestAppContext) {
    let repository = show(cx);
    advance(cx, REST);
    wait_until_eq(cx, |cx| shown(&repository, 0, cx).len(), 1);
    repository.window.type_input("x", cx);
    advance(cx, REST);
    wait_until_eq(cx, |cx| shown(&repository, 0, cx), ["Not committed yet"]);
}

#[gpui::test]
fn the_setting_turns_it_off(cx: &mut TestAppContext) {
    let repository = show(cx);
    advance(cx, REST);
    wait_until_eq(cx, |cx| shown(&repository, 0, cx).len(), 1);
    repository
        .product
        .set_setting("vcs.blame.currentLine", false.into(), cx);
    advance(cx, REST);
    wait_until_eq(cx, |cx| shown(&repository, 0, cx).len(), 0);
    repository.window.press("down", cx);
    advance(cx, REST);
    assert!(shown(&repository, 1, cx).is_empty());
}

#[gpui::test]
fn show_inline_blame_shows_the_line_with_the_setting_off_until_the_caret_moves(
    cx: &mut TestAppContext,
) {
    let repository = show(cx);
    repository
        .product
        .set_setting("vcs.blame.currentLine", false.into(), cx);
    advance(cx, REST);
    assert!(shown(&repository, 0, cx).is_empty());
    assert_eq!(
        repository.window.run_command("vcs.showBlame", cx),
        CommandOutcome::Completed
    );
    wait_until_eq(
        cx,
        |cx| shown(&repository, 0, cx),
        ["Alice, 3 months ago \u{2022} Start"],
    );
    repository.window.press("down", cx);
    wait_until_eq(cx, |cx| shown(&repository, 0, cx).len(), 0);
    advance(cx, REST);
    assert!(shown(&repository, 1, cx).is_empty());
}

fn lane(repository: &Repository, cx: &mut TestAppContext) -> Vec<(usize, usize, String)> {
    repository
        .window
        .annotations(0, cx)
        .into_iter()
        .map(|run| (run.lines.start, run.lines.end, run.background.unwrap()))
        .collect()
}

#[gpui::test]
fn toggle_blame_fills_the_lane_follows_edits_and_toggles_off(cx: &mut TestAppContext) {
    let repository = show(cx);
    assert_eq!(
        repository.window.run_command("vcs.toggleBlame", cx),
        CommandOutcome::Completed
    );
    wait_until_eq(
        cx,
        |cx| lane(&repository, cx),
        [
            (0, 2, "vcs.blame.age5".to_owned()),
            (2, 4, "vcs.blame.age1".to_owned()),
        ],
    );
    let runs = repository.window.annotations(0, cx);
    assert_eq!(runs[0].text, "aaaa Alice, 3 months ago");
    assert!(runs[0].hover.as_ref().unwrap().starts_with("aaaa\nAlice"));

    repository.window.type_input("x", cx);
    advance(cx, REST);
    wait_until_eq(
        cx,
        |cx| lane(&repository, cx),
        [
            (0, 1, "vcs.blame.uncommitted".to_owned()),
            (1, 2, "vcs.blame.age5".to_owned()),
            (2, 4, "vcs.blame.age1".to_owned()),
        ],
    );

    assert_eq!(
        repository.window.run_command("vcs.toggleBlame", cx),
        CommandOutcome::Completed
    );
    wait_until_eq(cx, |cx| lane(&repository, cx).len(), 0);
}
