//! The bundled outline, listing the symbols of the active editor.
use gpui::TestAppContext;

use super::bundled::only;
use knot::test_support::{TestProduct, advance, wait_until, wait_until_eq};

const VIEW: &str = "builtin.outline";
const DELAY: std::time::Duration = std::time::Duration::from_millis(200);

const LANGUAGE_FIXTURE: &str = r#"import { languages } from "knot";
await languages.register({
  id: "rust",
  name: "Rust",
  grammar: "rust",
  queries: {
    highlights: "",
    symbols: "(function_item name: (identifier) @name) @definition.function",
  },
});
"#;

#[gpui::test]
fn a_click_moves_the_caret_and_keeps_the_outline_focused(cx: &mut TestAppContext) {
    let product =
        TestProduct::start_with_post_init(only(&["@knot/outline"]), Some(LANGUAGE_FIXTURE), cx);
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
    let product =
        TestProduct::start_with_post_init(only(&["@knot/outline"]), Some(LANGUAGE_FIXTURE), cx);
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

#[gpui::test]
fn the_outline_follows_the_caret_and_the_text(cx: &mut TestAppContext) {
    let product =
        TestProduct::start_with_post_init(only(&["@knot/outline"]), Some(LANGUAGE_FIXTURE), cx);
    let editor = product.editor("fn first() {}\nfn second() {}\n", Some("rust"), (0, 0), cx);
    let window = editor.window(cx);
    let tree = window.tree(VIEW, cx);
    wait_until_eq(cx, |cx| tree.labels(cx), ["first", "second"]);

    // The outline waits for changes to rest before it follows them.
    editor.select(17, 17, cx);
    wait_until(cx, |cx| {
        advance(cx, DELAY);
        tree.selected(cx).as_deref() == Some("second")
    });

    window.append("fn third() {}\n", cx);
    wait_until(cx, |cx| {
        advance(cx, DELAY);
        tree.labels(cx) == ["first", "second", "third"]
    });
}

#[gpui::test]
fn going_to_a_symbol_centers_it_and_back_returns_to_the_caret(cx: &mut TestAppContext) {
    let product =
        TestProduct::start_with_post_init(only(&["@knot/outline"]), Some(LANGUAGE_FIXTURE), cx);
    let before = "fn first() {}\n".to_owned() + &"\n".repeat(99);
    let text = before.clone() + "fn second() {}\n" + &"\n".repeat(100);
    let editor = product.editor(&text, Some("rust"), (0, 0), cx);
    editor.lay_out(20, 80, cx);
    let window = editor.window(cx);
    let tree = window.tree(VIEW, cx);
    wait_until_eq(cx, |cx| tree.labels(cx), ["first", "second"]);

    tree.gesture("second", "enter", cx);
    let name = before.len() + "fn ".len();
    wait_until_eq(cx, |cx| editor.caret(cx), name);
    let (top, rows) = editor.viewport(cx);
    let middle = top + rows / 2;
    assert!(
        (99..=101).contains(&middle),
        "line 100 is centered, not {middle}"
    );

    window.run_command("workbench.back", cx);
    wait_until_eq(cx, |cx| editor.caret(cx), 0);
}
