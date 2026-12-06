//! The bundled Search package, driven from its key in a window over a
//! temporary tree.
use gpui::TestAppContext;

use super::bundled::only;
use super::projects::file_uri;
use knot::test_support::{TestProduct, wait_until, wait_until_eq};

const KEY: &str = "secondary-shift-f";
const CASE_KEY: &str = "secondary-alt-c";

#[gpui::test]
fn find_in_files_lists_matching_lines_and_enter_selects_the_match(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(directory.path().join("src")).unwrap();
    std::fs::write(
        directory.path().join("src/main.rs"),
        "fn main() {\n    let é = Main;\n}\n",
    )
    .unwrap();
    std::fs::write(directory.path().join("README.md"), "Run main.\n").unwrap();

    let product = TestProduct::launch(only(&["@knot/search"]), cx);
    let window = product.active_window(cx);
    window.set_roots(&[&file_uri(directory.path())], cx);

    window.press(KEY, cx);
    wait_until(cx, |cx| window.transient_open(cx));
    window.type_input("main", cx);
    wait_until(cx, |cx| {
        window.picker_labels(cx) == ["Run main.", "fn main() {", "let é = Main;"]
    });
    // Match Case asks again and leaves out "Main".
    window.press(CASE_KEY, cx);
    wait_until(cx, |cx| {
        window.picker_labels(cx) == ["Run main.", "fn main() {"]
    });
    window.press(CASE_KEY, cx);
    wait_until_eq(cx, |cx| window.picker_labels(cx).len(), 3);
    window.press("down down enter", cx);
    let start = "fn main() {\n    let é = ".len();
    wait_until(cx, |cx| {
        !window.transient_open(cx)
            && window
                .editors(cx)
                .iter()
                .map(|editor| (editor.anchor, editor.caret))
                .eq([(start, start + 4)])
    });
}
