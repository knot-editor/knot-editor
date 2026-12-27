#![allow(clippy::single_range_in_vec_init)]
//! `@knot/diff` in the launched product, called through its contract by a
//! probe package.
use gpui::TestAppContext;
use knot::test_support::{
    CommandOutcome, FoldReveal, TestProduct, TestWindow, advance, settle, wait_until, wait_until_eq,
};

const PROBE_MANIFEST: &str = r#"{ "name": "@knot/test-probe", "apiVersion": 1, "version": "0.1.0", "main": "dist/main.js", "requires": ["@knot/diff"] }"#;
const PROBE: &str = r#"
import { diffs } from "@knot/diff";
import { commands, documents, settings } from "knot";
let open = null;
const sides = {
  original: { label: "HEAD", text: "a\nb\nc\nd\ne\nf\ng\nh\n" },
  modified: { label: "Now", text: "a\nB\nc\nd\nf\nG\nh\n" },
};
await commands.register("probe.snapshots", async () => {
  open = await (await diffs.client()).open({ ...sides, title: "Diff: x.txt", path: "file:///w/x.txt", line: 1 });
});
const numbered = (from, to) => Array.from({ length: to - from }, (_, line) => `line ${from + line}\n`).join("");
await commands.register("probe.long", async () => {
  open = await (await diffs.client()).open({
    original: { label: "HEAD", text: numbered(0, 100) },
    modified: { label: "Now", text: numbered(0, 10) + numbered(200, 210) + numbered(10, 100) },
  });
});
await commands.register("probe.long-at", async () => {
  open = await (await diffs.client()).open({
    original: { label: "HEAD", text: numbered(0, 100) },
    modified: { label: "Now", text: numbered(0, 10) + numbered(200, 210) + numbered(10, 100) },
    line: 60,
  });
});
await commands.register("probe.touch", async () => {
  const touched = numbered(0, 40) + "changed\n" + numbered(41, 100);
  await (await diffs.client()).setText({ id: open, side: "original", text: touched });
});
await commands.register("probe.document", async () => {
  const [document] = await documents.list();
  open = await (await diffs.client()).open({
    original: { label: "HEAD", text: "one\ntwo\n" },
    modified: { label: "Working copy", document: document.id },
  });
});
await commands.register("probe.replace", async () => {
  await (await diffs.client()).setText({ id: open, side: "original", text: "a\nb\nc\nd\ne\nf\ng\nh\ni\n" });
});
await commands.register("probe.spaces", async () => {
  open = await (await diffs.client()).open({
    original: { label: "HEAD", text: "a\n\tb\nc\n" },
    modified: { label: "Now", text: "a\n    b\nc\n" },
  });
});
await commands.register("probe.word", async () => {
  open = await (await diffs.client()).open({
    original: { label: "HEAD", text: "a\nfoo bar\nc\n" },
    modified: { label: "Now", text: "a\nfoo baz\nc\n" },
  });
});
await commands.register("probe.new-file", async () => {
  open = await (await diffs.client()).open({
    original: { label: "Empty", text: "" },
    modified: { label: "Working Copy", text: numbered(0, 100) + "edit\n" },
  });
});
await commands.register("probe.staged-version", async () => {
  await (await diffs.client()).setText({ id: open, side: "original", label: "Staged", text: numbered(0, 100), refold: true });
  await (await diffs.client()).setText({ id: open, side: "staged", text: numbered(0, 100) });
});
const inserted = numbered(0, 10) + numbered(200, 210) + numbered(10, 100);
const rebased = numbered(0, 10) + numbered(200, 210) + numbered(10, 60) + "changed\n" + numbered(61, 100);
/** Lets `count` host requests pass, to reach a later point of a comparison. */
const pass = async (count) => { for (let turn = 0; turn < count; turn++) await settings.get("diff.contextLines"); };
let round = 0;
await commands.register("probe.rebase-while-comparing", async () => {
  const client = await diffs.client();
  const even = round % 2 === 0;
  // The staged text starts a comparison, and each round replaces the base a little later into it.
  const comparing = client.setText({ id: open, side: "staged", text: even ? inserted : "" });
  await pass(round++);
  await client.setText({ id: open, side: "original", label: even ? "Staged" : "HEAD", text: even ? rebased : numbered(0, 100), refold: true });
  await comparing;
});
const step = (label, start) => ({ label, command: "probe.step", arguments: { label, start } });
const around = { previous: step("before.rs", "lastHunk"), next: step("after.rs", "firstHunk") };
/** Opens the diff the step names, at the hunk it asks for. */
await commands.register("probe.step", async ({ arguments: { label, start } }) => {
  await (await diffs.client()).open({ ...sides, title: label, start });
});
await commands.register("probe.stepping", async () => {
  open = await (await diffs.client()).open({ ...sides, title: "middle.rs", start: "firstHunk", steps: around });
});
await commands.register("probe.stepping-equal", async () => {
  open = await (await diffs.client()).open({ original: sides.original, modified: sides.original, steps: around });
});
await commands.register("probe.stepping-alone", async () => {
  open = await (await diffs.client()).open({ ...sides, start: "lastHunk", steps: {} });
});
// Ignoring whitespace, the last hunk starts past the modified text's last line.
const shorter = {
  original: { label: "HEAD", text: "a\nb\nc\n" },
  modified: { label: "Now", text: "A\nb" },
};
await commands.register("probe.shorter", async () => {
  open = await (await diffs.client()).open({ ...shorter, start: "firstHunk" });
});
await commands.register("probe.shorter-stepping", async () => {
  open = await (await diffs.client()).open({ ...shorter, title: "middle.rs", start: "firstHunk", steps: around });
});
await commands.register("probe.set-steps", async ({ arguments: steps }) => {
  await (await diffs.client()).setSteps({ id: open, ...(steps === null ? {} : { steps }) });
});
await commands.register("probe.activate", async ({ arguments: start }) => {
  await (await diffs.client()).activate({ id: open, start });
});
await commands.register("probe.close", async () => {
  await (await diffs.client()).close(open);
});
"#;

