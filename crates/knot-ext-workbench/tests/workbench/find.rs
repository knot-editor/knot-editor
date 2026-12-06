//! The bundled Find package, driven from its keys in an editor.
use gpui::TestAppContext;

use super::bundled::only;
use knot::test_support::{TestEditor, TestProduct, wait_until, wait_until_eq};

const FIND: &str = if cfg!(target_os = "macos") {
    "<d-f>"
} else {
    "<c-f>"
};
const NEXT: &str = if cfg!(target_os = "macos") {
    "<d-g>"
} else {
    "<f3>"
};
const PREVIOUS: &str = if cfg!(target_os = "macos") {
    "<s-d-g>"
} else {
    "<s-f3>"
};
const MATCH: &str = "editor.findMatch";
const CURRENT: &str = "editor.findMatchCurrent";

fn message(editor: &TestEditor, cx: &mut TestAppContext) -> Option<String> {
    editor.first_bar(cx).and_then(|(message, _)| message)
}

fn wait_for_message(editor: &TestEditor, expected: &str, cx: &mut TestAppContext) {
    wait_until_eq(cx, |cx| message(editor, cx), Some(expected.to_owned()));
}

fn open_with(editor: &TestEditor, query: &str, cx: &mut TestAppContext) {
    editor.press_unsettled(FIND, cx);
    wait_until(cx, |cx| editor.first_bar(cx).is_some());
    editor.type_input(query, cx);
}

#[gpui::test]
fn typing_highlights_matches_and_the_keys_step_between_them(cx: &mut TestAppContext) {
    let product = TestProduct::start(only(&["@knot/find"]), cx);
    let editor = product.windowed_editor("foo bar\nFoo baz foo\n", cx);

    open_with(&editor, "foo", cx);
    wait_for_message(&editor, "1 of 3", cx);
    assert_eq!(editor.caret(cx), 3);
    let colors = |cx: &mut TestAppContext| {
        editor
            .decorations(cx)
            .into_iter()
            .map(|(start, _, color)| (start, color))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        colors(cx),
        [
            (0, CURRENT.to_owned()),
            (8, MATCH.to_owned()),
            (16, MATCH.to_owned())
        ]
    );

    // Enter and the next key step from the bar, ⇧Enter and the previous key
    // step back, wrapping at the ends.
    editor.press_unsettled("<cr>", cx);
    wait_for_message(&editor, "2 of 3", cx);
    assert_eq!(editor.caret(cx), 11);
    editor.press_unsettled(NEXT, cx);
    wait_for_message(&editor, "3 of 3", cx);
    editor.press_unsettled(NEXT, cx);
    wait_for_message(&editor, "1 of 3", cx);
    editor.press_unsettled("<s-cr>", cx);
    wait_for_message(&editor, "3 of 3", cx);
    editor.press_unsettled(PREVIOUS, cx);
    wait_for_message(&editor, "2 of 3", cx);
    assert_eq!(editor.caret(cx), 11);

    // The bar keeps its text; the keys went to the bar, not the text.
    assert_eq!(editor.first_bar(cx).unwrap().1, "foo");
    assert_eq!(editor.marked(cx).replace('‸', ""), "foo bar\nFoo baz foo\n");
}

#[gpui::test]
fn escape_closes_the_bar_and_clears_the_highlights(cx: &mut TestAppContext) {
    let product = TestProduct::start(only(&["@knot/find"]), cx);
    let editor = product.windowed_editor("foo bar\nbaz\n", cx);

    open_with(&editor, "baz", cx);
    wait_for_message(&editor, "1 of 1", cx);
    editor.press_unsettled("<esc>", cx);
    wait_until(cx, |cx| {
        editor.first_bar(cx).is_none() && editor.decorations(cx).is_empty()
    });
    // The match stays selected, and typing edits the text again.
    assert_eq!(editor.marked(cx), "foo bar\n‸baz‸\n");

    // With the bar closed, the next key finds from the caret with no bar.
    editor.select(0, 0, cx);
    editor.press_unsettled(NEXT, cx);
    wait_until_eq(cx, |cx| editor.caret(cx), 11);
    assert!(editor.first_bar(cx).is_none());
    assert!(editor.decorations(cx).is_empty());
}

