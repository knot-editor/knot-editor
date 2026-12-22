//! The bundled Search package, driven from its key in a window over a
//! temporary tree.
use std::time::Duration;

use gpui::TestAppContext;

use super::bundled::only;
use super::projects::file_uri;
use knot::test_support::{TestProduct, wait_until, wait_until_eq};

const KEY: &str = "secondary-shift-f";
const CASE_KEY: &str = "secondary-alt-c";
/// How long a search waits for a pause in the typing.
const TYPING_DELAY: Duration = Duration::from_millis(150);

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
    // The query reaches the package at some point while waiting, so each poll
    // moves past the delay it may have started.
    wait_until(cx, |cx| {
        cx.executor().advance_clock(TYPING_DELAY);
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

#[gpui::test]
fn find_in_folder_from_the_explorer_opens_a_tab_that_searches_as_the_query_is_typed(
    cx: &mut TestAppContext,
) {
    let directory = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(directory.path().join("src")).unwrap();
    std::fs::write(directory.path().join("src/main.rs"), "// andrea\n").unwrap();
    std::fs::write(directory.path().join("README.md"), "andrea\n").unwrap();

    let product = TestProduct::launch_windowed(only(&["@knot/search", "@knot/explorer"]), cx);
    let window = product.active_window(cx);
    window.set_roots(&[&file_uri(directory.path())], cx);
    let tree = window.tree("builtin.explorer", cx);
    wait_until(cx, |cx| tree.labels(cx).iter().any(|label| label == "src"));
    let src = tree.row_id("src", cx).unwrap();
    tree.context_menu(&src, cx);
    tree.choose_in_context_menu("Find in Folder…", cx);
    wait_until_eq(
        cx,
        |cx| window.composite_titles(cx),
        vec!["Find in Files".to_owned()],
    );
    for letter in ["a", "n", "d", "r", "e", "a"] {
        window.type_input(letter, cx);
    }
    wait_until_eq(
        cx,
        |cx| {
            cx.executor().advance_clock(TYPING_DELAY);
            window.composite_titles(cx)
        },
        vec!["Find: andrea".to_owned()],
    );
}

#[gpui::test]
fn a_results_tab_survives_a_query_that_matches_more_lines_than_it_lists(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let line = "let a = a + a; // a, a, a, a, a, a, a, a, a, a, a, a\n";
    for file in 0..20 {
        std::fs::write(
            directory.path().join(format!("{file}.rs")),
            line.repeat(1_000),
        )
        .unwrap();
    }

    let product = TestProduct::launch(only(&["@knot/search"]), cx);
    let window = product.active_window(cx);
    window.set_roots(&[&file_uri(directory.path())], cx);
    window.press(KEY, cx);
    wait_until(cx, |cx| window.transient_open(cx));
    window.press("secondary-enter", cx);
    wait_until_eq(
        cx,
        |cx| window.composite_titles(cx),
        vec!["Find in Files".to_owned()],
    );
    for letter in ["a", " ", "+"] {
        window.type_input(letter, cx);
    }
    wait_until_eq(
        cx,
        |cx| {
            cx.executor().advance_clock(TYPING_DELAY);
            window.composite_titles(cx)
        },
        vec!["Find: a +".to_owned()],
    );
}