fn packages() -> &'static [knot_bundled::BundledSource] {
    let mut packages = knot_ext_vcs::PACKAGES.to_vec();
    packages.push(knot_bundled::BundledSource {
        manifest: PROBE_MANIFEST,
        data: &[],
        assets: &[],
        sources: &[("dist/main.js", PROBE)],
    });
    Box::leak(packages.into_boxed_slice())
}

fn run(window: &TestWindow, command: &str, cx: &mut TestAppContext) {
    assert_eq!(window.run_command(command, cx), CommandOutcome::Completed);
}

type Marks = (Vec<(usize, String)>, Vec<(usize, String)>);

/// The line bands and the wedges of each editor.
fn bands(window: &TestWindow, cx: &mut TestAppContext) -> Vec<Marks> {
    window
        .composite_editors(cx)
        .into_iter()
        .map(|editor| (editor.bands, editor.wedges))
        .collect()
}

fn key(key: &str) -> String {
    key.to_owned()
}

#[gpui::test]
fn a_diff_of_snapshots_shows_bands_wedges_and_a_strip_in_a_composite_tab(cx: &mut TestAppContext) {
    let product = TestProduct::launch(packages(), cx);
    let window = product.active_window(cx);
    run(&window, "probe.snapshots", cx);
    wait_until(cx, |cx| !window.composite_links(cx).is_empty());

    assert_eq!(window.composite_titles(cx), ["Diff: x.txt"]);
    assert_eq!(window.composite_tooltips(cx), ["/w/x.txt\nHEAD ↔ Now"]);
    assert_eq!(window.composite_labels(cx), ["HEAD", "Now"]);
    let editors = window.composite_editors(cx);
    assert_eq!(editors[0].text, "a\nb\nc\nd\ne\nf\ng\nh\n");
    assert_eq!(editors[1].text, "a\nB\nc\nd\nf\nG\nh\n");
    // `b` became `B`, `e` was removed, `f`/`g` became `G`.
    assert_eq!(
        window.composite_links(cx),
        [
            (1..2, 1..2, key("diff.modified.background")),
            (4..5, 4..4, key("diff.removed.background")),
            (6..7, 5..6, key("diff.modified.background")),
        ]
    );
    wait_until(cx, |cx| {
        bands(&window, cx)
            .iter()
            .all(|(bands, _)| !bands.is_empty())
    });
    assert_eq!(
        bands(&window, cx),
        [
            (
                vec![
                    (1, key("diff.modified.background")),
                    (4, key("diff.removed.background")),
                    (6, key("diff.modified.background")),
                ],
                vec![],
            ),
            (
                vec![
                    (1, key("diff.modified.background")),
                    (5, key("diff.modified.background")),
                ],
                vec![(4, key("diff.removed"))],
            ),
        ]
    );
    // The caret starts at the requested line of the modified side.
    assert_eq!(window.composite_editors(cx)[1].caret_line, 1);
    assert_eq!(
        window.composite_toolbar(cx),
        // The position badge and the spacer run nothing.
        [
            "",
            "diff.previousHunk",
            "diff.nextHunk",
            "diff.applyToLeft",
            "diff.applyToRight",
            "diff.toggleCollapseUnchanged",
            "",
            "diff.toggleIgnoreWhitespace",
            "diff.toggleScrollLink",
            "diff.toggleLayout"
        ]
    );
    for editor in window.composite_editors(cx) {
        assert!(editor.key_contexts.contains(&key("diff")));
    }
}

/// The original's lines above each hunk of the snapshots probe's diff, inline.
fn inline_blocks() -> Vec<(usize, Vec<String>)> {
    [(1, "b"), (4, "e"), (5, "g")]
        .map(|(line, text)| (line, vec![text.to_owned()]))
        .to_vec()
}

#[gpui::test]
fn the_layout_command_switches_between_side_by_side_and_inline(cx: &mut TestAppContext) {
    let product = TestProduct::launch(packages(), cx);
    let window = product.active_window(cx);
    run(&window, "probe.snapshots", cx);
    wait_until(cx, |cx| !window.composite_links(cx).is_empty());
    assert_eq!(window.composite_editors(cx).len(), 2);

    run(&window, "diff.toggleLayout", cx);
    wait_until_eq(cx, |cx| window.composite_editors(cx).len(), 1);
    wait_until(cx, |cx| !window.composite_editors(cx)[0].blocks.is_empty());
    let editors = window.composite_editors(cx);
    assert_eq!(editors[0].text, "a\nB\nc\nd\nf\nG\nh\n");
    assert_eq!(editors[0].blocks, inline_blocks());
    assert_eq!(window.composite_links(cx), []);
    assert_eq!(window.composite_labels(cx), ["HEAD ↔ Now"]);
    wait_until(cx, |cx| !bands(&window, cx)[0].0.is_empty());
    assert_eq!(
        bands(&window, cx)[0],
        (
            vec![
                (1, key("diff.modified.background")),
                (5, key("diff.modified.background")),
            ],
            vec![(4, key("diff.removed"))],
        )
    );

    run(&window, "diff.toggleLayout", cx);
    wait_until_eq(cx, |cx| window.composite_editors(cx).len(), 2);
    assert_eq!(window.composite_editors(cx)[1].blocks, []);
    assert_eq!(window.composite_labels(cx), ["HEAD", "Now"]);
    wait_until_eq(cx, |cx| window.composite_links(cx).len(), 3);
    wait_until(cx, |cx| {
        bands(&window, cx)
            .iter()
            .all(|(bands, _)| !bands.is_empty())
    });
}

