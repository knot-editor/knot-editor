//! The bundled Vim package driven by real keystrokes through a window.
//!
//! The behavior cases live beside the package in `test/cases/<topic>.jsonc`,
//! in the [case](knot::test_support::cases) format, and each topic runs as its own test
//! through the key router of a window without a native window, native
//! commands, and ordered key delivery. A case starts from `before`, types
//! `keys` in the key notation, and expects `after`: the text with the caret or
//! the selection at its markers, or an object with that `text` and the `mode`
//! the editor is in afterwards, "normal" unless given, or "insert", "replace", "visual",
//! or "visual-line", and the `top` line in view. A `view` lays the editor out to
//! show exactly `lines` lines and scrolls `top` to its first line before the
//! keys. `language` sets the document's language. Keys are pressed without
//! waiting between them, as fast typing arrives, and the run settles once at
//! the end. One window shows every case in turn, each in a fresh workbench
//! over a fresh document, after Vim starts over with an empty clipboard and
//! no registers, marks, or last find. Pointer input and the work a key costs run
//! in a window with a native window.
use std::path::{Path, PathBuf};

use gpui::{TestAppContext, point, px};
use serde::Deserialize;
use serde_json::{Value, json};

use knot::test_support::cases::{Failures, Text, package_files, read_groups, topics, unmark};
use knot::test_support::{
    TestEditor, TestProduct, resolved_tempdir, settle, wait_until, wait_until_eq,
};

const ENABLE: &str = r#"import { settings } from "knot";
await settings.set("vim.enabled", true);
"#;

/// The minimal language fixture for the topics whose cases test
/// syntax-aware behavior: the compiled-in Rust grammar with only the
/// queries and bracket pairs those cases need.
const LANGUAGE_FIXTURE: &str = r#"import { languages, settings } from "knot";
await settings.set("vim.enabled", true);
await languages.register({
  id: "rust",
  name: "Rust",
  grammar: "rust",
  queries: {
    highlights: "(string_literal) @string",
    indents: "[ (block) (declaration_list) ] @indent.begin\n\"}\" @indent.branch",
    folds: "(block) @fold",
    textobjects: String.raw`
(function_item body: (block "{" . (_) @function.inner (_)? @function.inner . "}")) @function.outer
(function_item) @function.outer
(struct_item body: (field_declaration_list "{" . (_) @class.inner (_)? @class.inner . "}")) @class.outer
(parameters "," @parameter.outer . (_) @parameter.inner @parameter.outer)
(parameters . (_) @parameter.inner @parameter.outer . ","? @parameter.outer)
`,
  },
  brackets: [{ open: "{", close: "}" }, { open: "[", close: "]" }, { open: "(", close: ")" }],
});
await languages.register({
  id: "html",
  name: "HTML",
  grammar: "html",
  queries: {
    highlights: "(tag_name) @tag",
    injections: String.raw`
((script_element (raw_text) @injection.content) (#set! injection.language "javascript"))
`,
    textobjects: String.raw`
(element) @tag.outer
(element (start_tag) . (_) @tag.inner (_)? @tag.inner . (end_tag)) @tag.outer
(script_element) @tag.outer
(script_element (start_tag) . (_) @tag.inner . (end_tag)) @tag.outer
`,
  },
});
await languages.register({
  id: "javascript",
  name: "JavaScript",
  grammar: "javascript",
  queries: {
    highlights: "(identifier) @variable",
    textobjects: String.raw`
(function_declaration body: (statement_block "{" . (_) @function.inner (_)? @function.inner . "}")) @function.outer
(function_declaration) @function.outer
`,
  },
});
"#;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    #[serde(default)]
    language: Option<String>,
    before: Text,
    keys: String,
    after: Expected,
    #[serde(default)]
    view: Option<View>,
    /// The folds collapsed before the keys, as first and last lines.
    #[serde(default)]
    folds: Vec<[usize; 2]>,
}

/// What a case expects: the text, or the text with more.
#[derive(Deserialize)]
#[serde(untagged)]
enum Expected {
    Full(Full),
    Text(Text),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Full {
    text: Text,
    #[serde(default = "normal")]
    mode: String,
    #[serde(default)]
    top: Option<usize>,
    /// The folds collapsed afterwards, as first and last lines.
    #[serde(default)]
    folds: Option<Vec<[usize; 2]>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct View {
    lines: usize,
    #[serde(default)]
    top: usize,
}

fn normal() -> String {
    "normal".into()
}

/// The mode from the key context, and in normal mode's context from the
/// status bar, which names the visual modes. The context that marks Escape
/// as having an effect is not a mode.
fn mode(test_editor: &TestEditor, cx: &mut TestAppContext) -> String {
    let contexts = test_editor
        .contexts(cx)
        .into_iter()
        .filter(|context| context != "vim.escapable")
        .collect::<Vec<_>>();
    let mode = match contexts.as_slice() {
        [context] => context.trim_start_matches("vim.").to_owned(),
        other => return format!("{other:?}"),
    };
    let (left, _) = test_editor.status(cx);
    if left.iter().any(|text| text == "-- VISUAL --") {
        "visual".into()
    } else if left.iter().any(|text| text == "-- VISUAL LINE --") {
        "visual-line".into()
    } else {
        mode
    }
}

/// Lay the editor out to show exactly `lines` whole lines, then scroll line
/// `top` to the top.
fn show_lines(test_editor: &TestEditor, lines: usize, top: usize, cx: &mut TestAppContext) {
    test_editor.lay_out(lines, 100, cx);
    test_editor.scroll_rows(-1_000_000_000, cx);
    test_editor.scroll_rows(top as i64, cx);
    assert_eq!(
        top_line(test_editor, cx),
        top,
        "the view starts at line {top}"
    );
}

/// Collapse the folds `folds`, as first and last lines.
fn fold_lines(test_editor: &TestEditor, folds: &[[usize; 2]], cx: &mut TestAppContext) {
    for [first, last] in folds {
        assert!(test_editor.fold(*first, *last, cx), "fold {first}..={last}");
    }
    test_editor.settle(cx);
}

/// The collapsed folds as first and last lines.
fn fold_lines_now(test_editor: &TestEditor, cx: &mut TestAppContext) -> Vec<[usize; 2]> {
    test_editor
        .folds(cx)
        .into_iter()
        .map(|lines| [lines.start, lines.end - 1])
        .collect()
}

/// The first line wholly in view.
fn top_line(test_editor: &TestEditor, cx: &mut TestAppContext) -> usize {
    let (first, _) = test_editor.viewport(cx);
    test_editor.line_of_row(first, cx)
}

/// The line the caret is on.
fn caret_line(test_editor: &TestEditor, cx: &mut TestAppContext) -> usize {
    let caret = test_editor.caret(cx);
    test_editor.line_of(caret, cx)
}

/// Whether the status bar's left side shows `text`.
fn shows(test_editor: &TestEditor, text: &str, cx: &mut TestAppContext) -> bool {
    test_editor.status(cx).0.iter().any(|item| item == text)
}

/// Whether the status bar's right side shows `text`.
fn shows_right(test_editor: &TestEditor, text: &str, cx: &mut TestAppContext) -> bool {
    test_editor.status(cx).1.iter().any(|item| item == text)
}

/// Start the bundled packages with Vim enabled.
fn start(cx: &mut TestAppContext) -> TestProduct {
    TestProduct::start_with_post_init(packages(), Some(ENABLE), cx)
}

/// A Bookmarks that publishes the `bookmarks` contract and serves nothing,
/// and holds no tool window, for tests that count panes.
const INERT_BOOKMARKS: knot_bundled::BundledSource = knot_bundled::BundledSource {
    manifest: r#"{
  "name": "@knot/bookmarks",
  "apiVersion": 1,
  "version": "0.1.0",
  "main": "dist/main.js",
  "contract": "dist/contract.js",
}"#,
    assets: &[],
    sources: &[
        ("dist/main.js", "export {};"),
        (
            "dist/contract.js",
            r#"import { defineContract, s } from "knot/contract";
export const bookmarks = defineContract("bookmarks", {
  get: s.fn(s.json(), s.json()),
});"#,
        ),
    ],
};

/// Start Vim without a Bookmarks tool window, whose pane the pane counts
/// would include.
fn start_without_bookmarks(cx: &mut TestAppContext) -> TestProduct {
    let mut packages = vim_and_requirements();
    packages.retain(|package| !package.manifest.contains("\"name\": \"@knot/bookmarks\""));
    packages.push(INERT_BOOKMARKS);
    TestProduct::start_with_post_init(Box::leak(packages.into_boxed_slice()), Some(ENABLE), cx)
}

/// Start with the minimal language fixture for syntax-aware topics.
fn start_with_language_fixture(cx: &mut TestAppContext) -> TestProduct {
    TestProduct::start_with_post_init(packages(), Some(LANGUAGE_FIXTURE), cx)
}

/// Whether the topic's cases test syntax-aware behavior.
fn needs_language_fixture(topic: &str) -> bool {
    matches!(
        topic,
        "ex" | "folding" | "insert" | "motions" | "objects" | "operators" | "repeat" | "visual"
    )
}

/// Open `text` with the caret at `caret` in a window Vim follows.
fn open(product: &TestProduct, text: &str, caret: usize, cx: &mut TestAppContext) -> TestEditor {
    let test_editor = product.editor(text, None, (caret, caret), cx);
    assert_eq!(mode(&test_editor, cx), "normal", "Vim follows the editor");
    test_editor
}

/// Start over from a fresh start's package state, so no case sees what an
/// earlier one left: an empty clipboard, and no registers, register record,
/// marks, or last find.
fn start_over(test_editor: &TestEditor, cx: &mut TestAppContext) {
    cx.update(|cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string(String::new())));
    test_editor.run_command("vim.reset", cx);
}