#[gpui::test]
fn edits_while_the_bar_is_open_search_again(cx: &mut TestAppContext) {
    let product = TestProduct::start(only(&["@knot/find"]), cx);
    let editor = product.windowed_editor("ab\nab\n", cx);

    open_with(&editor, "ab", cx);
    wait_for_message(&editor, "1 of 2", cx);
    // Deleting the first match leaves one, and the current match is gone.
    editor.run_command("editor.delete-forward", cx);
    wait_for_message(&editor, "1 result", cx);
    assert_eq!(editor.decorations(cx).len(), 1);
}

#[gpui::test]
fn two_finds_at_once_share_one_bar(cx: &mut TestAppContext) {
    let product = TestProduct::start(only(&["@knot/find"]), cx);
    let editor = product.windowed_editor("ab\nab\n", cx);

    editor.run_commands_at_once(&["editor.find", "editor.find"], cx);
    assert!(editor.first_bar(cx).is_some());
    // Once closed, no other session of the editor brings the bar back on an
    // edit.
    editor.press_unsettled("<esc>", cx);
    wait_until(cx, |cx| editor.first_bar(cx).is_none());
    editor.run_command("editor.delete-forward", cx);
    assert!(editor.first_bar(cx).is_none());
    assert!(editor.decorations(cx).is_empty());
}

#[gpui::test]
fn two_splits_of_one_buffer_keep_their_own_bars_and_highlights(cx: &mut TestAppContext) {
    let product = TestProduct::start(only(&["@knot/find"]), cx);
    let first = product.windowed_editor("foo bar\nbar baz\n", cx);
    let second = first.split(cx);

    open_with(&second, "foo", cx);
    wait_for_message(&second, "1 of 1", cx);
    assert_eq!(second.decorations(cx).len(), 1);
    assert!(first.first_bar(cx).is_none());
    assert!(first.decorations(cx).is_empty());

    first.focus(cx);
    open_with(&first, "bar", cx);
    wait_for_message(&first, "1 of 2", cx);
    assert_eq!(first.decorations(cx).len(), 2);
    // The other split keeps its own search.
    assert_eq!(message(&second, cx).as_deref(), Some("1 of 1"));
    assert_eq!(second.decorations(cx), [(0, 3, CURRENT.to_owned())]);

    // Closing one bar leaves the other split's highlights.
    first.press_unsettled("<esc>", cx);
    wait_until(cx, |cx| {
        first.first_bar(cx).is_none() && first.decorations(cx).is_empty()
    });
    assert_eq!(second.decorations(cx).len(), 1);
}

#[gpui::test]
fn more_than_a_thousand_matches_highlight_a_thousand(cx: &mut TestAppContext) {
    let product = TestProduct::start(only(&["@knot/find"]), cx);
    let editor = product.windowed_editor(&"x\n".repeat(1500), cx);

    open_with(&editor, "x", cx);
    wait_for_message(&editor, "1000+", cx);
    assert_eq!(editor.decorations(cx).len(), 1000);
    // Stepping past the highlighted matches still finds the rest.
    editor.select(2 * 1100, 2 * 1100, cx);
    editor.press_unsettled(NEXT, cx);
    wait_until_eq(cx, |cx| editor.caret(cx), 2 * 1100 + 1);
}

#[gpui::test]
fn the_key_fills_the_field_from_a_selection_or_the_last_query(cx: &mut TestAppContext) {
    let product = TestProduct::start(only(&["@knot/find"]), cx);
    let editor = product.windowed_editor("one two\nthree\n", cx);

    editor.select(4, 7, cx);
    editor.press_unsettled(FIND, cx);
    wait_until(cx, |cx| {
        editor.first_bar(cx).is_some_and(|(_, text)| text == "two")
    });
    editor.press_unsettled("<esc>", cx);
    wait_until(cx, |cx| editor.first_bar(cx).is_none());

    // A multi-line selection falls back to the last query.
    editor.select(0, 10, cx);
    editor.press_unsettled(FIND, cx);
    wait_until(cx, |cx| {
        editor.first_bar(cx).is_some_and(|(_, text)| text == "two")
    });
}

