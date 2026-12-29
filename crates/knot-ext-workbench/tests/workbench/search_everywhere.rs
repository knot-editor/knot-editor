//! The bundled Search Everywhere package, driven from its key in a window over a
//! temporary tree.
use gpui::TestAppContext;

use super::bundled::only;
use super::projects::file_uri;
use knot::test_support::{TestProduct, TestWindow, wait_until, wait_until_eq};

const KEY: &str = if cfg!(target_os = "macos") {
    "secondary-p"
} else {
    "ctrl-p"
};

#[gpui::test]
fn the_key_lists_matching_files_and_enter_opens_the_highlighted_one(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(directory.path().join("src/ui")).unwrap();
    std::fs::write(directory.path().join("src/main.rs"), "fn main() {}").unwrap();
    std::fs::write(directory.path().join("src/ui/button.rs"), "struct Button;").unwrap();
    std::fs::write(directory.path().join("README.md"), "# readme").unwrap();

    let product = TestProduct::launch(
        only(&["@knot/search-everywhere", "@knot/welcome", "@knot/projects"]),
        cx,
    );
    let window = product.active_window(cx);
    window.set_roots(&[&file_uri(directory.path())], cx);

    window.press(KEY, cx);
    wait_until(cx, |cx| window.transient_open(cx));
    window.type_input("butt", cx);
    // Enter right after typing waits for the rows answering the query.
    window.press("enter", cx);
    wait_until(cx, |cx| {
        !window.transient_open(cx) && window.document_texts(cx) == ["struct Button;".to_owned()]
    });
}

#[gpui::test]
fn files_of_every_root_are_ranked_as_one_list(cx: &mut TestAppContext) {
    let first = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(first.path().join("button")).unwrap();
    std::fs::write(first.path().join("button/readme.md"), "# readme").unwrap();
    let second = tempfile::tempdir().unwrap();
    std::fs::write(second.path().join("button.rs"), "struct Button;").unwrap();

    let product = TestProduct::launch(
        only(&["@knot/search-everywhere", "@knot/welcome", "@knot/projects"]),
        cx,
    );
    let window = product.active_window(cx);
    window.set_roots(&[&file_uri(first.path()), &file_uri(second.path())], cx);

    window.press(KEY, cx);
    wait_until(cx, |cx| window.transient_open(cx));
    window.type_input("butt", cx);
    // The name match in the second root outranks the directory match in the
    // first.
    wait_until(cx, |cx| {
        window.picker_labels(cx) == ["button.rs", "readme.md"]
    });
    window.press("enter", cx);
    wait_until(cx, |cx| {
        !window.transient_open(cx) && window.document_texts(cx) == ["struct Button;".to_owned()]
    });
}

#[gpui::test]
fn the_key_then_enter_returns_to_the_previous_file(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(directory.path().join("first.rs"), "first").unwrap();
    std::fs::write(directory.path().join("second.rs"), "second").unwrap();

    let product = TestProduct::launch(
        only(&["@knot/search-everywhere", "@knot/welcome", "@knot/projects"]),
        cx,
    );
    let window = product.active_window(cx);
    window.set_roots(&[&file_uri(directory.path())], cx);
    window.open_path(&directory.path().join("first.rs"), cx);
    window.open_path(&directory.path().join("second.rs"), cx);

    window.press(KEY, cx);
    wait_until(cx, |cx| window.transient_open(cx));
    // The current file is left out, so the first row is the previous one.
    wait_until(cx, |cx| {
        window.picker_labels(cx).first().map(String::as_str) == Some("first.rs")
    });
    window.press("enter", cx);
    wait_until(cx, |cx| !window.transient_open(cx));

    // First is now current, so the list leads with second.
    window.press(KEY, cx);
    wait_until(cx, |cx| {
        window.picker_labels(cx).first().map(String::as_str) == Some("second.rs")
    });
}