/// Run the cases of the topic file `topic`, with the language fixture for
/// the topics whose cases test syntax-aware behavior.
fn run_topic(topic: &str, cx: &mut TestAppContext) {
    let product = if needs_language_fixture(topic) {
        start_with_language_fixture(cx)
    } else {
        start(cx)
    };
    let mut failures = Failures::default();
    let mut count = 0;
    // One window shows every case in turn.
    let mut test_editor: Option<TestEditor> = None;
    for path in package_files(&package("vim"))
        .into_iter()
        .filter(|path| path.file_stem().is_some_and(|stem| stem == topic))
    {
        for group in read_groups(&path, &["cases"]) {
            for case in group.cases::<Case>("cases") {
                count += 1;
                let value = &case.value;
                let (before, selection) = unmark(&value.before.lines());
                let Some(selection) = selection else {
                    panic!("{}: {} marks no caret", case.at, case.name);
                };
                let language = value.language.as_deref();
                match &mut test_editor {
                    Some(test_editor) => test_editor.load(&before, language, selection, cx),
                    None => test_editor = Some(product.editor(&before, language, selection, cx)),
                }
                let test_editor = test_editor.as_ref().unwrap();
                start_over(test_editor, cx);
                if let Some(view) = &value.view {
                    show_lines(test_editor, view.lines, view.top, cx);
                }
                fold_lines(test_editor, &value.folds, cx);
                test_editor.press(&value.keys, cx);
                let (text, expected_mode, expected_top, expected_folds) = match &value.after {
                    Expected::Text(text) => (text, "normal", None, None),
                    Expected::Full(full) => (
                        &full.text,
                        full.mode.as_str(),
                        full.top,
                        full.folds.as_ref(),
                    ),
                };
                let expected = text.lines().join("\n");
                let actual = test_editor.marked(cx);
                let mode = mode(test_editor, cx);
                let top = top_line(test_editor, cx);
                let folds = fold_lines_now(test_editor, cx);
                if actual != expected
                    || mode != expected_mode
                    || expected_top.is_some_and(|line| line != top)
                    || expected_folds.is_some_and(|expected| *expected != folds)
                {
                    let folds = match expected_folds {
                        Some(expected) => {
                            format!("\n  folds: expected {expected:?}, actual {folds:?}")
                        }
                        None => String::new(),
                    };
                    let top = match expected_top {
                        Some(line) => format!("\n  top line: expected {line}, actual {top}"),
                        None => String::new(),
                    };
                    failures.fail(
                        &case,
                        "",
                        format!(
                            "keys {:?}\n  expected ({expected_mode}):\n{expected}\n  actual ({mode}):\n{actual}{top}{folds}",
                            value.keys
                        ),
                    );
                }
            }
        }
    }
    if std::env::var("KNOT_CASES").is_err() {
        assert!(count > 0, "no Vim cases in {topic}");
    }
    failures.assert_none();
}

topics!(
    package("vim"),
    run_topic;
    ex, folding, insert, macros, marks, motions, objects, operators, registers, repeat, scrolling, search, substitute, visual
);

#[gpui::test]
fn ga_shows_the_code_of_the_character_under_the_caret(cx: &mut TestAppContext) {
    let product = start(cx);
    let test_editor = open(&product, "aé\n", 0, cx);
    test_editor.press("ga", cx);
    assert!(
        shows(&test_editor, "<a> 97, Hex 61, Oct 141", cx),
        "{:?}",
        test_editor.status(cx).0
    );
    test_editor.press("lga", cx);
    assert!(
        shows(&test_editor, "<é> 233, Hex 00e9, Oct 351", cx),
        "{:?}",
        test_editor.status(cx).0
    );
}

#[gpui::test]
fn the_mode_shows_in_the_status_bar_and_the_caret(cx: &mut TestAppContext) {
    let product = start(cx);
    let test_editor = open(&product, "one two", 0, cx);
    assert_eq!(test_editor.caret_shape(cx), "block");

    test_editor.press("2g", cx);
    assert!(
        shows_right(&test_editor, "2g", cx),
        "pending keys show while typed: {:?}",
        test_editor.status(cx).1
    );

    test_editor.press("<esc>i", cx);
    assert!(shows(&test_editor, "-- INSERT --", cx));
    assert!(!shows_right(&test_editor, "2g", cx));
    assert_eq!(test_editor.caret_shape(cx), "bar");

    test_editor.press("<esc>", cx);
    assert!(!shows(&test_editor, "-- INSERT --", cx));
    assert_eq!(test_editor.caret_shape(cx), "block");
}

#[gpui::test]
fn j_moves_by_buffer_line_and_gj_by_row_under_soft_wrap(cx: &mut TestAppContext) {
    let product = start(cx);
    let long = "word ".repeat(400);
    let test_editor = open(&product, &format!("{long}\nnext"), 0, cx);
    test_editor.set_setting("editor.softWrap", true.into(), cx);
    test_editor.lay_out(20, 100, cx);

    test_editor.press("gj", cx);
    let row = test_editor.caret(cx);
    assert!(
        row > 0 && row < long.len(),
        "gj stays on the wrapped line: {row}"
    );
    test_editor.press("ggj", cx);
    assert_eq!(test_editor.caret(cx), long.len() + 1);
}

#[gpui::test]
fn screen_motions_and_scrolls_count_rows_under_soft_wrap(cx: &mut TestAppContext) {
    let product = start(cx);
    let long = "word ".repeat(60);
    let lines = [
        "alpha", &long, &long, "beta", &long, "gamma", &long, "delta", "end",
    ];
    let test_editor = open(&product, &lines.join("\n"), 0, cx);
    test_editor.set_setting("editor.softWrap", true.into(), cx);
    test_editor.lay_out(8, 100, cx);
    assert_eq!(test_editor.viewport(cx), (0, 8));
    let bottom = test_editor.line_of_row(7, cx);
    assert!(
        bottom < lines.len() - 1,
        "the viewport ends inside the text"
    );
    assert!(
        bottom - test_editor.line_of_row(0, cx) < 7,
        "wrapped lines take several rows"
    );

    test_editor.press("L", cx);
    assert_eq!(
        caret_line(&test_editor, cx),
        bottom,
        "L goes to the last row's line"
    );
    test_editor.press("2H", cx);
    assert_eq!(
        caret_line(&test_editor, cx),
        test_editor.line_of_row(1, cx),
        "2H goes to the second row's line"
    );
    test_editor.press("M", cx);
    assert_eq!(
        caret_line(&test_editor, cx),
        test_editor.line_of_row(3, cx),
        "M goes to the middle row's line"
    );

    // A half-page scroll moves the view by half its rows, so the caret
    // moves the same number of rows.
    test_editor.press("gg<c-d>", cx);
    assert_eq!(
        test_editor.viewport(cx).0,
        4,
        "ctrl-d scrolls half of the 8 rows"
    );
    assert_eq!(caret_line(&test_editor, cx), test_editor.line_of_row(4, cx));
    test_editor.press("<c-u>", cx);
    assert_eq!(test_editor.viewport(cx).0, 0);

    // zz centers the caret's row even though it is on screen.
    test_editor.press("5G", cx);
    let row = test_editor.row_of(4, 0, cx).unwrap();
    assert!(row >= 6, "line 5 starts below the first screenful: {row}");
    test_editor.press("zz", cx);
    // The caret's row is centered, leaving half a row cut off at each end.
    assert_eq!(test_editor.viewport(cx), (row - 3, 7));
}

#[gpui::test]
fn scrolls_move_through_the_rows_of_one_wrapped_line(cx: &mut TestAppContext) {
    let product = start(cx);
    let long = "word ".repeat(400);
    let test_editor = open(&product, &format!("{long}\nend"), 0, cx);
    test_editor.set_setting("editor.softWrap", true.into(), cx);
    test_editor.lay_out(8, 100, cx);
    // The row the caret shows on, and the view's first row.
    let rows = |cx: &mut TestAppContext| {
        let caret = test_editor.caret(cx);
        (
            test_editor.row_of(0, caret, cx).unwrap(),
            test_editor.viewport(cx).0,
        )
    };
    assert_eq!(rows(cx), (0, 0));

    // Half a view of 8 rows, though the whole view is one line.
    test_editor.press("<c-d>", cx);
    assert_eq!(rows(cx), (4, 4));
    test_editor.press("<c-d>", cx);
    assert_eq!(rows(cx), (8, 8));
    test_editor.press("<c-u>", cx);
    assert_eq!(rows(cx), (4, 4));

    // A page keeps two rows; the caret moves only to stay on screen.
    test_editor.press("<c-f>", cx);
    assert_eq!(rows(cx), (10, 10));
    test_editor.press("<c-b>", cx);
    assert_eq!(rows(cx), (10, 4));
    test_editor.press("<c-u>", cx);
    assert_eq!(rows(cx), (6, 0));

    // A line scroll moves the caret only when it would leave the view.
    test_editor.press("<c-e>", cx);
    assert_eq!(rows(cx), (6, 1));
    test_editor.press("6<c-e>", cx);
    assert_eq!(rows(cx), (7, 7));
    test_editor.press("<c-y>", cx);
    assert_eq!(rows(cx), (7, 6));
}