#[gpui::test]
fn the_toggle_keys_switch_case_and_whole_word_in_the_bar(cx: &mut TestAppContext) {
    let product = TestProduct::start(only(&["@knot/find"]), cx);
    let editor = product.windowed_editor("foo foobar Foo\n", cx);
    let (case, word) = if cfg!(target_os = "macos") {
        ("<a-d-c>", "<a-d-w>")
    } else {
        ("<a-c-c>", "<a-c-w>")
    };

    open_with(&editor, "foo", cx);
    wait_for_message(&editor, "1 of 3", cx);
    editor.press_unsettled(case, cx);
    wait_for_message(&editor, "1 of 2", cx);
    editor.press_unsettled(word, cx);
    wait_for_message(&editor, "1 of 1", cx);
    // The keys went to the bar, not the text, and toggling back restores
    // the matches.
    assert_eq!(editor.marked(cx).replace('‸', ""), "foo foobar Foo\n");
    editor.press_unsettled(case, cx);
    editor.press_unsettled(word, cx);
    wait_for_message(&editor, "1 of 3", cx);
}

const REPLACE: &str = if cfg!(target_os = "macos") {
    "<a-d-f>"
} else {
    "<c-h>"
};
const REGEX: &str = if cfg!(target_os = "macos") {
    "<a-d-r>"
} else {
    "<a-c-r>"
};
const REPLACE_ALL: &str = if cfg!(target_os = "macos") {
    "<d-cr>"
} else {
    "<c-cr>"
};

fn replace_message(editor: &TestEditor, cx: &mut TestAppContext) -> Option<String> {
    editor
        .bars(cx)
        .get(1)
        .and_then(|(_, message, _)| message.clone())
}

/// Open Find and Replace, type the query, and move to the replacement field.
fn open_replace(editor: &TestEditor, query: &str, replacement: &str, cx: &mut TestAppContext) {
    editor.press_unsettled(REPLACE, cx);
    wait_until_eq(cx, |cx| editor.bars(cx).len(), 2);
    editor.type_input(query, cx);
    editor.press_unsettled("<tab>", cx);
    editor.type_input(replacement, cx);
}

#[gpui::test]
fn enter_in_the_replace_field_replaces_the_match_and_advances(cx: &mut TestAppContext) {
    let product = TestProduct::start(only(&["@knot/find"]), cx);
    let editor = product.windowed_editor("ab ab ab\n", cx);

    open_replace(&editor, "ab", "x", cx);
    wait_until(cx, |cx| {
        editor
            .bars(cx)
            .first()
            .and_then(|bar| bar.1.clone())
            .as_deref()
            == Some("1 of 3")
    });
    assert_eq!(editor.bars(cx)[1].2, "x");

    editor.press_unsettled("<cr>", cx);
    wait_until_eq(cx, |cx| editor.marked(cx).replace('‸', ""), "x ab ab\n");
    wait_for_message(&editor, "1 of 2", cx);
    assert_eq!(editor.caret(cx), 4);

    // Each replacement is its own undo step.
    editor.press_unsettled("<cr>", cx);
    wait_until_eq(cx, |cx| editor.marked(cx).replace('‸', ""), "x x ab\n");
    editor.run_command("editor.undo", cx);
    assert_eq!(editor.marked(cx).replace('‸', ""), "x ab ab\n");
}

#[gpui::test]
fn replace_all_expands_groups_in_one_undo_step_and_reports_the_count(cx: &mut TestAppContext) {
    let product = TestProduct::start(only(&["@knot/find"]), cx);
    let editor = product.windowed_editor("a=1\nb=22\nnote\n", cx);

    editor.press_unsettled(REPLACE, cx);
    wait_until_eq(cx, |cx| editor.bars(cx).len(), 2);
    editor.press_unsettled(REGEX, cx);
    editor.type_input(r"(\w)=(\d+)", cx);
    wait_for_message(&editor, "1 of 2", cx);
    editor.press_unsettled("<tab>", cx);
    editor.type_input(r"$2:$1", cx);

    editor.press_unsettled(REPLACE_ALL, cx);
    wait_until(cx, |cx| {
        replace_message(&editor, cx).as_deref() == Some("Replaced 2")
    });
    assert_eq!(editor.marked(cx).replace('‸', ""), "1:a\n22:b\nnote\n");

    editor.run_command("editor.undo", cx);
    assert_eq!(editor.marked(cx).replace('‸', ""), "a=1\nb=22\nnote\n");
}