#[gpui::test]
fn the_diff_layout_setting_opens_a_diff_inline_and_hunk_commands_follow_the_modified_text(
    cx: &mut TestAppContext,
) {
    let product = TestProduct::launch(packages(), cx);
    let window = product.active_window(cx);
    product.set_setting("diff.layout", "inline".into(), cx);
    run(&window, "probe.snapshots", cx);
    wait_until(cx, |cx| {
        window
            .composite_editors(cx)
            .first()
            .is_some_and(|editor| !editor.blocks.is_empty())
    });
    assert_eq!(window.composite_editors(cx).len(), 1);
    assert_eq!(window.composite_editors(cx)[0].blocks, inline_blocks());
    assert_eq!(
        window.composite_toolbar(cx),
        [
            "",
            "diff.previousHunk",
            "diff.nextHunk",
            "diff.applyToLeft",
            "diff.applyToRight",
            "diff.toggleCollapseUnchanged",
            "",
            "diff.toggleIgnoreWhitespace",
            "diff.toggleScrollLink",
            "diff.toggleLayout"
        ]
    );

    window.focus_composite_editor(0, cx);
    let mut visited = Vec::new();
    for _ in 0..3 {
        run(&window, "diff.nextHunk", cx);
        visited.push(window.composite_editors(cx)[0].caret_line);
    }
    assert_eq!(visited, [4, 5, 1]);
}

#[gpui::test]
fn a_snapshot_side_refuses_typing(cx: &mut TestAppContext) {
    let product = TestProduct::launch(packages(), cx);
    let window = product.active_window(cx);
    run(&window, "probe.snapshots", cx);
    wait_until(cx, |cx| !window.composite_links(cx).is_empty());
    for index in [0, 1] {
        window.focus_composite_editor(index, cx);
        window.type_input("x", cx);
    }
    let editors = window.composite_editors(cx);
    assert_eq!(editors[0].text, "a\nb\nc\nd\ne\nf\ng\nh\n");
    assert_eq!(editors[1].text, "a\nB\nc\nd\nf\nG\nh\n");
}

#[gpui::test]
fn a_document_side_is_editable_and_the_diff_follows_its_edits(cx: &mut TestAppContext) {
    let product = TestProduct::launch(packages(), cx);
    let window = product.active_window(cx);
    window.new_document(cx);
    window.append("one\ntwo\n", cx);
    run(&window, "probe.document", cx);
    wait_until(cx, |cx| !window.composite_editors(cx).is_empty());
    assert_eq!(window.composite_links(cx), []);

    window.focus_composite_editor(1, cx);
    window.type_input("X", cx);
    advance(cx, super::DEBOUNCE);
    wait_until(cx, |cx| !window.composite_links(cx).is_empty());
    let editors = window.composite_editors(cx);
    assert!(editors[1].text.contains('X'), "{:?}", editors[1].text);
    assert_eq!(window.document_texts(cx).last().unwrap(), &editors[1].text);
    wait_until(cx, |cx| !bands(&window, cx)[1].0.is_empty());
}

#[gpui::test]
fn scrolling_one_side_scrolls_the_other_through_the_hunks(cx: &mut TestAppContext) {
    let product = TestProduct::launch(packages(), cx);
    product.set_setting("diff.collapseUnchanged", false.into(), cx);
    let window = product.active_window(cx);
    run(&window, "probe.long", cx);
    wait_until(cx, |cx| !window.composite_links(cx).is_empty());
    let scrolls = |cx: &mut TestAppContext| {
        let editors = window.composite_editors(cx);
        [editors[0].scroll_line, editors[1].scroll_line]
    };
    // Ten lines were inserted at line 10 of the modified side.
    window.scroll_composite_editor(0, 50., cx);
    assert_eq!(scrolls(cx), [50., 60.]);
    window.scroll_composite_editor(1, 30., cx);
    assert_eq!(scrolls(cx), [20., 30.]);
    window.scroll_composite_editor(1, 4., cx);
    assert_eq!(scrolls(cx), [4., 4.]);
}

#[gpui::test]
fn the_hunk_commands_move_the_caret_between_hunks_and_wrap(cx: &mut TestAppContext) {
    let product = TestProduct::launch(packages(), cx);
    let window = product.active_window(cx);
    run(&window, "probe.snapshots", cx);
    wait_until(cx, |cx| !window.composite_links(cx).is_empty());
    window.focus_composite_editor(1, cx);

    // The modified side's hunks start at lines 1, 4 (a removal), and 5.
    let caret = |cx: &mut TestAppContext| window.composite_editors(cx)[1].caret_line;
    let mut visited = Vec::new();
    for _ in 0..4 {
        run(&window, "diff.nextHunk", cx);
        visited.push(caret(cx));
    }
    assert_eq!(visited, [4, 5, 1, 4]);
    run(&window, "diff.previousHunk", cx);
    assert_eq!(caret(cx), 1);
    run(&window, "diff.previousHunk", cx);
    assert_eq!(caret(cx), 5);
}

const NEXT_ANNOUNCED: &str = "Last difference. Press again for the next file (after.rs)";
const PREVIOUS_ANNOUNCED: &str = "First difference. Press again for the previous file (before.rs)";

/// Runs the probe command that opens a diff, and focuses its modified side.
fn open_stepping(product: &TestProduct, command: &str, cx: &mut TestAppContext) -> TestWindow {
    let window = product.active_window(cx);
    run(&window, command, cx);
    wait_until(cx, |cx| !window.composite_editors(cx).is_empty());
    window.focus_composite_editor(1, cx);
    settle(cx);
    window
}

fn modified_caret(window: &TestWindow, cx: &mut TestAppContext) -> usize {
    window.composite_editors(cx)[1].caret_line
}

/// Runs a hunk command and returns the message shown after it.
fn press(window: &TestWindow, command: &str, cx: &mut TestAppContext) -> Option<String> {
    run(window, command, cx);
    settle(cx);
    window.message(cx)
}