#[gpui::test]
fn vim_follows_the_setting_and_a_language_scoped_value(cx: &mut TestAppContext) {
    let product = TestProduct::start_with_post_init(
        packages(),
        Some(
            r#"import { languages, settings } from "knot";
await settings.set("vim.enabled", true);
await settings.set("vim.enabled", false, { language: "markdown" });
await languages.register({
  id: "markdown", name: "Markdown", grammar: "markdown", queries: { highlights: "" },
});
"#,
        ),
        cx,
    );
    let test_editor = open(&product, "# notes", 0, cx);
    test_editor.press("i", cx);
    assert_eq!(mode(&test_editor, cx), "insert");

    // A language Vim is off for leaves native editing, in insert mode or not.
    test_editor.set_language("markdown", cx);
    assert!(test_editor.contexts(cx).is_empty());
    assert_eq!(test_editor.caret_shape(cx), "bar");
    test_editor.press("x", cx);
    assert_eq!(test_editor.marked(cx), "x‸# notes");

    test_editor.set_language("plaintext", cx);
    assert_eq!(test_editor.contexts(cx), ["vim.normal"]);
}

/// Vim with the Markdown package, whose paste provider links a URL.
fn packages_with_markdown() -> &'static [knot_bundled::BundledSource] {
    let mut packages = vim_and_requirements();
    packages.extend(knot_ext_languages::PACKAGES.iter().filter(|package| {
        package
            .manifest
            .contains("\"name\": \"@knot/language-markdown\"")
    }));
    Box::leak(packages.into_boxed_slice())
}

#[gpui::test]
fn a_visual_put_of_a_url_over_selected_markdown_text_makes_a_link(cx: &mut TestAppContext) {
    const URL: &str = "https://example.com/a";
    let product = TestProduct::start_with_post_init(packages_with_markdown(), Some(ENABLE), cx);
    let put = |keys: &str, cx: &mut TestAppContext| {
        let text = format!("word {URL}");
        let test_editor = product.editor(&text, Some("markdown"), (0, 0), cx);
        start_over(&test_editor, cx);
        test_editor.press(keys, cx);
        test_editor.marked(cx)
    };
    // From the clipboard, then from a named register.
    assert_eq!(put("wyiW0viwp", cx), format!("[word]({URL}‸) {URL}"));
    assert_eq!(put("w\"ayiW0viw\"ap", cx), format!("[word]({URL}‸) {URL}"));
    // The replaced word is what the unnamed register holds now.
    assert_eq!(put("wyiW0viwp$p", cx), format!("[word]({URL}) {URL}wor‸d"));
}

#[gpui::test]
fn tag_objects_read_the_bundled_html_language(cx: &mut TestAppContext) {
    let mut packages = vim_and_requirements();
    packages.extend(knot_ext_languages::PACKAGES.iter().filter(|package| {
        package
            .manifest
            .contains("\"name\": \"@knot/language-html\"")
            || package
                .manifest
                .contains("\"name\": \"@knot/language-typescript\"")
    }));
    let packages: &'static [knot_bundled::BundledSource] = Box::leak(packages.into_boxed_slice());
    let product = TestProduct::start_with_post_init(packages, Some(ENABLE), cx);
    let run = |before: &str, keys: &str, cx: &mut TestAppContext| {
        let (text, selection) = unmark(&[before.to_owned()]);
        let test_editor = product.editor(&text, Some("html"), selection.unwrap(), cx);
        start_over(&test_editor, cx);
        test_editor.press(keys, cx);
        test_editor.marked(cx)
    };
    assert_eq!(
        run("<ul><li class=\"a\">x‸y</li><li>z</li></ul>", "dit", cx),
        "<ul><li class=\"a\">‸</li><li>z</li></ul>"
    );
    assert_eq!(
        run("<ul><li class=\"a\">x‸y</li><li>z</li></ul>", "vatd", cx),
        "<ul>‸<li>z</li></ul>"
    );
    assert_eq!(run("<p>a<br‸></p>", "dat", cx), "<p>a‸</p>");
    // The script's JavaScript has no tag objects, so its element answers.
    assert_eq!(run("<script>let x‸ = 1;</script>", "dat", cx), "‸");
}

/// Restart the Vim package and wait until it follows the editor again.
fn restart_vim(product: &TestProduct, test_editor: &TestEditor, cx: &mut TestAppContext) {
    product.restart_package("@knot/vim", cx);
    test_editor.settle(cx);
    assert_eq!(test_editor.contexts(cx), ["vim.normal"]);
}

#[gpui::test]
fn registers_persist_across_a_package_restart(cx: &mut TestAppContext) {
    let product = start(cx);
    let test_editor = open(&product, "one\ntwo", 0, cx);
    test_editor.press("\"ayy\"byw", cx);

    restart_vim(&product, &test_editor, cx);

    // Linewise text stays linewise, and characterwise text characterwise.
    test_editor.press("j\"ap\"bP", cx);
    assert_eq!(test_editor.marked(cx), "one\ntwo\non‸eone");
}

#[gpui::test]
fn macros_persist_across_a_package_restart(cx: &mut TestAppContext) {
    let product = start(cx);
    let test_editor = open(&product, "abcdefgh", 0, cx);
    test_editor.press("qaxxqqbxq", cx);

    restart_vim(&product, &test_editor, cx);

    test_editor.press("@a@b", cx);
    assert_eq!(test_editor.marked(cx), "‸gh");
    // The register's text shows what the macro typed.
    test_editor.press("\"ap", cx);
    assert_eq!(test_editor.marked(cx), "gx‸xh");
}

#[gpui::test]
fn the_mode_shows_the_macro_being_recorded(cx: &mut TestAppContext) {
    let product = start(cx);
    let test_editor = open(&product, "abc", 0, cx);
    let recording = |cx: &mut TestAppContext| {
        test_editor
            .status(cx)
            .0
            .iter()
            .any(|item| item.contains("recording"))
    };
    assert!(!recording(cx));

    test_editor.press("qa", cx);
    assert!(shows(&test_editor, "recording @a", cx));
    test_editor.press("i", cx);
    assert!(shows(&test_editor, "-- INSERT --recording @a", cx));
    test_editor.press("<esc>q", cx);
    assert!(!recording(cx));
}

/// A step that moves focus to another editor ends the macro there, so it
/// never edits the other buffer.
#[gpui::test]
fn a_macro_stops_when_a_step_moves_focus_to_another_pane(cx: &mut TestAppContext) {
    let product = start_without_bookmarks(cx);
    let test_editor = open(&product, "abcdef", 0, cx);
    // With one pane, `ctrl-w w` leaves focus where it is.
    test_editor.press("qax<c-w>wxq", cx);
    assert_eq!(test_editor.marked(cx), "‸cdef");

    test_editor.press("<c-w>v", cx);
    assert_eq!(test_editor.pane_count(cx), 2);
    assert_eq!(test_editor.focused_pane(cx), 1);
    // The first `x` runs in the new pane; `ctrl-w w` then moves focus away
    // and the second `x` does not run.
    test_editor.press("@a", cx);
    assert_eq!(test_editor.focused_pane(cx), 0);
    assert_eq!(test_editor.marked(cx).replace('‸', ""), "def");
}

#[gpui::test]
fn the_last_search_and_the_prompt_histories_persist_across_a_package_restart(
    cx: &mut TestAppContext,
) {
    let product = start(cx);
    let test_editor = open(&product, "a foo b bar c foo", 0, cx);
    test_editor.press("/bar<cr>:2<cr>gg", cx);

    restart_vim(&product, &test_editor, cx);

    // `n` searches for the last pattern, and `/` lists the earlier ones.
    test_editor.press("n", cx);
    assert_eq!(test_editor.marked(cx), "a foo b ‸bar c foo");
    test_editor.press("gg/<tab><cr>", cx);
    assert_eq!(test_editor.marked(cx), "a foo b ‸bar c foo");
}

#[gpui::test]
fn substitution_reads_the_rust_syntax_when_the_setting_says_so(cx: &mut TestAppContext) {
    let product = start(cx);
    let test_editor = open(&product, "ab ab", 0, cx);
    test_editor.set_setting("vim.regex", "rust".into(), cx);
    test_editor.press(r":s/(a)(b)/$2${1}x/<cr>", cx);
    assert_eq!(test_editor.marked(cx), "‸bax ab");
    // The Vim syntax would read the parentheses as literal text.
    test_editor.press(r":s/(a)/z/<cr>", cx);
    assert_eq!(test_editor.marked(cx), "‸bzx ab");
}

#[gpui::test]
fn substitution_reports_above_two_and_counts_with_the_n_flag(cx: &mut TestAppContext) {
    let product = start(cx);
    let test_editor = open(&product, "a a\na\nb", 0, cx);
    test_editor.press(":%s/a/x/n<cr>", cx);
    assert!(shows(&test_editor, "2 matches on 2 lines", cx));
    assert_eq!(test_editor.marked(cx), "‸a a\na\nb");
    test_editor.press(":%s/a/x/g<cr>", cx);
    assert!(shows(&test_editor, "3 substitutions on 2 lines", cx));
    test_editor.press(":%s/b/y/<cr>", cx);
    assert!(!shows(&test_editor, "3 substitutions on 2 lines", cx));
    test_editor.press(":%s/q/y/<cr>", cx);
    assert!(shows(&test_editor, "E486: Pattern not found: q", cx));
}

/// The byte ranges the editor paints as search matches, in order.
fn search_matches(test_editor: &TestEditor, cx: &mut TestAppContext) -> Vec<(usize, usize)> {
    let mut ranges: Vec<_> = test_editor
        .decorations(cx)
        .into_iter()
        .filter(|(_, _, key)| key == "editor.findMatch" || key == "editor.findMatchCurrent")
        .map(|(start, end, _)| (start, end))
        .collect();
    ranges.sort();
    ranges
}