#[gpui::test]
fn replace_all_applies_case_escapes_in_the_replacement(cx: &mut TestAppContext) {
    let product = TestProduct::start(only(&["@knot/find"]), cx);
    let editor = product.windowed_editor("hello world\nfoo\n", cx);

    editor.press_unsettled(REPLACE, cx);
    wait_until_eq(cx, |cx| editor.bars(cx).len(), 2);
    editor.press_unsettled(REGEX, cx);
    editor.type_input(r"(\w)(\w*)", cx);
    wait_for_message(&editor, "1 of 3", cx);
    editor.press_unsettled("<tab>", cx);
    editor.type_input(r"\u$1\U$2", cx);

    editor.press_unsettled(REPLACE_ALL, cx);
    wait_until(cx, |cx| {
        replace_message(&editor, cx).as_deref() == Some("Replaced 3")
    });
    assert_eq!(editor.marked(cx).replace('‸', ""), "HELLO WORLD\nFOO\n");
}

#[gpui::test]
fn an_invalid_pattern_shows_the_parsers_message_and_escape_closes_both_bars(
    cx: &mut TestAppContext,
) {
    let product = TestProduct::start(only(&["@knot/find"]), cx);
    let editor = product.windowed_editor("foo (bar\n", cx);

    editor.press_unsettled(REPLACE, cx);
    wait_until_eq(cx, |cx| editor.bars(cx).len(), 2);
    editor.press_unsettled(REGEX, cx);
    editor.type_input("(bar", cx);
    wait_until(cx, |cx| {
        message(&editor, cx).is_some_and(|message| message.contains("unclosed group"))
    });
    assert!(editor.decorations(cx).is_empty());

    editor.press_unsettled("<tab>", cx);
    editor.press_unsettled("<esc>", cx);
    wait_until(cx, |cx| editor.bars(cx).is_empty());
}

const SCOPE: &str = if cfg!(target_os = "macos") {
    "<a-d-s>"
} else {
    "<a-c-s>"
};
const SCOPE_COLOR: &str = "editor.findScope";

#[gpui::test]
fn a_multi_line_selection_scopes_find_and_replace_all_in_one_undo_step(cx: &mut TestAppContext) {
    let product = TestProduct::start(only(&["@knot/find"]), cx);
    let editor = product.windowed_editor("ab\nab ab\nab\n", cx);

    // Opening with the second and third lines selected scopes the search.
    editor.select(3, 11, cx);
    editor.press_unsettled(REPLACE, cx);
    wait_until_eq(cx, |cx| editor.bars(cx).len(), 2);
    editor.type_input("ab", cx);
    wait_for_message(&editor, "1 of 3", cx);
    let scope = |cx: &mut TestAppContext| {
        editor
            .decorations(cx)
            .into_iter()
            .filter(|(_, _, color)| color == SCOPE_COLOR)
            .map(|(start, end, _)| (start, end))
            .collect::<Vec<_>>()
    };
    // One span per line, as the editor draws them.
    assert_eq!(scope(cx), [(3, 8), (9, 11)]);

    // Replace All reaches only the scope, which grows with the text.
    editor.press_unsettled("<tab>", cx);
    editor.type_input("xyz", cx);
    editor.press_unsettled(REPLACE_ALL, cx);
    wait_until(cx, |cx| {
        replace_message(&editor, cx).as_deref() == Some("Replaced 3")
    });
    assert_eq!(editor.marked(cx).replace('‸', ""), "ab\nxyz xyz\nxyz\n");
    wait_until_eq(cx, |cx| scope(cx), [(3, 10), (11, 14)]);

    // Undo restores the text, and the scope follows it.
    editor.run_command("editor.undo", cx);
    assert_eq!(editor.marked(cx).replace('‸', ""), "ab\nab ab\nab\n");
    wait_until_eq(cx, |cx| scope(cx), [(3, 8), (9, 11)]);

    // The key lifts the limit.
    editor.press_unsettled(SCOPE, cx);
    wait_until(cx, |cx| scope(cx).is_empty());
}