#[gpui::test]
fn ctrl_g_previews_and_keeps_a_typed_line_in_the_editor(cx: &mut TestAppContext) {
    let product = TestProduct::start(
        only(&["@knot/search-everywhere", "@knot/welcome", "@knot/projects"]),
        cx,
    );
    let editor = product.windowed_editor("one\ntwo\nthree é\nfour\n", cx);
    let target = "one\ntwo\nthree ".len();
    // The picker keeps the package's command waiting, so keys go in unsettled
    // and the test waits for what each one shows.

    editor.press_unsettled("<c-g>", cx);
    wait_until(cx, |cx| editor.transient_open(cx));
    editor.type_input("3:7", cx);
    // The caret moves while typing, after "three ".
    wait_until_eq(cx, |cx| editor.caret(cx), target);
    // Accepting restores the original caret before it jumps, so let the command
    // finish.
    editor.press("<cr>", cx);
    assert!(!editor.transient_open(cx));
    assert_eq!(editor.caret(cx), target);

    // Escape after a preview restores the caret.
    editor.press_unsettled("<c-g>", cx);
    wait_until(cx, |cx| editor.transient_open(cx));
    editor.type_input("1", cx);
    wait_until_eq(cx, |cx| editor.caret(cx), 0);
    editor.press_unsettled("<esc>", cx);
    wait_until(cx, |cx| {
        !editor.transient_open(cx) && editor.caret(cx) == target
    });
}

#[gpui::test]
fn a_bare_line_in_the_files_tab_previews_and_escape_restores(cx: &mut TestAppContext) {
    let product = TestProduct::start(
        only(&["@knot/search-everywhere", "@knot/welcome", "@knot/projects"]),
        cx,
    );
    let editor = product.windowed_editor("one\ntwo\nthree\n", cx);

    editor.press_unsettled(PICKER_KEYSTROKE, cx);
    wait_until(cx, |cx| editor.transient_open(cx));
    editor.type_input(":2", cx);
    wait_until_eq(cx, |cx| editor.caret(cx), "one\n".len());
    editor.press_unsettled("<esc>", cx);
    wait_until(cx, |cx| !editor.transient_open(cx) && editor.caret(cx) == 0);
}

const PICKER_KEYSTROKE: &str = if cfg!(target_os = "macos") {
    "<d-p>"
} else {
    "<c-p>"
};

const RECENT_KEY: &str = if cfg!(target_os = "macos") {
    "secondary-e"
} else {
    "ctrl-e"
};

#[gpui::test]
fn open_recent_lists_active_files_newest_first_and_drops_deleted_ones(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    for name in ["first.rs", "second.rs", "third.rs"] {
        std::fs::write(directory.path().join(name), name).unwrap();
    }

    let product = TestProduct::launch(
        only(&["@knot/search-everywhere", "@knot/welcome", "@knot/projects"]),
        cx,
    );
    product.watch_files(cx);
    let window = product.active_window(cx);
    window.set_roots(&[&file_uri(directory.path())], cx);
    for name in ["first.rs", "second.rs", "third.rs"] {
        window.open_path(&directory.path().join(name), cx);
    }
    std::fs::remove_file(directory.path().join("second.rs")).unwrap();

    // The workspace index learns of the deletion from the file watcher, so
    // reopen the list until it no longer confirms the file. The current file
    // leads.
    wait_until(cx, |cx| {
        window.press(RECENT_KEY, cx);
        let listed =
            window.transient_open(cx) && window.picker_labels(cx) == ["third.rs", "first.rs"];
        if !listed && window.transient_open(cx) {
            window.press("escape", cx);
        }
        listed
    });
    window.press("down", cx);
    window.press("enter", cx);
    wait_until(cx, |cx| {
        !window.transient_open(cx) && window.document_texts(cx).contains(&"first.rs".to_owned())
    });
}

const RECENT_ALL_KEY: &str = if cfg!(target_os = "macos") {
    "secondary-shift-e"
} else {
    "ctrl-shift-e"
};

#[gpui::test]
fn open_recent_keys_start_on_this_project_and_all_projects(cx: &mut TestAppContext) {
    let project = tempfile::tempdir().unwrap();
    let elsewhere = tempfile::tempdir().unwrap();
    std::fs::write(project.path().join("inside.rs"), "inside").unwrap();
    std::fs::write(elsewhere.path().join("outside.rs"), "outside").unwrap();

    let product = TestProduct::launch(
        only(&["@knot/search-everywhere", "@knot/welcome", "@knot/projects"]),
        cx,
    );
    product.watch_files(cx);
    let window = product.active_window(cx);
    window.set_roots(&[&file_uri(project.path())], cx);
    window.open_path(&elsewhere.path().join("outside.rs"), cx);
    window.open_path(&project.path().join("inside.rs"), cx);

    wait_until(cx, |cx| {
        window.press(RECENT_KEY, cx);
        let listed = window.transient_open(cx) && window.picker_labels(cx) == ["inside.rs"];
        if !listed && window.transient_open(cx) {
            window.press("escape", cx);
        }
        listed
    });
    window.press("escape", cx);
    wait_until(cx, |cx| {
        window.press(RECENT_ALL_KEY, cx);
        let listed =
            window.transient_open(cx) && window.picker_labels(cx) == ["inside.rs", "outside.rs"];
        if !listed && window.transient_open(cx) {
            window.press("escape", cx);
        }
        listed
    });
}

