//! The bundled project-settings package, applying `.knot/settings.json`
//! files to the documents below them.
use gpui::TestAppContext;
use serde_json::json;

use super::bundled::only;
use knot::test_support::{TestProduct, wait_until};

#[gpui::test]
fn nested_files_set_the_tab_size_of_documents_below_them(cx: &mut TestAppContext) {
    let product = TestProduct::start(only(&["@knot/project-settings"]), cx);
    let files = product.serve_files(
        "mem://product/repo",
        &[
            (".knot/settings.json", r#"{ "editor.tabSize": 8 }"#),
            ("top.txt", "top\n"),
            ("app/.knot/settings.json", r#"{ "editor.tabSize": 2 }"#),
            ("app/inner.txt", "inner\n"),
        ],
        cx,
    );
    let inner = product.open_file(&files, "mem://product/repo/app/inner.txt", cx);
    let top = product.open_file(&files, "mem://product/repo/top.txt", cx);

    wait_until(cx, |cx| {
        inner.setting("editor.tabSize", cx) == Some(json!(2))
    });
    assert_eq!(top.setting("editor.tabSize", cx), Some(json!(8)));
}

#[gpui::test]
fn editing_a_file_updates_open_documents(cx: &mut TestAppContext) {
    let product = TestProduct::start(only(&["@knot/project-settings"]), cx);
    let files = product.serve_files(
        "mem://product/repo",
        &[
            (".knot/settings.json", r#"{ "editor.tabSize": 8 }"#),
            ("app/.knot/settings.json", r#"{ "editor.tabSize": 2 }"#),
            ("app/inner.txt", "inner\n"),
            ("top.txt", "top\n"),
        ],
        cx,
    );
    let inner = product.open_file(&files, "mem://product/repo/app/inner.txt", cx);
    let top = product.open_file(&files, "mem://product/repo/top.txt", cx);
    wait_until(cx, |cx| top.setting("editor.tabSize", cx) == Some(json!(8)));

    files.write(
        "mem://product/repo/.knot/settings.json",
        r#"{ "editor.tabSize": 3 }"#,
    );

    // The nearer file is written again after the edited one, so it wins once
    // the rewrite settles.
    wait_until(cx, |cx| {
        top.setting("editor.tabSize", cx) == Some(json!(3))
            && inner.setting("editor.tabSize", cx) == Some(json!(2))
    });
}
