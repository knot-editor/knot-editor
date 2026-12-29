//! The bundled Search package, driven from its key in a window over a
//! temporary tree.
use std::time::Duration;

use gpui::TestAppContext;

use super::bundled::only;
use super::projects::file_uri;
use knot::test_support::{CommandOutcome, TestProduct, TestWindow, wait_until, wait_until_eq};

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
    // The files field keeps the search to the folder.
    wait_for_results(&window, "src/main.rs\n  1: // andrea\n", cx);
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

const REFRESH: &str = "search.refresh-results";
const NEXT: &str = "search.next-result";

/// A window over a tree with two files that each have lines saying "main",
/// with the popup open on the lines of that query.
fn searched(cx: &mut TestAppContext) -> (tempfile::TempDir, TestProduct, TestWindow) {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(
        directory.path().join("a.rs"),
        "fn main() {\n    main();\n}\n",
    )
    .unwrap();
    std::fs::write(directory.path().join("b.md"), "Run main.\n").unwrap();
    let product = TestProduct::launch(only(&["@knot/search"]), cx);
    let window = product.active_window(cx);
    window.set_roots(&[&file_uri(directory.path())], cx);
    window.press(KEY, cx);
    wait_until(cx, |cx| window.transient_open(cx));
    window.type_input("main", cx);
    wait_until(cx, |cx| {
        cx.executor().advance_clock(TYPING_DELAY);
        window.picker_labels(cx).len() == 3
    });
    (directory, product, window)
}

const LISTED: &str = "a.rs\n  1: fn main() {\n  2: main();\n\nb.md\n  1: Run main.\n";

/// Wait for the results tab to list `text`, past any pause in the typing.
fn wait_for_results(window: &TestWindow, text: &str, cx: &mut TestAppContext) {
    wait_until_eq(
        cx,
        |cx| {
            cx.executor().advance_clock(TYPING_DELAY);
            window.composite_editors(cx).first().map(|e| e.text.clone())
        },
        Some(text.to_owned()),
    );
}

/// The selections of the window's editor tabs, with their texts.
fn selections(window: &TestWindow, cx: &mut TestAppContext) -> Vec<(String, usize, usize)> {
    window
        .editors(cx)
        .into_iter()
        .map(|editor| (editor.text, editor.anchor, editor.caret))
        .collect()
}

#[gpui::test]
fn a_tab_opened_from_the_popup_lists_its_results_without_searching_again(cx: &mut TestAppContext) {
    let (_directory, product, window) = searched(cx);
    // A search started now would never answer.
    product.hold_requests("startTextSearch", cx);
    window.press("down secondary-enter", cx);
    wait_for_results(&window, LISTED, cx);
    // The caret is on the match highlighted in the popup.
    wait_until_eq(cx, |cx| window.composite_editors(cx)[0].caret_line, 2);
}

#[gpui::test]
fn a_line_of_the_tab_opens_its_match_found_again_after_the_file_changed(cx: &mut TestAppContext) {
    let (directory, _product, window) = searched(cx);
    window.press("down secondary-enter", cx);
    wait_for_results(&window, LISTED, cx);
    wait_until_eq(cx, |cx| window.composite_editors(cx)[0].caret_line, 2);
    std::fs::write(
        directory.path().join("a.rs"),
        "fn run() {\n\n  main();\n}\n",
    )
    .unwrap();
    window.press("enter", cx);
    let start = "fn run() {\n\n  ".len();
    wait_until(cx, |cx| {
        selections(&window, cx)
            .iter()
            .any(|(_, anchor, caret)| (*anchor, *caret) == (start, start + 4))
    });
}

#[gpui::test]
fn the_bar_of_an_empty_tab_searches_as_the_query_and_toggles_change(cx: &mut TestAppContext) {
    let (_directory, _product, window) = searched(cx);
    window.press("escape", cx);
    window.press(KEY, cx);
    wait_until(cx, |cx| window.transient_open(cx));
    window.press("secondary-a backspace secondary-enter", cx);
    wait_until_eq(
        cx,
        |cx| window.composite_titles(cx),
        vec!["Find in Files".to_owned()],
    );
    window.type_input("Run", cx);
    wait_for_results(&window, "b.md\n  1: Run main.\n", cx);
    window.press("secondary-a", cx);
    window.type_input("run", cx);
    wait_for_results(&window, "b.md\n  1: Run main.\n", cx);
    window.press(CASE_KEY, cx);
    wait_for_results(&window, "", cx);
}

#[gpui::test]
fn refresh_searches_the_files_as_they_are_now(cx: &mut TestAppContext) {
    let (directory, _product, window) = searched(cx);
    window.press("secondary-enter", cx);
    wait_for_results(&window, LISTED, cx);
    std::fs::write(directory.path().join("b.md"), "Run main.\nmain\n").unwrap();
    window.run_command(REFRESH, cx);
    wait_for_results(&window, &format!("{LISTED}  2: main\n"), cx);
}

#[gpui::test]
fn the_result_keys_step_through_the_matches_until_the_tab_closes(cx: &mut TestAppContext) {
    let (_directory, _product, window) = searched(cx);
    window.press("secondary-enter", cx);
    wait_for_results(&window, LISTED, cx);
    let second = "fn main() {\n    ".len();
    let selected = |cx: &mut TestAppContext| {
        selections(&window, cx)
            .into_iter()
            .map(|(_, anchor, caret)| (anchor, caret))
            .collect::<Vec<_>>()
    };
    // The caret starts on the first match, so Next opens the second.
    window.press("f4", cx);
    wait_until_eq(cx, selected, vec![(second, second + 4)]);
    window.press("f4", cx);
    wait_until_eq(cx, selected, vec![(second, second + 4), (4, 8)]);
    window.press("shift-f4", cx);
    wait_until_eq(cx, selected, vec![(second, second + 4), (4, 8)]);

    for _ in 0..3 {
        window.run_command("workbench.close-tab", cx);
    }
    assert!(window.composite_titles(cx).is_empty());
    assert_eq!(window.run_command(NEXT, cx), CommandOutcome::Unavailable);
}

#[gpui::test]
fn an_untitled_document_is_listed_and_its_match_opens_until_it_closes(cx: &mut TestAppContext) {
    let product = TestProduct::launch(only(&["@knot/search"]), cx);
    let window = product.active_window(cx);
    let directory = tempfile::tempdir().unwrap();
    window.set_roots(&[&file_uri(directory.path())], cx);
    window.new_document(cx);
    window.append("first\nAndrea was here\n", cx);
    window.press(KEY, cx);
    wait_until(cx, |cx| window.transient_open(cx));
    window.type_input("andrea", cx);
    wait_until(cx, |cx| {
        cx.executor().advance_clock(TYPING_DELAY);
        window.picker_labels(cx) == ["Andrea was here"]
    });
    window.press("secondary-enter", cx);
    wait_for_results(&window, "[Untitled]\n  2: Andrea was here\n", cx);
    window.press("enter", cx);
    wait_until(cx, |cx| {
        selections(&window, cx)
            .iter()
            .any(|(_, anchor, caret)| (*anchor, *caret) == (6, 12))
    });
}
