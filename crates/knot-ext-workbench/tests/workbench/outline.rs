//! The bundled outline, listing the symbols of the active editor.
use gpui::TestAppContext;

use knot::test_support::{TestProduct, wait_until, wait_until_eq};

const VIEW: &str = "builtin.outline";

/// The outline with the Rust package, which gives documents their symbols.
fn packages() -> &'static [knot_bundled::BundledSource] {
    let chosen: Vec<_> = knot_ext_workbench::PACKAGES
        .iter()
        .chain(knot_ext_languages::PACKAGES)
        .filter(|package| {
            ["@knot/outline", "@knot/language-rust"]
                .iter()
                .any(|name| package.manifest.contains(&format!("\"name\": \"{name}\"")))
        })
        .copied()
        .collect();
    assert_eq!(chosen.len(), 2);
    Box::leak(chosen.into_boxed_slice())
}

#[gpui::test]
fn a_click_moves_the_caret_and_keeps_the_outline_focused(cx: &mut TestAppContext) {
    let product = TestProduct::start(packages(), cx);
    let editor = product.editor("fn first() {}\nfn second() {}\n", Some("rust"), (0, 0), cx);
    let tree = editor.window(cx).tree(VIEW, cx);
    wait_until_eq(cx, |cx| tree.labels(cx), ["first", "second"]);

    tree.gesture("second", "click", cx);
    // The caret goes to the symbol's name.
    wait_until_eq(cx, |cx| editor.caret(cx), 17);
    assert!(tree.is_focused(cx), "a click keeps the outline focused");
}

#[gpui::test]
fn enter_and_a_double_click_move_the_focus_to_the_editor(cx: &mut TestAppContext) {
    let product = TestProduct::start(packages(), cx);
    let editor = product.editor("fn first() {}\nfn second() {}\n", Some("rust"), (0, 0), cx);
    let window = editor.window(cx);
    let tree = window.tree(VIEW, cx);
    wait_until_eq(cx, |cx| tree.labels(cx), ["first", "second"]);

    for (gesture, label, caret) in [("enter", "second", 17), ("doubleClick", "first", 3)] {
        tree.focus(cx);
        assert!(tree.is_focused(cx));
        tree.gesture(label, gesture, cx);
        wait_until(cx, |cx| {
            window.editor_focused(cx) && editor.caret(cx) == caret
        });
        assert!(!tree.is_focused(cx), "{gesture} leaves the outline");
    }
}