/// Go to File plus a package that calls its three list providers.
fn with_consumer() -> &'static [knot_bundled::BundledSource] {
    const MANIFEST: &str = r#"{
  "name": "@knot/list-consumer",
  "apiVersion": 1,
  "version": "0.1.0",
  "main": "dist/main.js",
  "requires": ["@knot/search-everywhere"],
}"#;
    const MAIN: &str = r#"
import { workspace } from "@knot/search-everywhere";
import { commands, workbench } from "knot";
const call = async (list, query) => (await workspace.client())[list](query);
await commands.register("lists.files", async () => {
  await workbench.writeClipboardText(JSON.stringify(await call("files", "butt")));
});
await commands.register("lists.buffers", async () => {
  await workbench.writeClipboardText(JSON.stringify(await call("buffers", "")));
});
await commands.register("lists.actions", async () => {
  await workbench.writeClipboardText(JSON.stringify(await call("actions", "open rec")));
});
await commands.register("lists.keyworded", async () => {}, {
  title: "Zebra Crossing",
  keywords: ["giraffe"],
});
await commands.register("lists.keyword", async () => {
  await workbench.writeClipboardText(JSON.stringify(await call("actions", "giraffe")));
});
"#;
    let mut packages =
        only(&["@knot/search-everywhere", "@knot/welcome", "@knot/projects"]).to_vec();
    packages.push(knot_bundled::BundledSource {
        manifest: MANIFEST,
        data: &[],
        assets: &[],
        sources: &[("dist/main.js", MAIN)],
    });
    Box::leak(packages.into_boxed_slice())
}

fn rows_of(command: &str, window: &TestWindow, cx: &mut TestAppContext) -> Vec<serde_json::Value> {
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(String::new()));
    assert_eq!(
        window.run_command(command, cx),
        knot::test_support::CommandOutcome::Completed
    );
    let text = cx.read(|cx| cx.read_from_clipboard().unwrap().text().unwrap());
    serde_json::from_str(&text).unwrap()
}

#[gpui::test]
fn the_lists_are_offered_to_other_packages_with_plain_row_ids(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(directory.path().join("src/ui")).unwrap();
    std::fs::write(directory.path().join("src/ui/button.rs"), "struct Button;").unwrap();
    std::fs::write(directory.path().join("README.md"), "# readme").unwrap();

    let product = TestProduct::launch(with_consumer(), cx);
    let window = product.active_window(cx);
    window.set_roots(&[&file_uri(directory.path())], cx);
    window.open_path(&directory.path().join("README.md"), cx);

    let files = rows_of("lists.files", &window, cx);
    let uri = file_uri(&directory.path().join("src/ui/button.rs"));
    assert_eq!(files.len(), 1);
    assert_eq!(files[0]["id"], uri.as_str());
    assert_eq!(files[0]["label"], "button.rs");
    assert_eq!(files[0]["description"], "src/ui");

    let buffers = rows_of("lists.buffers", &window, cx);
    assert_eq!(buffers.len(), 1);
    assert_eq!(buffers[0]["label"], "README.md");
    assert!(!buffers[0]["id"].as_str().unwrap().contains(':'));

    let actions = rows_of("lists.actions", &window, cx);
    let recent = actions
        .iter()
        .find(|row| row["id"] == "workspace.open-recent")
        .expect("the Open Recent action is listed");
    assert_eq!(recent["label"], "Open Recent…");

    let keyword = rows_of("lists.keyword", &window, cx);
    assert_eq!(keyword.len(), 1);
    assert_eq!(keyword[0]["id"], "lists.keyworded");
    assert_eq!(keyword[0]["label"], "Zebra Crossing");
    assert!(
        keyword[0]["labelMatches"]
            .as_array()
            .is_none_or(|ranges| ranges.is_empty())
    );
}

const EVERYWHERE: &str = "workspace.search-everywhere";

fn packages() -> &'static [knot_bundled::BundledSource] {
    only(&["@knot/search-everywhere", "@knot/welcome", "@knot/projects"])
}