#[gpui::test]
fn a_search_highlights_every_match_until_noh_and_through_edits(cx: &mut TestAppContext) {
    let product = start(cx);
    let test_editor = product.windowed_editor("foo bar\nfoo\nbaz foo", cx);
    assert!(search_matches(&test_editor, cx).is_empty());

    test_editor.press("/foo<cr>", cx);
    assert_eq!(
        search_matches(&test_editor, cx),
        [(0, 3), (8, 11), (16, 19)]
    );

    // An edit keeps them current.
    test_editor.press("ggOfoo<esc>", cx);
    assert_eq!(
        search_matches(&test_editor, cx),
        [(0, 3), (4, 7), (12, 15), (20, 23)]
    );

    // Another editor of the buffer shows them too.
    let other = test_editor.split(cx);
    assert_eq!(search_matches(&other, cx).len(), 4);

    test_editor.press(":noh<cr>", cx);
    assert!(search_matches(&test_editor, cx).is_empty());
    assert!(search_matches(&other, cx).is_empty());
    // An edit does not bring them back.
    test_editor.press("ix<esc>", cx);
    assert!(search_matches(&test_editor, cx).is_empty());

    // The next search step shows them again.
    test_editor.press("n", cx);
    assert_eq!(search_matches(&test_editor, cx).len(), 4);
}

#[gpui::test]
fn an_incremental_search_previews_the_match_and_escape_restores_the_view(cx: &mut TestAppContext) {
    let product = start(cx);
    let test_editor = open(&product, "one foo\ntwo\nthree foo", 0, cx);

    test_editor.press_unsettled("/fo", cx);
    wait_until(cx, |cx| {
        search_matches(&test_editor, cx) == [(4, 6), (18, 20)] && test_editor.caret(cx) == 4
    });
    // Another letter narrows the matches, and a pattern the engine rejects
    // shows none.
    test_editor.press_unsettled("o", cx);
    wait_until(cx, |cx| {
        search_matches(&test_editor, cx) == [(4, 7), (18, 21)]
    });
    test_editor.press_unsettled("<bs><bs><bs>\\(", cx);
    wait_until(cx, |cx| search_matches(&test_editor, cx).is_empty());

    test_editor.press("<esc>", cx);
    assert!(search_matches(&test_editor, cx).is_empty());
    assert_eq!(test_editor.caret(cx), 0, "escape returns to where it began");

    test_editor.press_unsettled("/fo<cr>", cx);
    test_editor.settle(cx);
    assert_eq!(test_editor.caret(cx), 4);
    assert_eq!(search_matches(&test_editor, cx), [(4, 6), (18, 20)]);
}

#[gpui::test]
fn the_clipboard_pastes_linewise_only_while_it_holds_the_yanked_line(cx: &mut TestAppContext) {
    let product = start(cx);
    let test_editor = open(&product, "one", 0, cx);
    test_editor.press("yy", cx);
    assert_eq!(
        cx.read(|cx| cx.read_from_clipboard().unwrap().text().unwrap()),
        "one\n"
    );
    test_editor.press("p", cx);
    assert_eq!(test_editor.marked(cx), "one\n‸one");

    // Text copied elsewhere pastes characterwise, even with a line break.
    cx.update(|cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string("x\n".into())));
    test_editor.press("p", cx);
    assert_eq!(test_editor.marked(cx), "one\no‸x\nne");
}

#[gpui::test]
fn keys_typed_past_the_key_hold_wait_for_the_key_still_running(cx: &mut TestAppContext) {
    let product = start(cx);
    let test_editor = open(&product, "abcdef", 0, cx);
    cx.update(|cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string("z".into())));
    // `x` waits on its clipboard write past the hold, then `p` pastes what
    // it deleted, not what the clipboard held before.
    let held_past_the_hold = |first: &str, next: &str, cx: &mut TestAppContext| {
        product.hold_requests("writeClipboardText", cx);
        test_editor.press_unsettled(first, cx);
        product.wait_for_held_requests(1, cx);
        test_editor.outlast_key_hold(cx);
        test_editor.press_unsettled(next, cx);
        // The next key ran as far as it could before the write lands, so
        // only taking turns keeps it from running first.
        settle(cx);
        product.release_held_requests(cx);
    };
    held_past_the_hold("x", "p", cx);
    test_editor.settle(cx);
    assert_eq!(test_editor.marked(cx), "b‸acdef");

    // `.` repeats the change that was still running.
    held_past_the_hold("x", ".", cx);
    test_editor.settle(cx);
    assert_eq!(test_editor.marked(cx), "b‸def");

    // So does a macro replaying `x`.
    test_editor.press("qaxq", cx);
    held_past_the_hold("@a", "p", cx);
    test_editor.settle(cx);
    assert_eq!(test_editor.marked(cx), "bf‸e");

    // A prompt opened meanwhile runs on what the key left.
    held_past_the_hold("x", ":", cx);
    test_editor.press("s/f/F/<cr>", cx);
    assert_eq!(test_editor.marked(cx), "‸bF");
}

#[gpui::test]
fn a_replayed_command_that_types_vim_keys_runs_them(cx: &mut TestAppContext) {
    let product = TestProduct::start_with_post_init(
        packages(),
        Some(
            r#"import { commands, keymaps, settings } from "knot";
await settings.set("vim.enabled", true);
await commands.register("try.delete-two", async () => {
  for (let n = 0; n < 2; n++) await commands.invoke("vim.key", { key: "x" });
});
keymaps.bind("ctrl-t", "try.delete-two", { view: "editor", context: "vim.normal" });
"#,
        ),
        cx,
    );
    let test_editor = open(&product, "abcdefgh", 0, cx);
    test_editor.press("qa<c-t>q", cx);
    assert_eq!(test_editor.marked(cx), "‸cdefgh");
    // The macro runs the command, whose keys run inside it.
    test_editor.press("@a", cx);
    assert_eq!(test_editor.marked(cx), "‸efgh");
    test_editor.press("x", cx);
    assert_eq!(test_editor.marked(cx), "‸fgh");
}

#[gpui::test]
fn a_mouse_drag_enters_visual_mode_and_a_click_leaves_it(cx: &mut TestAppContext) {
    let product = start(cx);
    let test_editor = product.windowed_editor("one\ntwo\nthree", cx);
    assert_eq!(mode(&test_editor, cx), "normal", "Vim follows the editor");
    let (bounds, text_bounds) = test_editor.bounds(cx);
    let start = point(text_bounds.origin.x + px(1.), text_bounds.origin.y + px(5.));
    let outside = point(
        bounds.origin.x + bounds.size.width + px(20.),
        bounds.origin.y + bounds.size.height + px(20.),
    );

    test_editor.drag(start, outside, cx);
    assert_eq!(mode(&test_editor, cx), "visual");
    assert!(shows(&test_editor, "-- VISUAL --", cx));
    assert_eq!(test_editor.marked(cx), "‸one\ntwo\nthree‸");

    // A click leaves visual mode with the caret where it landed.
    test_editor.drag(start, start, cx);
    assert_eq!(mode(&test_editor, cx), "normal");
    assert!(!shows(&test_editor, "-- VISUAL --", cx));
    assert_eq!(test_editor.marked(cx), "‸one\ntwo\nthree");

    // The dragged selection is what an operator takes.
    test_editor.drag(start, outside, cx);
    assert_eq!(mode(&test_editor, cx), "visual");
    test_editor.press("d", cx);
    assert_eq!(test_editor.marked(cx), "‸");
    assert_eq!(mode(&test_editor, cx), "normal");
}

/// Two files of two lines each, served from `mem://product/dir/`.
fn marked_files(product: &TestProduct, cx: &mut TestAppContext) -> knot::test_support::ServedFiles {
    product.serve_files(
        "mem://product/dir",
        &[("a.txt", "one\ntwo"), ("b.txt", "red\ngreen")],
        cx,
    )
}

#[gpui::test]
fn a_global_mark_jumps_to_another_file_open_or_closed_and_moves_elsewhere(cx: &mut TestAppContext) {
    let product = start(cx);
    let files = marked_files(&product, cx);
    let test_editor = product.open_file(&files, "mem://product/dir/a.txt", cx);
    test_editor.press("jmA", cx);
    test_editor.press(":e b.txt<cr>", cx);
    assert_eq!(test_editor.active_title(cx), "b.txt");

    test_editor.press("'A", cx);
    assert_eq!(test_editor.active_title(cx), "a.txt", "an open file");
    assert_eq!(test_editor.active_marked(cx), "one\n‸two");

    // ctrl-o crosses back to the file the jump left, and ctrl-i forward.
    test_editor.press("<c-o>", cx);
    assert_eq!(test_editor.active_title(cx), "b.txt");
    test_editor.press("<c-i>", cx);
    assert_eq!(test_editor.active_title(cx), "a.txt");
    assert_eq!(test_editor.active_marked(cx), "one\n‸two");

    // A closed file opens at its line.
    test_editor.press("gg:bd<cr>:e b.txt<cr>`A", cx);
    assert_eq!(test_editor.active_title(cx), "a.txt", "a closed file");
    assert_eq!(test_editor.active_marked(cx), "one\n‸two");

    // The mark is one: setting it in another file moves it.
    test_editor.press(":e b.txt<cr>jmA:e a.txt<cr>'A", cx);
    assert_eq!(test_editor.active_title(cx), "b.txt");
    assert_eq!(test_editor.active_marked(cx), "red\n‸green");
}