#[gpui::test]
fn a_second_press_at_the_last_hunk_runs_the_next_step(cx: &mut TestAppContext) {
    let product = TestProduct::launch(packages(), cx);
    let window = open_stepping(&product, "probe.stepping", cx);
    assert_eq!(modified_caret(&window, cx), 1);
    for line in [4, 5] {
        assert_eq!(press(&window, "diff.nextHunk", cx), None);
        assert_eq!(modified_caret(&window, cx), line);
    }

    assert_eq!(
        press(&window, "diff.nextHunk", cx).as_deref(),
        Some(NEXT_ANNOUNCED)
    );
    assert_eq!(modified_caret(&window, cx), 5);
    assert_eq!(window.composite_titles(cx), ["middle.rs"]);

    press(&window, "diff.nextHunk", cx);
    wait_until_eq(cx, |cx| window.composite_titles(cx).len(), 2);
    assert!(window.composite_titles(cx).contains(&key("after.rs")));
}

#[gpui::test]
fn next_wraps_at_a_hunk_past_the_last_line(cx: &mut TestAppContext) {
    let product = TestProduct::launch(packages(), cx);
    product.set_setting("diff.ignoreWhitespace", true.into(), cx);
    let window = open_stepping(&product, "probe.shorter", cx);
    let links = window.composite_links(cx);
    assert_eq!((&links[1].0, &links[1].1), (&(2..3), &(2..2)));
    for line in [1, 0, 1] {
        run(&window, "diff.nextHunk", cx);
        assert_eq!(modified_caret(&window, cx), line);
    }
}

#[gpui::test]
fn a_second_press_at_a_hunk_past_the_last_line_runs_the_next_step(cx: &mut TestAppContext) {
    let product = TestProduct::launch(packages(), cx);
    product.set_setting("diff.ignoreWhitespace", true.into(), cx);
    let window = open_stepping(&product, "probe.shorter-stepping", cx);
    assert_eq!(press(&window, "diff.nextHunk", cx), None);
    assert_eq!(modified_caret(&window, cx), 1);
    assert_eq!(
        press(&window, "diff.nextHunk", cx).as_deref(),
        Some(NEXT_ANNOUNCED)
    );
    assert_eq!(window.composite_titles(cx), ["middle.rs"]);

    press(&window, "diff.nextHunk", cx);
    wait_until(cx, |cx| {
        window.composite_titles(cx).contains(&key("after.rs"))
    });
}

#[gpui::test]
fn a_second_press_at_the_first_hunk_runs_the_previous_step(cx: &mut TestAppContext) {
    let product = TestProduct::launch(packages(), cx);
    let window = open_stepping(&product, "probe.stepping", cx);
    assert_eq!(
        press(&window, "diff.previousHunk", cx).as_deref(),
        Some(PREVIOUS_ANNOUNCED)
    );
    assert_eq!(modified_caret(&window, cx), 1);
    press(&window, "diff.previousHunk", cx);
    wait_until(cx, |cx| {
        window.composite_titles(cx).contains(&key("before.rs"))
    });
}

#[gpui::test]
fn moving_the_caret_or_changing_the_steps_forgets_the_first_press(cx: &mut TestAppContext) {
    let product = TestProduct::launch(packages(), cx);
    let window = open_stepping(&product, "probe.stepping", cx);
    run(&window, "diff.nextHunk", cx);
    run(&window, "diff.nextHunk", cx);
    press(&window, "diff.nextHunk", cx);

    // Away from the hunk and back.
    window.press("down", cx);
    settle(cx);
    window.press("up", cx);
    settle(cx);
    assert_eq!(modified_caret(&window, cx), 5);
    press(&window, "diff.nextHunk", cx);
    assert_eq!(window.composite_titles(cx), ["middle.rs"]);

    // The other direction.
    run(&window, "diff.previousHunk", cx);
    run(&window, "diff.nextHunk", cx);
    press(&window, "diff.nextHunk", cx);
    assert_eq!(window.composite_titles(cx), ["middle.rs"]);

    // Another file took the announced one's place.
    let steps = serde_json::json!({ "next": { "label": "other.rs", "command": "probe.step", "arguments": { "label": "other.rs", "start": "firstHunk" } } });
    assert_eq!(
        window.run_command_json("probe.set-steps", steps, cx),
        CommandOutcome::Completed
    );
    assert_eq!(
        press(&window, "diff.nextHunk", cx).as_deref(),
        Some("Last difference. Press again for the next file (other.rs)")
    );
    assert_eq!(window.composite_titles(cx), ["middle.rs"]);
}

#[gpui::test]
fn an_edit_forgets_the_first_press(cx: &mut TestAppContext) {
    let product = TestProduct::launch(packages(), cx);
    let window = open_stepping(&product, "probe.stepping", cx);
    for _ in 0..3 {
        press(&window, "diff.nextHunk", cx);
    }
    // The original's text changes, which leaves the caret of the modified side.
    run(&window, "probe.replace", cx);
    wait_until_eq(cx, |cx| window.composite_links(cx).len(), 4);
    press(&window, "diff.nextHunk", cx);
    press(&window, "diff.nextHunk", cx);
    assert_eq!(window.composite_titles(cx), ["middle.rs"]);
}

#[gpui::test]
fn the_last_file_says_so_and_a_diff_whose_steps_are_removed_wraps(cx: &mut TestAppContext) {
    let product = TestProduct::launch(packages(), cx);
    let window = open_stepping(&product, "probe.stepping-alone", cx);
    assert_eq!(modified_caret(&window, cx), 5);
    for _ in 0..2 {
        assert_eq!(
            press(&window, "diff.nextHunk", cx).as_deref(),
            Some("Last difference in the last file")
        );
        assert_eq!(modified_caret(&window, cx), 5);
    }
    run(&window, "diff.previousHunk", cx);
    run(&window, "diff.previousHunk", cx);
    assert_eq!(
        press(&window, "diff.previousHunk", cx).as_deref(),
        Some("First difference in the first file")
    );
    assert_eq!(modified_caret(&window, cx), 1);

    run(&window, "probe.set-steps", cx);
    run(&window, "diff.previousHunk", cx);
    assert_eq!(modified_caret(&window, cx), 5);
}