/// Wait for the open picker to list `labels`.
#[track_caller]
fn wait_for_rows(window: &TestWindow, labels: &[&str], cx: &mut TestAppContext) {
    wait_until_eq(cx, |cx| window.picker_labels(cx), labels);
}

/// A tree of `names`, each holding its own name, open as the roots of a new
/// product's window.
fn with_files(
    names: &[&str],
    post_init: &str,
    cx: &mut TestAppContext,
) -> (tempfile::TempDir, TestProduct, TestWindow) {
    let directory = tempfile::tempdir().unwrap();
    for name in names {
        std::fs::write(directory.path().join(name), name).unwrap();
    }
    let product = TestProduct::launch_with_post_init(packages(), post_init, cx);
    let window = product.active_window(cx);
    window.set_roots(&[&file_uri(directory.path())], cx);
    (directory, product, window)
}

#[gpui::test]
fn typing_in_search_everywhere_lists_matching_files_then_actions(cx: &mut TestAppContext) {
    let post_init = r#"import { commands } from "knot";
await commands.register("demo.zebra", async () => {}, { title: "Zebra Action" });
"#;
    let (_directory, _product, window) = with_files(&["zebra.rs", "other.rs"], post_init, cx);
    let command = window.start_command(EVERYWHERE, cx);
    wait_until(cx, |cx| window.transient_open(cx));
    window.type_input("zebra", cx);
    wait_for_rows(&window, &["zebra.rs", "Zebra Action"], cx);
    window.press("escape", cx);
    command.finish(cx);
}

#[gpui::test]
fn go_to_buffer_matches_on_the_title_and_enter_shows_the_document(cx: &mut TestAppContext) {
    let (directory, _product, window) = with_files(&["one.rs", "two.rs"], "", cx);
    window.open_path(&directory.path().join("one.rs"), cx);
    window.open_path(&directory.path().join("two.rs"), cx);

    let command = window.start_command("workspace.go-to-buffer", cx);
    wait_for_rows(&window, &["one.rs", "two.rs"], cx);
    window.type_input("one", cx);
    wait_for_rows(&window, &["one.rs"], cx);
    window.press("enter", cx);
    command.finish(cx);
    wait_until(cx, |cx| window.editor_focused(cx));
    // The first file's document is the current one again, so it is listed last.
    let command = window.start_command("workspace.go-to-buffer", cx);
    wait_until(cx, |cx| window.transient_open(cx));
    // The restored query is selected, so this clears it.
    window.press("backspace", cx);
    wait_for_rows(&window, &["two.rs", "one.rs"], cx);
    window.press("escape", cx);
    command.finish(cx);
}

#[gpui::test]
fn the_all_tab_lists_open_buffers_then_the_other_files(cx: &mut TestAppContext) {
    let (directory, _product, window) = with_files(&["a.rs", "b.rs", "c.rs"], "", cx);
    window.open_path(&directory.path().join("c.rs"), cx);
    window.open_path(&directory.path().join("b.rs"), cx);

    let command = window.start_command(EVERYWHERE, cx);
    wait_for_rows(&window, &["c.rs", "b.rs", "a.rs"], cx);
    window.press("escape", cx);
    command.finish(cx);
}

#[gpui::test]
fn recent_files_matching_the_query_lead_the_files(cx: &mut TestAppContext) {
    let (directory, _product, window) = with_files(&["a.rs", "b.rs", "c.rs"], "", cx);
    window.open_path(&directory.path().join("b.rs"), cx);
    window.open_path(&directory.path().join("c.rs"), cx);

    window.press(KEY, cx);
    wait_until(cx, |cx| window.transient_open(cx));
    window.type_input("rs", cx);
    wait_for_rows(&window, &["b.rs", "a.rs", "c.rs"], cx);
}

#[gpui::test]
fn choosing_a_buffer_or_file_with_a_line_goes_there_clamped_to_the_text(cx: &mut TestAppContext) {
    let product = TestProduct::start(packages(), cx);
    let editor = product.windowed_editor("ab\ncd\nef", cx);
    let window = editor.window(cx);

    let command = window.start_command(EVERYWHERE, cx);
    wait_until(cx, |cx| window.transient_open(cx));
    window.type_input(":2", cx);
    wait_until_eq(cx, |cx| editor.caret(cx), 3);
    window.press("escape", cx);
    command.finish(cx);
    assert_eq!(editor.caret(cx), 0);

    let title = editor.active_title(cx);
    let command = window.start_command(EVERYWHERE, cx);
    wait_until(cx, |cx| window.transient_open(cx));
    window.type_input(&format!("{title}:99"), cx);
    wait_for_rows(&window, &[&title], cx);
    window.press("enter", cx);
    command.finish(cx);
    wait_until_eq(cx, |cx| editor.caret(cx), 6);
}

