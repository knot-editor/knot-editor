//! The bundled words package, offering the words of open documents while
//! typing.
use std::time::Duration;

use gpui::TestAppContext;

use super::bundled::only;
use knot::test_support::{TestProduct, wait_until};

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