#[gpui::test]
fn a_diff_without_hunks_steps_on_the_second_press(cx: &mut TestAppContext) {
    let product = TestProduct::launch(packages(), cx);
    let window = open_stepping(&product, "probe.stepping-equal", cx);
    assert_eq!(
        press(&window, "diff.nextHunk", cx).as_deref(),
        Some(NEXT_ANNOUNCED)
    );
    press(&window, "diff.nextHunk", cx);
    wait_until(cx, |cx| {
        window.composite_titles(cx).contains(&key("after.rs"))
    });
}

#[gpui::test]
fn activating_a_diff_at_a_hunk_moves_the_caret_of_both_sides(cx: &mut TestAppContext) {
    let product = TestProduct::launch(packages(), cx);
    let window = open_stepping(&product, "probe.stepping", cx);
    for (start, lines) in [("lastHunk", [6, 5]), ("firstHunk", [1, 1])] {
        assert_eq!(
            window.run_command_json("probe.activate", start.into(), cx),
            CommandOutcome::Completed
        );
        let editors = window.composite_editors(cx);
        assert_eq!([editors[0].caret_line, editors[1].caret_line], lines);
    }
}

#[gpui::test]
fn f7_moves_between_hunks_in_a_diff(cx: &mut TestAppContext) {
    let product = TestProduct::launch(packages(), cx);
    let window = product.active_window(cx);
    run(&window, "probe.snapshots", cx);
    wait_until(cx, |cx| !window.composite_links(cx).is_empty());
    window.focus_composite_editor(1, cx);
    for (key, line) in [("f7", 4), ("f7", 5), ("shift-f7", 4)] {
        window.press(key, cx);
        wait_until_eq(cx, |cx| window.composite_editors(cx)[1].caret_line, line);
    }
}

#[gpui::test]
fn the_hunk_commands_are_unavailable_outside_a_diff(cx: &mut TestAppContext) {
    let product = TestProduct::launch(packages(), cx);
    let window = product.active_window(cx);
    window.new_document(cx);
    assert_eq!(
        window.run_command("diff.nextHunk", cx),
        CommandOutcome::Unavailable
    );
}

#[gpui::test]
fn setting_a_snapshot_replaces_its_text_and_closing_ends_the_tab(cx: &mut TestAppContext) {
    let product = TestProduct::launch(packages(), cx);
    let window = product.active_window(cx);
    run(&window, "probe.snapshots", cx);
    wait_until(cx, |cx| !window.composite_links(cx).is_empty());
    // The caret of the replaced side stays where it was.
    window.focus_composite_editor(0, cx);
    window.press("down", cx);
    window.press("down", cx);
    wait_until_eq(cx, |cx| window.composite_editors(cx)[0].caret_line, 2);
    // The command runs in the modified editor.
    window.focus_composite_editor(1, cx);
    run(&window, "probe.replace", cx);
    wait_until(cx, |cx| {
        window.composite_editors(cx)[0].text.ends_with("i\n")
    });
    wait_until_eq(cx, |cx| window.composite_links(cx).len(), 4);
    assert_eq!(window.composite_editors(cx)[0].caret_line, 2);

    // The command ends the tab it ran in.
    assert_eq!(
        window.run_command("probe.close", cx),
        CommandOutcome::InvalidTarget
    );
    wait_until(cx, |cx| window.composite_titles(cx).is_empty());
}

/// A window with the file open, edited to "one\nTWO\n" over the stored "one\ntwo\n".
fn dirty_file(cx: &mut TestAppContext) -> (TestProduct, TestWindow, tempfile::TempDir) {
    dirty_file_in(TestProduct::launch(packages(), cx), cx)
}

/// [`dirty_file`] in a native window, which prompts need.
fn dirty_file_windowed(cx: &mut TestAppContext) -> (TestProduct, TestWindow, tempfile::TempDir) {
    let product = TestProduct::launch_windowed(packages(), cx);
    product.watch_files(cx);
    dirty_file_in(product, cx)
}

fn dirty_file_in(
    product: TestProduct,
    cx: &mut TestAppContext,
) -> (TestProduct, TestWindow, tempfile::TempDir) {
    let directory = knot::test_support::resolved_tempdir();
    let path = directory.path().join("a.txt");
    std::fs::write(&path, "one\ntwo\n").unwrap();
    let window = product.active_window(cx);
    window.open_path(&path, cx);
    wait_until(cx, |cx| {
        window.document_texts(cx).contains(&"one\ntwo\n".to_owned())
    });
    window.focus_document(cx);
    window.type_input("X", cx);
    (product, window, directory)
}

#[gpui::test]
fn compare_with_saved_opens_the_file_on_disk_against_the_document(cx: &mut TestAppContext) {
    let (_product, window, _directory) = dirty_file(cx);
    let edited = window.document_texts(cx).pop().unwrap();
    assert_ne!(edited, "one\ntwo\n");
    run(&window, "diff.compareWithSaved", cx);
    wait_until(cx, |cx| !window.composite_links(cx).is_empty());

    assert_eq!(window.composite_titles(cx), ["Diff: a.txt"]);
    assert_eq!(window.composite_labels(cx), ["On Disk", "a.txt"]);
    let editors = window.composite_editors(cx);
    assert_eq!(editors[0].text, "one\ntwo\n");
    assert_eq!(editors[1].text, edited);
}

#[gpui::test]
fn compare_with_saved_replaces_its_earlier_diff(cx: &mut TestAppContext) {
    let (_product, window, _directory) = dirty_file(cx);
    run(&window, "diff.compareWithSaved", cx);
    wait_until(cx, |cx| !window.composite_links(cx).is_empty());
    // Run from the diff's own editor, the command closes the tab it ran in.
    window.focus_composite_editor(1, cx);
    assert_eq!(
        window.run_command("diff.compareWithSaved", cx),
        CommandOutcome::InvalidTarget
    );
    wait_until(cx, |cx| {
        window.composite_titles(cx) == ["Diff: a.txt"] && !window.composite_links(cx).is_empty()
    });
}