#[gpui::test]
fn go_to_line_clamps_a_line_past_the_end(cx: &mut TestAppContext) {
    let product = TestProduct::start(packages(), cx);
    let editor = product.windowed_editor("one\ntwo\n", cx);
    let window = editor.window(cx);

    let command = window.start_command("editor.go-to-line", cx);
    wait_until(cx, |cx| window.transient_open(cx));
    window.type_input("99:2", cx);
    wait_for_rows(&window, &["Go to line 3, character 1"], cx);
    window.press("enter", cx);
    command.finish(cx);
    wait_until_eq(cx, |cx| editor.caret(cx), "one\ntwo\n".len());
}

#[gpui::test]
fn a_query_that_is_not_a_location_restores_the_caret_and_shows_the_usage(cx: &mut TestAppContext) {
    let product = TestProduct::start(packages(), cx);
    let editor = product.windowed_editor("one\ntwo\nthree\n", cx);
    let window = editor.window(cx);

    let command = window.start_command("editor.go-to-line", cx);
    wait_for_rows(&window, &["1 of 4 lines"], cx);
    window.type_input("3", cx);
    wait_until_eq(cx, |cx| editor.caret(cx), "one\ntwo\n".len());
    window.type_input("x", cx);
    wait_for_rows(&window, &["1 of 4 lines"], cx);
    assert_eq!(editor.caret(cx), 0);
    window.press("escape", cx);
    command.finish(cx);
}

#[gpui::test]
fn deleting_the_colon_of_a_typed_line_goes_back_to_the_files(cx: &mut TestAppContext) {
    let (_directory, _product, window) = with_files(&["a.rs"], "", cx);
    window.new_document(cx);
    let command = window.start_command("workspace.go-to-file", cx);
    wait_for_rows(&window, &["a.rs"], cx);
    window.type_input(":1", cx);
    wait_for_rows(&window, &["Go to line 1"], cx);
    window.press("backspace", cx);
    window.press("backspace", cx);
    wait_for_rows(&window, &["a.rs"], cx);
    window.press("escape", cx);
    command.finish(cx);
}

const SYMBOLS: &str = r#"import { languages } from "knot";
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

const FUNCTIONS: &str = "fn area() {}\nfn name() {}\nfn main() {}\n";

#[gpui::test]
fn symbols_match_on_their_names_and_an_at_sign_lists_them_from_any_tab(cx: &mut TestAppContext) {
    let product = TestProduct::start_with_post_init(packages(), Some(SYMBOLS), cx);
    let editor = product.windowed_editor(FUNCTIONS, cx);
    editor.set_language("rust", cx);
    let window = editor.window(cx);

    let command = window.start_command("editor.go-to-symbol", cx);
    wait_for_rows(&window, &["area", "name", "main"], cx);
    window.type_input("are", cx);
    wait_for_rows(&window, &["area"], cx);
    window.press("escape", cx);
    command.finish(cx);

    let command = window.start_command("workspace.go-to-buffer", cx);
    wait_until(cx, |cx| window.transient_open(cx));
    window.type_input("@mai", cx);
    wait_for_rows(&window, &["main"], cx);
    window.press("escape", cx);
    command.finish(cx);
}

#[gpui::test]
fn a_highlighted_symbol_is_previewed_and_enter_keeps_it(cx: &mut TestAppContext) {
    let product = TestProduct::start_with_post_init(packages(), Some(SYMBOLS), cx);
    let editor = product.windowed_editor(FUNCTIONS, cx);
    editor.set_language("rust", cx);
    let window = editor.window(cx);
    let name = FUNCTIONS.find("name").unwrap();

    let command = window.start_command("editor.go-to-symbol", cx);
    wait_for_rows(&window, &["area", "name", "main"], cx);
    window.press("down", cx);
    wait_until_eq(cx, |cx| editor.caret(cx), name);
    window.press("escape", cx);
    command.finish(cx);
    wait_until_eq(cx, |cx| editor.caret(cx), 0);

    let command = window.start_command("editor.go-to-symbol", cx);
    wait_for_rows(&window, &["area", "name", "main"], cx);
    window.press("down", cx);
    window.press("enter", cx);
    command.finish(cx);
    wait_until_eq(cx, |cx| editor.caret(cx), name);
}