#[gpui::test]
fn lowercase_marks_belong_to_their_file_and_survive_a_package_reload(cx: &mut TestAppContext) {
    let product = start(cx);
    let files = marked_files(&product, cx);
    let test_editor = product.open_file(&files, "mem://product/dir/a.txt", cx);
    test_editor.press("jma:e b.txt<cr>", cx);
    test_editor.press("ma", cx);
    test_editor.press("gg`a", cx);
    assert_eq!(
        test_editor.active_marked(cx),
        "‸red\ngreen",
        "b.txt has its own a"
    );
    test_editor.press(":e a.txt<cr>", cx);
    test_editor.press("gg'a", cx);
    assert_eq!(test_editor.active_marked(cx), "one\n‸two");

    // The Bookmarks tool window lists both.
    let window = test_editor.window(cx);
    window.click_tool_button("builtin.bookmarks", cx);
    let tree = window.tree("builtin.bookmarks", cx);
    window.focus_document(cx);
    knot::test_support::wait_until(cx, |cx| {
        tree.labels(cx)
            == [
                "Current file",
                "2 · two",
                "Other bookmarks",
                "b.txt",
                "1 · red",
            ]
    });
    test_editor.press(":e b.txt<cr>", cx);
    knot::test_support::wait_until(cx, |cx| {
        tree.labels(cx)
            == [
                "Current file",
                "1 · red",
                "Other bookmarks",
                "a.txt",
                "2 · two",
            ]
    });
    test_editor.press(":e a.txt<cr>", cx);

    product.restart_package("@knot/bookmarks", cx);
    test_editor.press("gg'a", cx);
    assert_eq!(test_editor.active_marked(cx), "one\n‸two", "after a reload");
    test_editor.press("ggd'a", cx);
    assert_eq!(test_editor.active_text(cx), "");
}

#[gpui::test]
fn delmarks_removes_the_bookmarks_of_its_marks(cx: &mut TestAppContext) {
    let product = start(cx);
    let files = marked_files(&product, cx);
    let test_editor = product.open_file(&files, "mem://product/dir/a.txt", cx);
    test_editor.press("jma:e b.txt<cr>", cx);
    wait_until_eq(cx, |cx| test_editor.active_title(cx), "b.txt");
    test_editor.press("mamAjmc", cx);

    // Only the marks of the current file and the global ones are deleted.
    test_editor.press(":delm a A c<cr>", cx);
    test_editor.press("G`a", cx);
    assert_eq!(test_editor.active_marked(cx), "red\n‸green", "a is gone");
    test_editor.press("gg`c", cx);
    assert_eq!(test_editor.active_marked(cx), "‸red\ngreen", "c is gone");
    test_editor.press("G'A", cx);
    assert_eq!(test_editor.active_title(cx), "b.txt", "A is gone");
    assert_eq!(test_editor.active_marked(cx), "red\n‸green");
    test_editor.press(":e a.txt<cr>gg'a", cx);
    assert_eq!(
        test_editor.active_marked(cx),
        "one\n‸two",
        "a.txt keeps its a"
    );
}

#[gpui::test]
fn marks_lists_the_marks_and_a_row_jumps_to_its_mark(cx: &mut TestAppContext) {
    let product = start(cx);
    let files = marked_files(&product, cx);
    let test_editor = product.open_file(&files, "mem://product/dir/a.txt", cx);
    test_editor.press("jmajmA:e b.txt<cr>", cx);
    wait_until_eq(cx, |cx| test_editor.active_title(cx), "b.txt");
    test_editor.press("jmb", cx);

    let window = test_editor.window(cx);
    test_editor.press(":marks<cr>", cx);
    assert_eq!(window.composite_titles(cx), ["Marks"]);
    assert_eq!(
        window.composite_editors(cx)[0].text,
        "mark line  col file/text\n b      2    0 green\n A      2    0 mem://product/dir/a.txt\n"
    );
    test_editor.press("jj<cr>", cx);
    assert_eq!(test_editor.active_title(cx), "a.txt");
    assert_eq!(test_editor.active_marked(cx), "one\n‸two");

    test_editor.press(":e b.txt<cr>:marks b<cr>", cx);
    assert_eq!(
        window.composite_titles(cx),
        ["Marks"],
        "the tab is replaced"
    );
    assert!(window.composite_editors(cx)[0].text.ends_with("green\n"));

    // Vim's own marks are listed too.
    test_editor.press(":bd<cr>ggvl<esc>:marks<cr>", cx);
    let listing = window.composite_editors(cx)[0].text.clone();
    assert!(
        listing.contains(" <      1    0 red\n >      1    1 red\n"),
        "{listing}"
    );
}

/// Points git at no global or system config and a fixed identity, for this
/// process and the extension's git, which inherits it.
fn isolate_git() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let environment = [
            ("GIT_CONFIG_GLOBAL", "/dev/null"),
            ("GIT_CONFIG_NOSYSTEM", "1"),
            ("GIT_AUTHOR_NAME", "T"),
            ("GIT_AUTHOR_EMAIL", "t@example.com"),
            ("GIT_COMMITTER_NAME", "T"),
            ("GIT_COMMITTER_EMAIL", "t@example.com"),
            ("GIT_OPTIONAL_LOCKS", "0"),
            ("GIT_CONFIG_COUNT", "1"),
            ("GIT_CONFIG_KEY_0", "commit.gpgsign"),
            ("GIT_CONFIG_VALUE_0", "false"),
        ];
        for (name, value) in environment {
            // SAFETY: this runs once, before the process starts any git.
            unsafe { std::env::set_var(name, value) };
        }
    });
}

fn git(directory: &Path, args: &[&str]) {
    isolate_git();
    let output = std::process::Command::new("git")
        .args(args)
        .current_dir(directory)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// A repository whose `a.txt` differs from its commit in line 1, shown as a
/// diff in a window where Vim follows `post_init`'s settings.
fn show_diff(
    post_init: &str,
    cx: &mut TestAppContext,
) -> (
    TestProduct,
    knot::test_support::TestWindow,
    tempfile::TempDir,
) {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    git(root, &["init", "-q", "-b", "main"]);
    std::fs::write(root.join("a.txt"), "one\ntwo\nthree\n").unwrap();
    git(root, &["add", "."]);
    git(root, &["commit", "-q", "-m", "base"]);
    std::fs::write(root.join("a.txt"), "one\nTWO\nthree\n").unwrap();

    let mut packages = vim_and_requirements();
    packages.extend(knot_ext_vcs::PACKAGES);
    let packages: &'static [knot_bundled::BundledSource] = Box::leak(packages.into_boxed_slice());
    let product = TestProduct::launch_with_post_init(packages, post_init, cx);
    let window = product.active_window(cx);
    window.set_roots(&[url::Url::from_file_path(root).unwrap().as_str()], cx);
    window.open_path(&root.join("a.txt"), cx);
    wait_until(cx, |cx| !window.gutter_bars(0, cx).is_empty());
    window.focus_document(cx);
    window.run_command("vcs.showChanges", cx);
    wait_until(cx, |cx| !window.composite_titles(cx).is_empty());
    (product, window, directory)
}

/// Press `keys` one at a time in an editor of the diff, and wait for it to show
/// `expected`, the text with the caret marked.
fn diff_keys(
    window: &knot::test_support::TestWindow,
    index: usize,
    keys: &str,
    expected: &str,
    cx: &mut TestAppContext,
) {
    window.press_each(keys, cx);
    let shown = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        wait_until_eq(cx, |cx| window.composite_marked(index, cx), expected)
    }));
    assert!(
        shown.is_ok(),
        "after {keys}: expected {expected:?}, have {:?}",
        window.composite_marked(index, cx)
    );
}

/// Vim follows each editor of a diff, a document or a snapshot, and keeps
/// each one's marks while the other has focus.
#[gpui::test]
fn vim_follows_both_sides_of_a_diff_and_keeps_each_sides_marks(cx: &mut TestAppContext) {
    let (_product, window, _directory) = show_diff(ENABLE, cx);

    // The snapshot side has no document, and Vim follows it all the same.
    window.focus_composite_editor(0, cx);
    diff_keys(&window, 0, "j l m a", "one\nt‸wo\nthree\n", cx);
    diff_keys(&window, 0, "g g", "‸one\ntwo\nthree\n", cx);
    // The modified side is a document, and takes the edit.
    window.focus_composite_editor(1, cx);
    diff_keys(&window, 1, "j x", "one\n‸WO\nthree\n", cx);
    diff_keys(&window, 1, "m a j", "one\nWO\n‸three\n", cx);
    diff_keys(&window, 1, "` a", "one\n‸WO\nthree\n", cx);

    // Each side keeps its own mark and its own caret.
    window.focus_composite_editor(0, cx);
    diff_keys(&window, 0, "` a", "one\nt‸wo\nthree\n", cx);
}

/// `do` obtains the hunk from the other side; `dp` puts it there.
#[gpui::test]
fn vim_dp_and_do_move_a_hunk_between_the_sides_of_a_diff(cx: &mut TestAppContext) {
    let (_product, window, _directory) = show_diff(ENABLE, cx);
    let modified = |cx: &mut TestAppContext| window.composite_editors(cx)[1].text.clone();
    // `do` on the document side obtains the snapshot's lines.
    window.focus_composite_editor(1, cx);
    window.press_each("j d o", cx);
    wait_until_eq(cx, |cx| modified(cx), "one\ntwo\nthree\n".to_owned());
}