#[gpui::test]
fn compare_with_saved_of_an_unchanged_file_shows_a_notice_and_no_tab(cx: &mut TestAppContext) {
    let (_product, window, _directory) = dirty_file(cx);
    run(&window, "editor.undo", cx);
    run(&window, "diff.compareWithSaved", cx);
    wait_until(cx, |cx| {
        window.message(cx).as_deref() == Some("No differences from the file on disk.")
    });
    assert_eq!(window.composite_titles(cx), Vec::<String>::new());
}

#[gpui::test]
fn compare_with_saved_is_unavailable_for_an_untitled_document(cx: &mut TestAppContext) {
    let product = TestProduct::launch(packages(), cx);
    let window = product.active_window(cx);
    window.new_document(cx);
    assert_eq!(
        window.run_command("diff.compareWithSaved", cx),
        CommandOutcome::Unavailable
    );
}

#[gpui::test]
fn show_difference_in_the_changed_on_disk_prompt_opens_the_diff(cx: &mut TestAppContext) {
    let (_product, window, directory) = dirty_file_windowed(cx);
    window.activate(cx);
    std::fs::write(directory.path().join("a.txt"), "one\nexternal\n").unwrap();
    wait_until(cx, |cx| cx.has_pending_prompt());
    cx.simulate_prompt_answer("Show Difference");
    wait_until(cx, |cx| {
        !window.composite_titles(cx).is_empty() && !window.composite_links(cx).is_empty()
    });

    assert_eq!(window.composite_titles(cx), ["Diff: a.txt"]);
    assert_eq!(window.composite_editors(cx)[0].text, "one\nexternal\n");
}

#[gpui::test]
fn show_difference_in_a_save_conflict_opens_the_diff_and_cancels_the_save(cx: &mut TestAppContext) {
    let (_product, window, directory) = dirty_file_windowed(cx);
    window.activate(cx);
    std::fs::write(directory.path().join("a.txt"), "one\nexternal\n").unwrap();
    wait_until(cx, |cx| cx.has_pending_prompt());
    cx.simulate_prompt_answer("Keep");
    let save = window.start_command("file.save", cx);
    wait_until(cx, |cx| cx.has_pending_prompt());
    cx.simulate_prompt_answer("Show Difference");
    assert_eq!(save.finish(cx), CommandOutcome::Cancelled);
    wait_until(cx, |cx| {
        !window.composite_titles(cx).is_empty() && !window.composite_links(cx).is_empty()
    });
    assert_eq!(window.composite_titles(cx), ["Diff: a.txt"]);
}

/// The hidden lines of each editor of the first composite tab.
fn hidden(window: &TestWindow, cx: &mut TestAppContext) -> Vec<Vec<std::ops::Range<usize>>> {
    window
        .composite_editors(cx)
        .into_iter()
        .map(|editor| editor.hidden)
        .collect()
}

/// Opens the long diff, a hundred lines with ten inserted after the tenth.
fn open_long(product: &TestProduct, cx: &mut TestAppContext) -> TestWindow {
    let window = product.active_window(cx);
    run(&window, "probe.long", cx);
    wait_until(cx, |cx| !window.composite_links(cx).is_empty());
    window
}

#[gpui::test]
fn a_diff_opens_with_its_long_unchanged_runs_hidden_on_both_sides(cx: &mut TestAppContext) {
    let product = TestProduct::launch(packages(), cx);
    let window = open_long(&product, cx);
    wait_until(cx, |cx| !hidden(&window, cx)[0].is_empty());
    // Both texts end in an empty line; three lines stay beside the insertion.
    assert_eq!(
        hidden(&window, cx),
        [vec![0..7, 13..101], vec![0..7, 23..111]]
    );
    assert_eq!(
        window.composite_toolbar(cx)[5],
        "diff.toggleCollapseUnchanged"
    );
}

#[gpui::test]
fn the_context_setting_sets_how_many_lines_stay_beside_a_change(cx: &mut TestAppContext) {
    let product = TestProduct::launch(packages(), cx);
    product.set_setting("diff.contextLines", 1.into(), cx);
    let window = open_long(&product, cx);
    wait_until(cx, |cx| !hidden(&window, cx)[0].is_empty());
    assert_eq!(
        hidden(&window, cx),
        [vec![0..9, 11..101], vec![0..9, 21..111]]
    );
}

#[gpui::test]
fn a_diff_opens_whole_when_collapsing_is_off(cx: &mut TestAppContext) {
    let product = TestProduct::launch(packages(), cx);
    product.set_setting("diff.collapseUnchanged", false.into(), cx);
    let window = open_long(&product, cx);
    assert_eq!(hidden(&window, cx), [vec![0..0; 0], vec![0..0; 0]]);
}

#[gpui::test]
fn revealing_lines_on_either_side_reveals_the_same_lines_on_the_other(cx: &mut TestAppContext) {
    let product = TestProduct::launch(packages(), cx);
    product.set_setting("editor.foldRevealLines", 2.into(), cx);
    let window = open_long(&product, cx);
    wait_until(cx, |cx| !hidden(&window, cx)[0].is_empty());
    window.reveal_composite_fold(0, FoldReveal::Below, cx);
    wait_until_eq(cx, |cx| hidden(&window, cx)[1][0].clone(), 0..5);
    assert_eq!(
        hidden(&window, cx),
        [vec![0..5, 13..101], vec![0..5, 23..111]]
    );
    window.reveal_composite_fold(1, FoldReveal::Below, cx);
    wait_until_eq(cx, |cx| hidden(&window, cx)[0][0].clone(), 0..3);
    assert_eq!(
        hidden(&window, cx),
        [vec![0..3, 13..101], vec![0..3, 23..111]]
    );
}

