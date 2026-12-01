//! The bundled words package, offering the words of open documents while
//! typing.
use std::time::Duration;

use gpui::TestAppContext;

use knot::test_support::{TestProduct, wait_until};

/// The words package with the language packages that give documents their
/// language.
fn packages() -> &'static [knot_bundled::BundledSource] {
    let chosen: Vec<_> = knot_ext_workbench::PACKAGES
        .iter()
        .chain(knot_ext_languages::PACKAGES)
        .filter(|package| {
            [
                "@knot/words",
                "@knot/language-rust",
                "@knot/language-python",
            ]
            .iter()
            .any(|name| package.manifest.contains(&format!("\"name\": \"{name}\"")))
        })
        .copied()
        .collect();
    assert_eq!(chosen.len(), 3);
    Box::leak(chosen.into_boxed_slice())
}

#[gpui::test]
fn typing_offers_the_words_of_open_documents_of_the_same_language(cx: &mut TestAppContext) {
    let product = TestProduct::start(packages(), cx);
    let _same = product.editor("alphabet altitude\n", Some("rust"), (0, 0), cx);
    let _other = product.editor("alpacas\n", Some("python"), (0, 0), cx);
    let editor = product.windowed_editor("alpha\n", cx);
    editor.set_language("rust", cx);
    editor.select(6, 6, cx);
    editor.settle(cx);

    editor.type_input("al", cx);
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
        [
            ("alpha".to_owned(), false),
            ("alphabet".to_owned(), true),
            ("altitude".to_owned(), true),
        ]
    );
}