#[gpui::test]
fn vim_dp_puts_the_snapshot_hunk_into_the_document(cx: &mut TestAppContext) {
    let (_product, window, _directory) = show_diff(ENABLE, cx);
    let modified = |cx: &mut TestAppContext| window.composite_editors(cx)[1].text.clone();
    window.focus_composite_editor(0, cx);
    window.press_each("j d p", cx);
    wait_until_eq(cx, |cx| modified(cx), "one\ntwo\nthree\n".to_owned());
}

/// Vim refuses every change in a snapshot side with `'modifiable'`'s error
/// and never enters insert mode there, while the document side takes them.
#[gpui::test]
fn vim_refuses_changes_in_a_read_only_diff_side(cx: &mut TestAppContext) {
    let (_product, window, _directory) = show_diff(ENABLE, cx);
    let refused = "E21: Cannot make changes, 'modifiable' is off";
    let shows_refusal = |window: &knot::test_support::TestWindow,
                         cx: &mut TestAppContext|
     -> bool { window.status_bar(cx).0.iter().any(|item| item == refused) };

    window.focus_composite_editor(0, cx);
    let unchanged = "one\ntwo\nthree\n";
    for (keys, caret) in [
        ("x", "‸one\ntwo\nthree\n"),
        ("d d", "‸one\ntwo\nthree\n"),
        ("i", "‸one\ntwo\nthree\n"),
        ("o", "‸one\ntwo\nthree\n"),
        ("c w", "‸one\ntwo\nthree\n"),
        ("y y p", "‸one\ntwo\nthree\n"),
    ] {
        diff_keys(&window, 0, keys, caret, cx);
        wait_until(cx, |cx| shows_refusal(&window, cx));
        window.press_each("l", cx);
        window.press_each("h", cx);
        assert_eq!(
            window.composite_editors(cx)[0].text,
            unchanged,
            "after {keys}"
        );
    }
    // The side is still in normal mode, so motions work.
    diff_keys(&window, 0, "j", "one\n‸two\nthree\n", cx);

    // The document side is editable.
    window.focus_composite_editor(1, cx);
    diff_keys(&window, 1, "j x", "one\n‸WO\nthree\n", cx);
}

/// `]c` and `[c` move between the hunks of a composite diff, wrapping.
#[gpui::test]
fn vim_moves_between_the_hunks_of_a_package_diff(cx: &mut TestAppContext) {
    let post_init = format!(
        r#"{ENABLE}
import {{ diffs }} from "@knot/diff";
import {{ commands }} from "knot";
await commands.register("try.diff", async () => {{
  await (await diffs.client()).open({{
    original: {{ label: "HEAD", text: "a\nb\nc\nd\ne\nf\n" }},
    modified: {{ label: "Now", text: "a\nB\nc\nd\nE\nf\n" }},
  }});
}});
"#
    );
    let mut packages = vim_and_requirements();
    packages.extend(knot_ext_vcs::PACKAGES);
    let packages: &'static [knot_bundled::BundledSource] = Box::leak(packages.into_boxed_slice());
    let product = TestProduct::launch_with_post_init(packages, &post_init, cx);
    let window = product.active_window(cx);
    // An open document, so the welcome surface does not hold the empty center.
    let directory = resolved_tempdir();
    std::fs::write(directory.path().join("file.txt"), "text").unwrap();
    window.open_path(&directory.path().join("file.txt"), cx);
    assert_eq!(
        window.run_command("try.diff", cx),
        knot::test_support::CommandOutcome::Completed
    );
    wait_until(cx, |cx| !window.composite_links(cx).is_empty());
    window.focus_composite_editor(1, cx);
    let caret = |cx: &mut TestAppContext| window.composite_editors(cx)[1].caret_line;
    for (keys, line) in [("] c", 1), ("] c", 4), ("] c", 1), ("[ c", 4), ("2 [ c", 4)] {
        window.press_each(keys, cx);
        wait_until_eq(cx, |cx| caret(cx), line);
    }
}

/// The inline layout shows the modified editor alone, and Vim follows it.
#[gpui::test]
fn vim_follows_the_modified_editor_of_an_inline_diff(cx: &mut TestAppContext) {
    let post_init = format!("{ENABLE}await settings.set(\"diff.layout\", \"inline\");\n");
    let (_product, window, _directory) = show_diff(&post_init, cx);
    window.focus_composite_editor(0, cx);
    diff_keys(&window, 0, "j x", "one\n‸WO\nthree\n", cx);
    diff_keys(&window, 0, "u", "one\n‸TWO\nthree\n", cx);
}

/// A key costs a few draws and the host requests its behavior needs: the
/// package's reads and writes, the selection notifications, and the status
/// bar package's position; entering insert mode also asks whether the editor
/// is read-only. Unchanged status items send nothing.
#[gpui::test]
fn a_key_costs_few_draws_and_requests(cx: &mut TestAppContext) {
    let product = start(cx);
    let test_editor = product.windowed_editor("one two three\nfour five six\n", cx);
    assert_eq!(mode(&test_editor, cx), "normal", "Vim follows the editor");
    // The first key also pays for following the editor.
    test_editor.work_per_key(&["l"], cx);
    let keys = ["w", "d", "w", "i", "a", "<esc>"];
    // At most (draws, requests) per key.
    let bounds = [(3, 16), (3, 3), (7, 26), (3, 11), (3, 7), (6, 20)];
    let counts = test_editor.work_per_key(&keys, cx);
    let report = keys
        .iter()
        .zip(&counts)
        .map(|(key, counts)| format!("{key}: {} draws, {:?}", counts.draws, counts.requests))
        .collect::<Vec<_>>()
        .join("\n");
    for (counts, (draws, requests)) in counts.iter().zip(bounds) {
        assert!(
            counts.draws <= draws && counts.requests.len() <= requests,
            "\n{report}"
        );
    }
    assert_eq!(test_editor.marked(cx), "one ‸athree\nfour five six\n");
}

/// Vim with the status bar and word highlight packages, the extensions that
/// also answer every selection change.
fn packages_with_chrome() -> &'static [knot_bundled::BundledSource] {
    let mut packages = vim_and_requirements();
    packages.extend(knot_ext_workbench::PACKAGES.iter().filter(|package| {
        ["chrome", "word-highlight"].iter().any(|name| {
            package
                .manifest
                .contains(&format!("\"name\": \"@knot/{name}\""))
        })
    }));
    Box::leak(packages.into_boxed_slice())
}