#[gpui::test]
fn the_toolbar_button_expands_every_run_and_then_collapses_them_afresh(cx: &mut TestAppContext) {
    let product = TestProduct::launch(packages(), cx);
    product.set_setting("editor.foldRevealLines", 2.into(), cx);
    let window = open_long(&product, cx);
    wait_until(cx, |cx| !hidden(&window, cx)[0].is_empty());
    window.reveal_composite_fold(0, FoldReveal::Below, cx);
    wait_until_eq(cx, |cx| hidden(&window, cx)[1][0].clone(), 0..5);
    run(&window, "diff.toggleCollapseUnchanged", cx);
    wait_until(cx, |cx| {
        hidden(&window, cx) == [vec![0..0; 0], vec![0..0; 0]]
    });
    run(&window, "diff.toggleCollapseUnchanged", cx);
    wait_until(cx, |cx| !hidden(&window, cx)[1].is_empty());
    assert_eq!(
        hidden(&window, cx),
        [vec![0..7, 13..101], vec![0..7, 23..111]]
    );
}

#[gpui::test]
fn inline_hides_only_the_modified_side_and_the_original_follows_when_it_returns(
    cx: &mut TestAppContext,
) {
    let product = TestProduct::launch(packages(), cx);
    product.set_setting("diff.layout", "inline".into(), cx);
    let window = product.active_window(cx);
    run(&window, "probe.long", cx);
    wait_until(cx, |cx| {
        hidden(&window, cx)
            .first()
            .is_some_and(|hidden| !hidden.is_empty())
    });
    assert_eq!(hidden(&window, cx), [vec![0..7, 23..111]]);
    window.reveal_composite_fold(0, FoldReveal::All, cx);
    assert_eq!(hidden(&window, cx), [vec![23..111]]);

    run(&window, "diff.toggleLayout", cx);
    wait_until_eq(cx, |cx| window.composite_editors(cx).len(), 2);
    wait_until(cx, |cx| !hidden(&window, cx)[0].is_empty());
    assert_eq!(hidden(&window, cx), [vec![13..101], vec![23..111]]);
}

#[gpui::test]
fn a_changed_word_is_highlighted_on_each_side(cx: &mut TestAppContext) {
    let product = TestProduct::launch(packages(), cx);
    let window = product.active_window(cx);
    run(&window, "probe.word", cx);
    wait_until(cx, |cx| {
        window
            .composite_editors(cx)
            .iter()
            .all(|editor| !editor.words.is_empty())
    });
    let words: Vec<_> = window
        .composite_editors(cx)
        .into_iter()
        .map(|editor| editor.words)
        .collect();
    assert_eq!(
        words,
        [
            vec![(1, 4, 7, key("diff.removed.inline"))],
            vec![(1, 4, 7, key("diff.added.inline"))],
        ]
    );
}

#[gpui::test]
fn the_toolbar_button_compares_without_whitespace_for_the_open_tab_only(cx: &mut TestAppContext) {
    let product = TestProduct::launch(packages(), cx);
    let window = product.active_window(cx);
    run(&window, "probe.spaces", cx);
    wait_until(cx, |cx| !window.composite_links(cx).is_empty());
    assert_eq!(window.composite_links(cx).len(), 1);

    run(&window, "diff.toggleIgnoreWhitespace", cx);
    wait_until(cx, |cx| window.composite_links(cx).is_empty());

    run(&window, "diff.toggleIgnoreWhitespace", cx);
    wait_until_eq(cx, |cx| window.composite_links(cx).len(), 1);

    // The setting picks how a tab opens.
    product.set_setting("diff.ignoreWhitespace", true.into(), cx);
    // The tab closing under the command is what rejects it.
    window.run_command("probe.close", cx);
    wait_until(cx, |cx| window.composite_titles(cx).is_empty());
    run(&window, "probe.spaces", cx);
    wait_until(cx, |cx| !window.composite_editors(cx).is_empty());
    assert!(window.composite_links(cx).is_empty());
}

#[gpui::test]
fn a_comparison_expands_the_folds_a_new_change_touches_and_refolds_nothing(
    cx: &mut TestAppContext,
) {
    let product = TestProduct::launch(packages(), cx);
    let window = open_long(&product, cx);
    wait_until(cx, |cx| !hidden(&window, cx)[0].is_empty());
    run(&window, "probe.touch", cx);
    advance(cx, super::DEBOUNCE);
    // The new change at line 40 of the original and 50 of the modified text lies in the hidden runs.
    wait_until_eq(cx, |cx| window.composite_links(cx).len(), 2);
    wait_until_eq(cx, |cx| hidden(&window, cx), [vec![0..7], vec![0..7]]);
}

#[gpui::test]
fn replacing_the_base_during_a_comparison_refolds_for_the_new_text(cx: &mut TestAppContext) {
    let product = TestProduct::launch(packages(), cx);
    let window = open_long(&product, cx);
    wait_until(cx, |cx| {
        hidden(&window, cx) == [vec![0..7, 13..101], vec![0..7, 23..111]]
    });
    settle(cx);
    for round in 0..40 {
        run(&window, "probe.rebase-while-comparing", cx);
        settle(cx);
        // The base differs from the modified text at line 70 in one round, by the insertion in the next.
        let expected = if round % 2 == 0 {
            [vec![0..67, 74..111], vec![0..67, 74..111]]
        } else {
            [vec![0..7, 13..101], vec![0..7, 23..111]]
        };
        assert_eq!(hidden(&window, cx), expected, "round {round}");
        advance(cx, super::DEBOUNCE);
    }
}

#[gpui::test]
fn the_requested_line_stays_visible_without_opening_its_whole_run(cx: &mut TestAppContext) {
    let product = TestProduct::launch(packages(), cx);
    let window = product.active_window(cx);
    run(&window, "probe.long-at", cx);
    wait_until(cx, |cx| !window.composite_links(cx).is_empty());
    wait_until(cx, |cx| {
        hidden(&window, cx).iter().all(|hidden| hidden.len() == 3)
    });
    assert_eq!(window.composite_editors(cx)[1].caret_line, 60);
    assert_eq!(
        hidden(&window, cx),
        [vec![0..7, 13..47, 54..101], vec![0..7, 23..57, 64..111]]
    );
}

