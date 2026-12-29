//! The bundled words package, offering the words of open documents while
//! typing.
use std::time::Duration;

use gpui::TestAppContext;

use super::bundled::only;
use knot::test_support::{TestEditor, TestProduct, wait_until};

const LANGUAGE_FIXTURE: &str = r#"import { languages } from "knot";
await languages.register({
  id: "rust",
  name: "Rust",
  grammar: "rust",
  queries: { highlights: "" },
});
await languages.register({
  id: "python",
  name: "Python",
  grammar: "python",
  queries: { highlights: "" },
});
"#;

#[gpui::test]
fn typing_offers_the_words_of_open_documents_of_the_same_language(cx: &mut TestAppContext) {
    let product =
        TestProduct::start_with_post_init(only(&["@knot/words"]), Some(LANGUAGE_FIXTURE), cx);
    let _same = product.editor("alphabet\n", Some("rust"), (0, 0), cx);
    let _other = product.editor("alpacas\n", Some("python"), (0, 0), cx);
    let editor = product.windowed_editor("alpha\n", cx);
    editor.set_language("rust", cx);
    editor.select(6, 6, cx);
    editor.settle(cx);

    editor.type_input("alp", cx);
    knot::test_support::advance(cx, Duration::from_millis(30));
    wait_until(cx, |cx| {
        editor
            .completion_rows(cx)
            .is_some_and(|rows| !rows.is_empty())
    });
    // The detail names the source document of a word from another one.
    let mut rows: Vec<_> = editor
        .completion_rows(cx)
        .unwrap()
        .into_iter()
        .map(|(label, detail)| (label, detail.is_some()))
        .collect();
    rows.sort();
    assert_eq!(
        rows,
        [("alpha".to_owned(), false), ("alphabet".to_owned(), true),]
    );
}

/// Type `text` at the caret and wait for the words offered, sorted.
fn offered(editor: &TestEditor, text: &str, cx: &mut TestAppContext) -> Vec<String> {
    editor.type_input(text, cx);
    knot::test_support::advance(cx, Duration::from_millis(30));
    wait_until(cx, |cx| {
        editor
            .completion_rows(cx)
            .is_some_and(|rows| !rows.is_empty())
    });
    let mut labels: Vec<_> = editor
        .completion_rows(cx)
        .unwrap()
        .into_iter()
        .map(|(label, _)| label)
        .collect();
    labels.sort();
    labels
}

/// Type `text` at the caret and expect no words for it.
fn offers_nothing(editor: &TestEditor, text: &str, cx: &mut TestAppContext) {
    editor.type_input(text, cx);
    knot::test_support::advance(cx, Duration::from_millis(30));
    editor.settle(cx);
    assert_eq!(editor.completion_rows(cx), None);
}

#[gpui::test]
fn the_offered_words_follow_edits_that_add_and_remove_lines(cx: &mut TestAppContext) {
    let product =
        TestProduct::start_with_post_init(only(&["@knot/words"]), Some(LANGUAGE_FIXTURE), cx);
    let editor = product.windowed_editor("tiger\n", cx);
    editor.set_language("rust", cx);
    product.set_setting("words.minLength", 1.into(), cx);
    editor.select(6, 6, cx);
    editor.settle(cx);
    editor.type_input("tapir", cx);
    editor.press("<esc> <cr>", cx);
    editor.type_input("toucan", cx);
    editor.press("<esc> <cr>", cx);
    assert_eq!(offered(&editor, "t", cx), ["tapir", "tiger", "toucan"]);

    // Removing "tapir" and "toucan" with their lines removes their words.
    editor.press("<esc>", cx);
    editor.select(6, editor.caret(cx), cx);
    editor.press("<bs>", cx);
    editor.press("<cr>", cx);
    assert_eq!(offered(&editor, "t", cx), ["tiger"]);
}

#[gpui::test]
fn typing_offers_words_only_after_the_minimum_length_and_while_enabled(cx: &mut TestAppContext) {
    let product =
        TestProduct::start_with_post_init(only(&["@knot/words"]), Some(LANGUAGE_FIXTURE), cx);
    let editor = product.windowed_editor("alpha\n", cx);
    editor.set_language("rust", cx);
    editor.select(6, 6, cx);
    editor.settle(cx);
    offers_nothing(&editor, "al", cx);
    assert_eq!(offered(&editor, "p", cx), ["alpha"]);

    product.set_setting("words.enabled", false.into(), cx);
    editor.press("<esc>", cx);
    offers_nothing(&editor, "h", cx);
}