/// A motion and an edit cost a bounded number of host requests across every
/// extension that reacts to the key: Vim's reads and writes, the status
/// bar's position, word highlight, which clears its highlights on an edit,
/// and Projects, which tracks documents and refreshes the window title.
#[gpui::test]
fn a_key_costs_a_bounded_number_of_requests_across_extensions(cx: &mut TestAppContext) {
    let product = TestProduct::start_with_post_init(packages_with_chrome(), Some(ENABLE), cx);
    let test_editor = product.windowed_editor("one two three\nfour five six\nseven eight\n", cx);
    assert_eq!(mode(&test_editor, cx), "normal", "Vim follows the editor");
    // The first key also pays for following the editor.
    test_editor.work_per_key(&["l"], cx);
    let keys = ["j", "w", "x"];
    // At most this many foreground requests per key.
    let bounds = [10, 8, 24];
    let counts = test_editor.work_per_key(&keys, cx);
    let report = keys
        .iter()
        .zip(&counts)
        .map(|(key, counts)| {
            format!(
                "{key}: {} requests {:?}",
                counts.requests.len(),
                counts.requests
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    for (counts, bound) in counts.iter().zip(bounds) {
        assert!(counts.requests.len() <= bound, "\n{report}");
    }
}

/// A case reusing the editor starts in normal mode with nothing pending and
/// none of the editor's earlier jumps or visual area.
#[gpui::test]
fn a_reset_follows_the_editor_afresh(cx: &mut TestAppContext) {
    let product = start(cx);
    let test_editor = open(&product, "one\ntwo\nthree", 0, cx);
    test_editor.press("vj<esc>Gi", cx);
    assert_eq!(mode(&test_editor, cx), "insert");

    start_over(&test_editor, cx);
    assert_eq!(mode(&test_editor, cx), "normal");
    test_editor.press("2", cx);
    start_over(&test_editor, cx);
    test_editor.press("k", cx);
    assert_eq!(
        test_editor.marked(cx),
        "one\n‸two\nthree",
        "no count survives"
    );
    test_editor.press("gv", cx);
    assert_eq!(mode(&test_editor, cx), "normal", "no previous visual area");
    test_editor.press("<c-o>", cx);
    assert_eq!(
        test_editor.marked(cx),
        "one\n‸two\nthree",
        "no jumps survive"
    );
}

/// What one case leaves in the package, the next case starts without:
/// registers, the clipboard, the last find, marks, and the persisted
/// register record a restart would read back.
#[gpui::test]
fn a_case_starts_without_what_an_earlier_one_left(cx: &mut TestAppContext) {
    let product = start(cx);
    let mut test_editor = open(&product, "one\ntwo", 0, cx);
    test_editor.press("\"ayyyyfe", cx);
    test_editor.load("xey", None, (2, 2), cx);
    test_editor.press("ma0", cx);
    let left = "\"ap;`a";
    test_editor.press(left, cx);
    assert_eq!(
        test_editor.marked(cx),
        "xe‸y\none",
        "what the earlier case left"
    );

    test_editor.load("xey", None, (2, 2), cx);
    test_editor.press("ma0", cx);
    start_over(&test_editor, cx);
    test_editor.press(left, cx);
    test_editor.press("p", cx);
    assert_eq!(test_editor.marked(cx), "‸xey");

    restart_vim(&product, &test_editor, cx);
    test_editor.press("\"ap", cx);
    assert_eq!(test_editor.marked(cx), "‸xey", "the register record");
}

/// Serve `a.txt` holding "one" and `b.txt` holding "two" from
/// `mem://product/dir/`.
fn serve_files(product: &TestProduct, cx: &mut TestAppContext) -> knot::test_support::ServedFiles {
    product.serve_files(
        "mem://product/dir",
        &[("a.txt", "one"), ("b.txt", "two")],
        cx,
    )
}

#[gpui::test]
fn ex_writes_and_opens_files_beside_the_document(cx: &mut TestAppContext) {
    let product = start(cx);
    let files = serve_files(&product, cx);
    let test_editor = product.open_file(&files, "mem://product/dir/a.txt", cx);
    assert_eq!(mode(&test_editor, cx), "normal", "Vim follows the editor");
    test_editor.press("x:w<cr>", cx);
    assert_eq!(files.read("mem://product/dir/a.txt"), "ne\n");
    assert!(!test_editor.is_dirty(cx));

    test_editor.press(":e b.txt<cr>", cx);
    assert_eq!(test_editor.active_text(cx), "two");
    // Vim follows the opened editor.
    test_editor.press("x", cx);
    assert_eq!(test_editor.active_text(cx), "wo");
}

#[gpui::test]
fn ex_wa_writes_every_modified_file_and_wqa_saves_before_quitting(cx: &mut TestAppContext) {
    let product = start(cx);
    let files = serve_files(&product, cx);
    let test_editor = product.open_file(&files, "mem://product/dir/a.txt", cx);
    test_editor.set_setting("files.autoSave.onFocusChange", false.into(), cx);
    test_editor.press("x:e b.txt<cr>", cx);
    test_editor.press("x", cx);
    assert_eq!(files.read("mem://product/dir/a.txt"), "one");
    test_editor.press(":wa<cr>", cx);
    // Save All cleans up as Save does.
    assert_eq!(files.read("mem://product/dir/a.txt"), "ne\n");
    assert_eq!(files.read("mem://product/dir/b.txt"), "wo\n");
    assert!(!test_editor.is_dirty(cx));

    // Quitting keeps unsaved text, so neither quit command prompts, and
    // `:wqa` and `:xa` save first.
    test_editor.press("x:wqa<cr>", cx);
    assert_eq!(files.read("mem://product/dir/b.txt"), "o\n");
    test_editor.press("x:xa<cr>", cx);
    assert_eq!(files.read("mem://product/dir/b.txt"), "\n");
    test_editor.press(":qa<cr>:qa!<cr>", cx);
    assert!(!cx.has_pending_prompt());
}

#[gpui::test]
fn ex_edit_from_an_untitled_document_opens_in_the_first_root(cx: &mut TestAppContext) {
    let product = start(cx);
    serve_files(&product, cx);
    let test_editor = open(&product, "", 0, cx);
    test_editor.set_roots(&["mem://product/dir/"], cx);
    test_editor.press(":e b.txt<cr>", cx);
    assert_eq!(test_editor.active_text(cx), "two");
}

#[gpui::test]
fn ex_buffer_commands_cycle_close_and_pick_tabs(cx: &mut TestAppContext) {
    let product = start(cx);
    let files = serve_files(&product, cx);
    let test_editor = product.open_file(&files, "mem://product/dir/a.txt", cx);
    test_editor.press(":e b.txt<cr>", cx);
    assert_eq!(test_editor.active_title(cx), "b.txt");

    test_editor.press(":bn<cr>", cx);
    assert_eq!(test_editor.active_title(cx), "a.txt");
    test_editor.press(":bp<cr>", cx);
    assert_eq!(test_editor.active_title(cx), "b.txt");
    test_editor.press(":b a.t<cr>", cx);
    assert_eq!(test_editor.active_title(cx), "a.txt");
    test_editor.press(":b zzz<cr>", cx);
    assert!(shows(&test_editor, "E94: No matching buffer for zzz", cx));
    assert_eq!(test_editor.active_title(cx), "a.txt");
    test_editor.press(":b .txt<cr>", cx);
    assert!(shows(&test_editor, "E93: More than one match for .txt", cx));

    // Tab completes a title, which a name matching two documents cannot.
    test_editor.press("l:b txt<tab><cr>", cx);
    assert!(!shows(&test_editor, "E93: More than one match for txt", cx));

    test_editor.press(":enew<cr>", cx);
    assert_eq!(test_editor.tab_titles(cx).len(), 3);
}

#[gpui::test]
fn ex_bd_closes_the_tab_and_bang_discards_its_changes(cx: &mut TestAppContext) {
    let product = start(cx);
    let test_editor = product.windowed_editor("one", cx);
    test_editor.press(":enew<cr>ix<esc>", cx);
    assert_eq!(test_editor.tab_titles(cx).len(), 2);
    test_editor.press_unsettled(":bd<cr>", cx);
    wait_until(cx, |cx| cx.has_pending_prompt());
    cx.simulate_prompt_answer("Cancel");
    test_editor.settle(cx);
    assert_eq!(test_editor.tab_titles(cx).len(), 2);

    test_editor.press(":bd!<cr>", cx);
    assert!(!cx.has_pending_prompt());
    assert_eq!(test_editor.tab_titles(cx).len(), 1);
}

#[gpui::test]
fn ex_splits_open_the_file_or_a_new_document_in_the_new_pane(cx: &mut TestAppContext) {
    let product = start_without_bookmarks(cx);
    let files = serve_files(&product, cx);
    let test_editor = product.open_file(&files, "mem://product/dir/a.txt", cx);

    test_editor.press(":sp b.txt<cr>", cx);
    assert_eq!(test_editor.pane_count(cx), 2);
    assert_eq!(test_editor.focused_pane(cx), 1);
    assert_eq!(test_editor.tab_titles(cx), ["b.txt"]);

    test_editor.press(":vnew<cr>", cx);
    assert_eq!(test_editor.pane_count(cx), 3);
    assert_eq!(test_editor.tab_titles(cx).len(), 1);
    assert_eq!(test_editor.active_text(cx), "");

    test_editor.press(":only<cr>", cx);
    assert_eq!(test_editor.pane_count(cx), 1);
}

#[gpui::test]
fn ex_u_and_red_undo_and_redo_and_pwd_shows_the_directory(cx: &mut TestAppContext) {
    let product = start(cx);
    let files = serve_files(&product, cx);
    let test_editor = product.open_file(&files, "mem://product/dir/a.txt", cx);
    test_editor.press("x:u<cr>", cx);
    assert_eq!(test_editor.active_text(cx), "one");
    test_editor.press(":red<cr>", cx);
    assert_eq!(test_editor.active_text(cx), "ne");

    test_editor.press(":pwd<cr>", cx);
    assert!(shows(&test_editor, "mem://product/dir", cx));
}

#[gpui::test]
fn ex_quit_asks_before_losing_changes_and_quit_bang_does_not(cx: &mut TestAppContext) {
    let product = start(cx);
    let test_editor = product.windowed_editor("one", cx);
    assert_eq!(mode(&test_editor, cx), "normal", "Vim follows the editor");
    test_editor.press("x", cx);
    test_editor.press_unsettled(":q<cr>", cx);
    wait_until(cx, |cx| cx.has_pending_prompt());
    cx.simulate_prompt_answer("Cancel");
    test_editor.settle(cx);
    assert!(test_editor.is_open(cx));
    assert_eq!(test_editor.marked(cx), "‸ne");

    test_editor.press(":q!<cr>", cx);
    assert!(!cx.has_pending_prompt());
    assert!(!test_editor.is_open(cx));
}

#[gpui::test]
fn ex_set_writes_document_scoped_settings(cx: &mut TestAppContext) {
    let product = start(cx);
    let test_editor = open(&product, "one", 0, cx);
    let here = |key: &str, cx: &mut TestAppContext| test_editor.setting(key, cx);
    let elsewhere = |key: &str, cx: &mut TestAppContext| product.setting(key, Some("editor"), cx);
    test_editor.press(":set ts=8 sw=2 noet wrap rnu<cr>", cx);
    assert_eq!(here("editor.tabSize", cx), Some(json!(8)));
    assert_eq!(here("editor.indentSize", cx), Some(json!(2)));
    assert_eq!(here("editor.insertSpaces", cx), Some(Value::Bool(false)));
    assert_eq!(here("editor.softWrap", cx), Some(Value::Bool(true)));
    assert_eq!(here("editor.lineNumbers", cx), Some(json!("relative")));
    assert_eq!(elsewhere("editor.tabSize", cx), Some(json!(4)));
    assert_eq!(elsewhere("editor.indentSize", cx), Some(json!("tabSize")));
    assert_eq!(elsewhere("editor.lineNumbers", cx), Some(json!("on")));
    test_editor.press(":set nornu nonu<cr>", cx);
    assert_eq!(here("editor.lineNumbers", cx), Some(json!("off")));

    // An error shows in place of the mode until the next key.
    test_editor.press(":set hls<cr>", cx);
    assert!(shows(&test_editor, "E518: Unknown option: hls", cx));
    test_editor.press("l", cx);
    assert!(!shows(&test_editor, "E518: Unknown option: hls", cx));
}

/// `ctrl-w` runs the workbench's pane commands, with or without ctrl on the
/// second key, and Vim follows the editor each leaves focused. Panes are
/// named by their index in layout order.
#[gpui::test]
fn ctrl_w_splits_moves_between_and_closes_panes(cx: &mut TestAppContext) {
    let product = start_without_bookmarks(cx);
    let test_editor = open(&product, "one\ntwo", 0, cx);
    let (left, right) = (0, 1);

    test_editor.press("<c-w>v", cx);
    assert_eq!(test_editor.pane_count(cx), 2);
    assert_eq!(
        test_editor.focused_pane(cx),
        right,
        "a split focuses the new pane"
    );
    assert!(!shows_right(&test_editor, "^W", cx));

    test_editor.press("<c-w>h", cx);
    assert_eq!(test_editor.focused_pane(cx), left);
    test_editor.press("<c-w><c-l>", cx);
    assert_eq!(test_editor.focused_pane(cx), right);
    // Vim follows the pane's editor, which takes the keys.
    test_editor.press("<c-w>h<c-w><bs>", cx);
    assert_eq!(test_editor.focused_pane(cx), left);

    // w and W cycle the panes, p goes back, t and b go to the ends.
    test_editor.press("<c-w>w", cx);
    assert_eq!(test_editor.focused_pane(cx), right);
    test_editor.press("<c-w>w", cx);
    assert_eq!(test_editor.focused_pane(cx), left, "w wraps");
    test_editor.press("<c-w>W", cx);
    assert_eq!(test_editor.focused_pane(cx), right, "W wraps back");
    test_editor.press("<c-w>p", cx);
    assert_eq!(test_editor.focused_pane(cx), left);
    test_editor.press("<c-w>p", cx);
    assert_eq!(test_editor.focused_pane(cx), right, "p alternates");
    test_editor.press("<c-w>t", cx);
    assert_eq!(test_editor.focused_pane(cx), left);
    test_editor.press("<c-w>b", cx);
    assert_eq!(test_editor.focused_pane(cx), right);
    test_editor.press("<c-w>h", cx);

    test_editor.press("<c-w>s", cx);
    assert_eq!(test_editor.pane_count(cx), 3);
    test_editor.press("<c-w>k", cx);
    // Closing closes the tab, and its pane only with the last tab.
    test_editor.new_tab(cx);
    test_editor.press("<c-w>c", cx);
    assert_eq!(
        test_editor.pane_count(cx),
        3,
        "the pane keeps its other tab"
    );
    test_editor.press("<c-w>c", cx);
    assert_eq!(test_editor.pane_count(cx), 2);
    test_editor.press("<c-w>v", cx);
    assert_eq!(test_editor.pane_count(cx), 3);
    for key in ["=", "+", "-", "<lt>", ">"] {
        test_editor.press(&format!("<c-w>{key}"), cx);
        assert_eq!(test_editor.pane_count(cx), 3, "{key}");
    }
    test_editor.press("<c-w>q", cx);
    assert_eq!(
        test_editor.pane_count(cx),
        2,
        "q closes the pane resizing left"
    );
    test_editor.press("<c-w>o", cx);
    assert_eq!(test_editor.pane_count(cx), 1, "only closes the other panes");
    assert_eq!(test_editor.focused_pane(cx), 0);
}

/// `ctrl-w` moves between the center's editors and never into a dock's
/// tool, where Vim's keys do not apply; Knot's own directional focus still
/// reaches the dock.
#[gpui::test]
fn ctrl_w_directions_stay_in_the_center(cx: &mut TestAppContext) {
    let product = start_without_bookmarks(cx);
    let test_editor = open(&product, "one", 0, cx);
    let (editor, explorer) = (0, 1);
    test_editor.toggle_dock_tool(cx);
    assert_eq!(test_editor.pane_count(cx), 2);
    assert_eq!(test_editor.focused_pane(cx), explorer);
    test_editor.run_command("workbench.focus-pane-right", cx);
    assert_eq!(test_editor.focused_pane(cx), editor);
    test_editor.press("<c-w>h", cx);
    assert_eq!(test_editor.focused_pane(cx), editor);
    test_editor.run_command("workbench.focus-pane-left", cx);
    assert_eq!(test_editor.focused_pane(cx), explorer);
}

/// A `ctrl-w` left pending shows `^W`, and the next key either completes it
/// or cancels it without acting as its own command.
#[gpui::test]
fn a_pending_ctrl_w_does_not_swallow_the_next_keys_meaning(cx: &mut TestAppContext) {
    let product = start_without_bookmarks(cx);
    let test_editor = open(&product, "one\ntwo", 0, cx);
    test_editor.press("<c-w>", cx);
    assert!(shows_right(&test_editor, "^W", cx));
    test_editor.press("<esc>j", cx);
    assert_eq!(test_editor.marked(cx), "one\n‸two");
    assert!(!shows_right(&test_editor, "^W", cx));
    // An unknown key cancels, and the key after it is a plain command.
    test_editor.press("<c-w>xk", cx);
    assert_eq!(test_editor.marked(cx), "‸one\ntwo");
    assert_eq!(test_editor.pane_count(cx), 1);
}

/// `ctrl-w` with a capital moves the tab toward that side, splitting at the
/// edge, and a pane left without tabs goes away.
#[gpui::test]
fn ctrl_w_capital_moves_the_tab_between_panes(cx: &mut TestAppContext) {
    let product = start_without_bookmarks(cx);
    let test_editor = open(&product, "one\ntwo", 0, cx);
    test_editor.new_tab(cx);
    test_editor.press("<c-w>L", cx);
    assert_eq!(test_editor.pane_count(cx), 2, "the edge splits");
    test_editor.press("<c-w>H", cx);
    assert_eq!(test_editor.pane_count(cx), 1, "the emptied pane collapses");
}

/// A count before `ctrl-w` and a direction walks that many panes, stopping at
/// the edge.
#[gpui::test]
fn ctrl_w_counts_walk_panes(cx: &mut TestAppContext) {
    let product = start_without_bookmarks(cx);
    let test_editor = open(&product, "one\ntwo", 0, cx);
    test_editor.press("<c-w>v", cx);
    test_editor.press("<c-w>v", cx);
    assert_eq!(test_editor.pane_count(cx), 3);
    test_editor.press("<c-w>t", cx);
    assert_eq!(test_editor.focused_pane(cx), 0);
    test_editor.press("2<c-w>l", cx);
    assert_eq!(test_editor.focused_pane(cx), 2);
    test_editor.press("9<c-w>h", cx);
    assert_eq!(
        test_editor.focused_pane(cx),
        0,
        "the walk stops at the edge"
    );
    test_editor.press("<c-w>3l", cx);
    assert_eq!(test_editor.focused_pane(cx), 2);
}

/// A count before or after `ctrl-w` repeats resizing by a step.
#[gpui::test]
fn ctrl_w_counts_repeat_resizing(cx: &mut TestAppContext) {
    let product = start(cx);
    let test_editor = open(&product, "one\ntwo", 0, cx);
    test_editor.press("<c-w>v", cx);
    let split = test_editor.focused_pane(cx);
    test_editor.press("<c-w>h", cx);
    let ratio = |cx: &mut TestAppContext| test_editor.split_ratio(split, cx).unwrap();
    test_editor.press("3<c-w>>", cx);
    assert!((ratio(cx) - 0.65).abs() < 1e-4, "{}", ratio(cx));
    test_editor.press("<c-w>2<lt>", cx);
    assert!((ratio(cx) - 0.55).abs() < 1e-4, "{}", ratio(cx));
    test_editor.press("<c-w>1", cx);
    assert!(shows_right(&test_editor, "^W1", cx));
    test_editor.press("<esc>", cx);
}

/// The bundled Vim package.
fn packages() -> &'static [knot_bundled::BundledSource] {
    Box::leak(vim_and_requirements().into_boxed_slice())
}

/// Vim and the packages it requires: Go to File for its file list, and
/// Bookmarks for its letter marks.
fn vim_and_requirements() -> Vec<knot_bundled::BundledSource> {
    let mut packages = knot_ext_vim::PACKAGES.to_vec();
    packages.extend(knot_ext_workbench::PACKAGES.iter().filter(|package| {
        package
            .manifest
            .contains("\"name\": \"@knot/search-everywhere\"")
            || package.manifest.contains("\"name\": \"@knot/bookmarks\"")
            || package.manifest.contains("\"name\": \"@knot/projects\"")
    }));
    packages
}

/// The directory of the bundled package `@knot/<name>`.
fn package(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../extensions/@knot")
        .join(name)
}

#[gpui::test]
fn escape_is_bound_in_normal_mode_only_while_it_has_an_effect(cx: &mut TestAppContext) {
    let product = start(cx);
    let test_editor = product.windowed_editor("one two", cx);
    let escapable = |cx: &mut TestAppContext| {
        test_editor
            .contexts(cx)
            .iter()
            .any(|context| context == "vim.escapable")
    };
    assert!(!escapable(cx));

    // Pending keys and visual modes give Escape work to do.
    test_editor.press("d", cx);
    assert!(escapable(cx));
    test_editor.press("<esc>", cx);
    assert!(!escapable(cx));
    test_editor.press("v", cx);
    assert!(escapable(cx));
    test_editor.press("<esc>", cx);
    assert!(!escapable(cx));
    assert_eq!(mode(&test_editor, cx), "normal");

    // Insert mode has its own Escape binding, and leaving it leaves none.
    test_editor.press("i", cx);
    assert!(!escapable(cx));
    test_editor.press("<esc>", cx);
    assert_eq!(mode(&test_editor, cx), "normal");
    assert!(!escapable(cx));
}