fn compare_dirty(cx: &mut TestAppContext) -> (TestProduct, TestWindow, tempfile::TempDir) {
    let shown = dirty_file(cx);
    run(&shown.1, "diff.compareWithSaved", cx);
    wait_until(cx, |cx| !shown.1.composite_links(cx).is_empty());
    shown
}

#[gpui::test]
fn apply_to_right_restores_the_saved_lines_in_one_undo_step_and_the_diff_refreshes(
    cx: &mut TestAppContext,
) {
    let (_product, window, _directory) = compare_dirty(cx);
    let edited = window.document_texts(cx).pop().unwrap();
    window.focus_composite_editor(1, cx);
    run(&window, "diff.applyToRight", cx);
    wait_until_eq(
        cx,
        |cx| window.composite_editors(cx)[1].text.clone(),
        "one\ntwo\n".to_owned(),
    );
    // The edit reaches the package at some point while waiting, so each
    // poll moves past the debounce it may have started.
    wait_until(cx, |cx| {
        cx.executor().advance_clock(super::DEBOUNCE);
        window.composite_links(cx).is_empty()
    });

    run(&window, "editor.undo", cx);
    assert_eq!(window.composite_editors(cx)[1].text, edited);
    wait_until(cx, |cx| {
        cx.executor().advance_clock(super::DEBOUNCE);
        !window.composite_links(cx).is_empty()
    });
}

#[gpui::test]
fn apply_to_right_takes_the_hunk_at_the_caret_of_either_side(cx: &mut TestAppContext) {
    let (_product, window, _directory) = compare_dirty(cx);
    window.focus_composite_editor(0, cx);
    run(&window, "diff.applyToRight", cx);
    wait_until_eq(
        cx,
        |cx| window.composite_editors(cx)[1].text.clone(),
        "one\ntwo\n".to_owned(),
    );
}

#[gpui::test]
fn the_apply_keys_edit_the_document_side(cx: &mut TestAppContext) {
    let (_product, window, _directory) = compare_dirty(cx);
    window.focus_composite_editor(1, cx);
    window.press("ctrl-alt-shift-right", cx);
    wait_until_eq(
        cx,
        |cx| window.composite_editors(cx)[1].text.clone(),
        "one\ntwo\n".to_owned(),
    );
}

#[gpui::test]
fn apply_to_right_takes_the_hunk_a_side_and_line_name(cx: &mut TestAppContext) {
    let (_product, window, _directory) = compare_dirty(cx);
    window.focus_composite_editor(1, cx);
    assert_eq!(
        window.run_command_json(
            "diff.applyToRight",
            serde_json::json!({ "side": "original", "line": 0 }),
            cx
        ),
        CommandOutcome::Completed
    );
    wait_until_eq(
        cx,
        |cx| window.composite_editors(cx)[1].text.clone(),
        "one\ntwo\n".to_owned(),
    );
}

#[gpui::test]
fn apply_to_right_takes_a_hunk_past_the_last_line(cx: &mut TestAppContext) {
    let product = TestProduct::launch(packages(), cx);
    product.set_setting("diff.ignoreWhitespace", true.into(), cx);
    let window = product.active_window(cx);
    window.new_document(cx);
    window.append("one", cx);
    run(&window, "probe.document", cx);
    wait_until(cx, |cx| !window.composite_links(cx).is_empty());
    let links = window.composite_links(cx);
    assert_eq!((&links[0].0, &links[0].1), (&(1..2), &(1..1)));

    window.focus_composite_editor(1, cx);
    run(&window, "diff.applyToRight", cx);
    wait_until_eq(
        cx,
        |cx| window.composite_editors(cx)[1].text.clone(),
        "one\ntwo\n".to_owned(),
    );
}

#[gpui::test]
fn apply_to_left_is_unavailable_on_a_snapshot(cx: &mut TestAppContext) {
    let (_product, window, _directory) = compare_dirty(cx);
    window.focus_composite_editor(1, cx);
    assert_eq!(
        window.run_command("diff.applyToLeft", cx),
        CommandOutcome::Unavailable
    );
    assert_eq!(window.composite_editors(cx)[0].text, "one\ntwo\n");
}

#[gpui::test]
fn apply_to_right_is_unavailable_off_a_hunk_and_rejects_a_stale_diff(cx: &mut TestAppContext) {
    let (_product, window, _directory) = compare_dirty(cx);
    window.focus_composite_editor(1, cx);
    // The second line is unchanged.
    window.set_composite_caret(1, 6, cx);
    assert_eq!(
        window.run_command("diff.applyToRight", cx),
        CommandOutcome::Unavailable
    );

    window.set_composite_caret(1, 0, cx);
    window.type_input("Y", cx);
    assert!(matches!(
        window.run_command("diff.applyToRight", cx),
        CommandOutcome::HandlerFailure { .. }
    ));
}

#[gpui::test]
fn scrolling_follows_the_hunks_after_the_original_is_replaced(cx: &mut TestAppContext) {
    let product = TestProduct::launch(packages(), cx);
    let window = product.active_window(cx);
    run(&window, "probe.new-file", cx);
    wait_until(cx, |cx| !window.composite_links(cx).is_empty());
    run(&window, "probe.staged-version", cx);
    advance(cx, super::DEBOUNCE);
    wait_until_eq(cx, |cx| window.composite_links(cx).len(), 1);
    window.scroll_composite_editor(1, 50., cx);
    assert_eq!(window.composite_editors(cx)[0].scroll_line, 50.);
    window.scroll_composite_editor(0, 20., cx);
    assert_eq!(window.composite_editors(cx)[1].scroll_line, 20.);
}
