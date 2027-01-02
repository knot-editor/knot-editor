//! The bundled explorer, browsing the roots of a window in the launched product.
use knot::test_support::settle;
use std::path::Path;

use gpui::TestAppContext;

use super::bundled::only;
use super::projects::file_uri;
use knot::test_support::{
    CommandOutcome, TestProduct, TestTree, TestWindow, wait_until, wait_until_eq,
};

const VIEW: &str = "builtin.explorer";

fn write(directory: &Path, path: &str, text: &str) {
    let path = directory.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// Two roots, `app` and `lib`, under a temporary directory.
fn fixture() -> tempfile::TempDir {
    let directory = tempfile::tempdir().unwrap();
    write(directory.path(), "app/src/main.rs", "fn main() {}");
    write(directory.path(), "app/src/a10.rs", "a10");
    write(directory.path(), "app/src/a9.rs", "a9");
    write(directory.path(), "app/docs/guide.md", "guide");
    write(directory.path(), "app/README.md", "readme");
    write(directory.path(), "lib/lib.rs", "lib");
    directory
}

struct Explorer {
    product: TestProduct,
    window: TestWindow,
    tree: TestTree,
}

impl Explorer {
    fn start(roots: &[&Path], cx: &mut TestAppContext) -> Self {
        Self::over(
            TestProduct::launch(only(&["@knot/explorer"]), cx),
            roots,
            cx,
        )
    }

    /// Start with a native window, for a test that edits a row in place or
    /// answers a native prompt.
    fn start_windowed(roots: &[&Path], cx: &mut TestAppContext) -> Self {
        Self::over(
            TestProduct::launch_windowed(only(&["@knot/explorer"]), cx),
            roots,
            cx,
        )
    }

    fn over(product: TestProduct, roots: &[&Path], cx: &mut TestAppContext) -> Self {
        let window = product.active_window(cx);
        let uris = roots.iter().map(|root| file_uri(root)).collect::<Vec<_>>();
        window.set_roots(&uris.iter().map(String::as_str).collect::<Vec<_>>(), cx);
        let tree = window.tree(VIEW, cx);
        Self {
            product,
            window,
            tree,
        }
    }

    #[track_caller]
    fn wait_for_labels(&self, labels: &[&str], cx: &mut TestAppContext) {
        wait_until_eq(cx, |cx| self.tree.labels(cx), labels);
    }
}

#[gpui::test]
fn every_root_is_a_row_with_folders_before_files_in_natural_order(cx: &mut TestAppContext) {
    let directory = fixture();
    let explorer = Explorer::start(
        &[&directory.path().join("app"), &directory.path().join("lib")],
        cx,
    );
    explorer.wait_for_labels(&["app", "docs", "src", "README.md", "lib", "lib.rs"], cx);
    explorer.tree.gesture("src", "click", cx);
    explorer.wait_for_labels(
        &[
            "app",
            "docs",
            "src",
            "a9.rs",
            "a10.rs",
            "main.rs",
            "README.md",
            "lib",
            "lib.rs",
        ],
        cx,
    );
}

#[gpui::test]
fn a_window_without_roots_shows_an_open_folder_row(cx: &mut TestAppContext) {
    let product = TestProduct::launch(only(&["@knot/explorer"]), cx);
    let window = product.active_window(cx);
    let tree = window.tree(VIEW, cx);
    wait_until_eq(cx, |cx| tree.labels(cx), ["Open Folder…"]);
}

#[gpui::test]
fn click_previews_and_middle_click_open_tabs_keeping_focus_and_double_click_or_enter_focus_them(
    cx: &mut TestAppContext,
) {
    let directory = fixture();
    let explorer = Explorer::start(&[&directory.path().join("app")], cx);
    explorer.wait_for_labels(&["app", "docs", "src", "README.md"], cx);
    let (window, tree) = (&explorer.window, &explorer.tree);

    tree.gesture("README.md", "click", cx);
    wait_until(cx, |cx| {
        window.document_tabs(cx) == [("README.md".to_owned(), true)]
    });
    assert!(tree.is_focused(cx), "a click keeps the explorer focused");

    tree.gesture("README.md", "doubleClick", cx);
    wait_until(cx, |cx| {
        window.document_tabs(cx) == [("README.md".to_owned(), false)]
    });
    assert!(
        window.editor_focused(cx),
        "a double click moves focus to the editor"
    );

    // A right click opens nothing.
    tree.gesture("docs", "click", cx);
    explorer.wait_for_labels(&["app", "docs", "guide.md", "src", "README.md"], cx);
    tree.focus(cx);
    tree.gesture("guide.md", "rightClick", cx);
    settle(cx);
    assert_eq!(window.document_tabs(cx).len(), 1);

    // A middle click opens a regular tab and leaves the explorer focused.
    tree.focus(cx);
    tree.gesture("guide.md", "middleClick", cx);
    wait_until_eq(cx, |cx| window.document_tabs(cx).len(), 2);
    assert_eq!(window.document_tabs(cx)[1], ("guide.md".to_owned(), false));
    assert!(
        tree.is_focused(cx),
        "a middle click keeps the explorer focused"
    );

    // Enter opens a regular tab and moves focus to it.
    tree.gesture("src", "click", cx);
    explorer.wait_for_labels(
        &[
            "app",
            "docs",
            "guide.md",
            "src",
            "a9.rs",
            "a10.rs",
            "main.rs",
            "README.md",
        ],
        cx,
    );
    tree.gesture("main.rs", "enter", cx);
    wait_until_eq(cx, |cx| window.document_tabs(cx).len(), 3);
    assert_eq!(window.document_tabs(cx)[2], ("main.rs".to_owned(), false));
    assert!(window.editor_focused(cx));
}

#[gpui::test]
fn files_created_outside_the_editor_appear_in_loaded_folders(cx: &mut TestAppContext) {
    let directory = fixture();
    let product = TestProduct::launch(only(&["@knot/explorer"]), cx);
    product.watch_files(cx);
    let explorer = Explorer::over(product, &[&directory.path().join("app")], cx);
    explorer.wait_for_labels(&["app", "docs", "src", "README.md"], cx);
    explorer.tree.gesture("docs", "click", cx);
    explorer.wait_for_labels(&["app", "docs", "guide.md", "src", "README.md"], cx);

    // The operating system watch of the expanded folder starts in the
    // background and reports nothing before it exists, so rewrite the file
    // until the explorer notices it.
    wait_until(cx, |cx| {
        write(directory.path(), "app/docs/new.md", "new");
        explorer.tree.labels(cx) == ["app", "docs", "guide.md", "new.md", "src", "README.md"]
    });
    std::fs::remove_file(directory.path().join("app/docs/guide.md")).unwrap();
    explorer.wait_for_labels(&["app", "docs", "new.md", "src", "README.md"], cx);
    write(directory.path(), "app/top.txt", "top");
    explorer.wait_for_labels(
        &["app", "docs", "new.md", "src", "README.md", "top.txt"],
        cx,
    );
}

#[gpui::test]
fn ignored_entries_are_dimmed_until_the_toggle_hides_them(cx: &mut TestAppContext) {
    let directory = fixture();
    write(directory.path(), "app/.gitignore", "scratch.txt\n");
    write(directory.path(), "app/scratch.txt", "scratch");
    std::fs::create_dir(directory.path().join("app/.git")).unwrap();
    let explorer = Explorer::start(&[&directory.path().join("app")], cx);
    explorer.wait_for_labels(
        &[
            "app",
            "docs",
            "src",
            ".gitignore",
            "README.md",
            "scratch.txt",
        ],
        cx,
    );
    let scratch = explorer.tree.row_id("scratch.txt", cx).unwrap();
    let readme = explorer.tree.row_id("README.md", cx).unwrap();
    assert!(explorer.tree.is_muted(&scratch, cx));
    assert!(!explorer.tree.is_muted(&readme, cx));

    assert_eq!(
        explorer.window.run_command("explorer.toggle-ignored", cx),
        CommandOutcome::Completed
    );
    explorer.wait_for_labels(&["app", "docs", "src", ".gitignore", "README.md"], cx);
    assert_eq!(
        explorer.window.run_command("explorer.toggle-ignored", cx),
        CommandOutcome::Completed
    );
    explorer.wait_for_labels(
        &[
            "app",
            "docs",
            "src",
            ".gitignore",
            "README.md",
            "scratch.txt",
        ],
        cx,
    );
}

/// The fixture with a chain of folders, `app/lib/main/java`, each holding only
/// the next.
fn chain_fixture() -> tempfile::TempDir {
    let directory = fixture();
    write(directory.path(), "app/lib/main/java/App.java", "app");
    write(directory.path(), "app/lib/main/java/Util.java", "util");
    directory
}

#[gpui::test]
fn a_chain_of_single_folders_is_one_row_and_reveal_reaches_below_it(cx: &mut TestAppContext) {
    let directory = chain_fixture();
    let explorer = Explorer::start(&[&directory.path().join("app")], cx);
    explorer.wait_for_labels(&["app", "docs", "lib/main/java", "src", "README.md"], cx);

    explorer
        .window
        .open_path(&directory.path().join("app/lib/main/java/Util.java"), cx);
    wait_until(cx, |cx| {
        explorer.tree.selected(cx).as_deref() == Some("Util.java")
    });
    assert_eq!(
        explorer.tree.labels(cx),
        [
            "app",
            "docs",
            "lib/main/java",
            "App.java",
            "Util.java",
            "src",
            "README.md"
        ]
    );
}

#[gpui::test]
fn a_file_created_inside_a_chain_splits_its_row(cx: &mut TestAppContext) {
    let directory = chain_fixture();
    let product = TestProduct::launch(only(&["@knot/explorer"]), cx);
    product.watch_files(cx);
    let explorer = Explorer::over(product, &[&directory.path().join("app")], cx);
    explorer.wait_for_labels(&["app", "docs", "lib/main/java", "src", "README.md"], cx);

    // The operating system watch starts in the background, so rewrite the file
    // until the explorer notices it.
    wait_until(cx, |cx| {
        write(directory.path(), "app/lib/main/build.gradle", "build");
        explorer.tree.labels(cx) == ["app", "docs", "lib/main", "src", "README.md"]
    });
    explorer.tree.gesture("lib/main", "click", cx);
    explorer.wait_for_labels(
        &[
            "app",
            "docs",
            "lib/main",
            "java",
            "build.gradle",
            "src",
            "README.md",
        ],
        cx,
    );
}

#[gpui::test]
fn an_ignored_folder_ends_a_chain(cx: &mut TestAppContext) {
    let directory = chain_fixture();
    write(directory.path(), "app/.gitignore", "java/\n");
    std::fs::create_dir(directory.path().join("app/.git")).unwrap();
    let explorer = Explorer::start(&[&directory.path().join("app")], cx);
    explorer.wait_for_labels(
        &["app", "docs", "lib/main", "src", ".gitignore", "README.md"],
        cx,
    );
}

#[gpui::test]
fn hidden_entries_do_not_split_a_chain_and_nothing_joins_with_the_setting_off(
    cx: &mut TestAppContext,
) {
    let directory = chain_fixture();
    write(directory.path(), "app/lib/main/notes.log", "notes");
    write(directory.path(), "app/.gitignore", "notes.log\n");
    std::fs::create_dir(directory.path().join("app/.git")).unwrap();
    let explorer = Explorer::start(&[&directory.path().join("app")], cx);
    explorer.wait_for_labels(
        &["app", "docs", "lib/main", "src", ".gitignore", "README.md"],
        cx,
    );

    explorer
        .product
        .set_setting("explorer.showIgnored", false.into(), cx);
    explorer.wait_for_labels(
        &[
            "app",
            "docs",
            "lib/main/java",
            "src",
            ".gitignore",
            "README.md",
        ],
        cx,
    );
    explorer
        .product
        .set_setting("explorer.compactFolders", false.into(), cx);
    explorer.wait_for_labels(
        &["app", "docs", "lib", "src", ".gitignore", "README.md"],
        cx,
    );
}

#[gpui::test]
fn show_folders_separately_splits_a_joined_row_and_compact_folders_joins_it_again(
    cx: &mut TestAppContext,
) {
    let directory = chain_fixture();
    let explorer = Explorer::start(&[&directory.path().join("app")], cx);
    explorer.wait_for_labels(&["app", "docs", "lib/main/java", "src", "README.md"], cx);

    let joined = explorer.tree.row_id("lib/main/java", cx).unwrap();
    explorer.tree.invoke(&joined, "explorer.split-chain", cx);
    explorer.wait_for_labels(&["app", "docs", "lib", "src", "README.md"], cx);

    let lib = explorer.tree.row_id("lib", cx).unwrap();
    explorer.tree.invoke(&lib, "explorer.join-chain", cx);
    explorer.wait_for_labels(&["app", "docs", "lib/main/java", "src", "README.md"], cx);
}

#[gpui::test]
fn new_file_on_a_joined_row_creates_the_file_in_the_deepest_folder(cx: &mut TestAppContext) {
    let directory = chain_fixture();
    let explorer = Explorer::start_windowed(&[&directory.path().join("app")], cx);
    explorer.wait_for_labels(&["app", "docs", "lib/main/java", "src", "README.md"], cx);
    explorer.tree.gesture("lib/main/java", "click", cx);
    let command = start_edit(&explorer, "explorer.new-file", cx);
    explorer.window.type_input("Main.java", cx);
    wait_until(cx, |cx| explorer.tree.edit_message(cx).is_none());
    explorer.window.press("enter", cx);
    assert_eq!(command.finish(cx), CommandOutcome::Completed);
    assert!(
        directory
            .path()
            .join("app/lib/main/java/Main.java")
            .is_file()
    );
    wait_until(cx, |cx| {
        explorer.tree.selected(cx).as_deref() == Some("Main.java")
    });
}

#[gpui::test]
fn the_active_file_is_revealed_automatically_and_on_command(cx: &mut TestAppContext) {
    let directory = fixture();
    let explorer = Explorer::start(&[&directory.path().join("app")], cx);
    explorer.wait_for_labels(&["app", "docs", "src", "README.md"], cx);
    let (window, tree) = (&explorer.window, &explorer.tree);

    window.open_path(&directory.path().join("app/src/main.rs"), cx);
    wait_until_eq(cx, |cx| tree.selected(cx), Some("main.rs".to_owned()));
    assert_eq!(
        tree.labels(cx),
        [
            "app",
            "docs",
            "src",
            "a9.rs",
            "a10.rs",
            "main.rs",
            "README.md"
        ]
    );

    // Moving the selection away and running the command brings it back.
    tree.gesture("README.md", "rightClick", cx);
    assert_eq!(tree.selected(cx).as_deref(), Some("README.md"));
    window.focus_document(cx);
    assert_eq!(
        window.run_command("explorer.reveal-active-file", cx),
        CommandOutcome::Completed
    );
    wait_until_eq(cx, |cx| tree.selected(cx), Some("main.rs".to_owned()));
    assert!(tree.is_focused(cx));

    // Alt+F1 runs it from the editor.
    tree.gesture("README.md", "rightClick", cx);
    window.focus_document(cx);
    window.press("alt-f1", cx);
    wait_until_eq(cx, |cx| tree.selected(cx), Some("main.rs".to_owned()));
}

#[gpui::test]
fn the_reveal_button_shows_only_while_auto_reveal_is_off_and_selects_the_active_file(
    cx: &mut TestAppContext,
) {
    let directory = fixture();
    let explorer = Explorer::start(&[&directory.path().join("app")], cx);
    explorer.wait_for_labels(&["app", "docs", "src", "README.md"], cx);
    let (window, tree) = (&explorer.window, &explorer.tree);
    const REVEAL: &str = "explorer.reveal-active-file";
    assert!(!tree.frame_commands(cx).contains(&REVEAL.to_owned()));

    explorer
        .product
        .set_setting("explorer.autoReveal", false.into(), cx);
    wait_until(cx, |cx| {
        tree.frame_commands(cx).contains(&REVEAL.to_owned())
    });
    window.open_path(&directory.path().join("app/src/main.rs"), cx);
    settle(cx);
    assert_ne!(tree.selected(cx).as_deref(), Some("main.rs"));

    // The button focuses the tree before it runs the command.
    tree.focus(cx);
    assert_eq!(window.run_command(REVEAL, cx), CommandOutcome::Completed);
    wait_until_eq(cx, |cx| tree.selected(cx), Some("main.rs".to_owned()));

    assert_eq!(
        window.run_command("explorer.toggle-auto-reveal", cx),
        CommandOutcome::Completed
    );
    wait_until(cx, |cx| {
        !tree.frame_commands(cx).contains(&REVEAL.to_owned())
    });
}

#[gpui::test]
fn toggle_explorer_hides_a_focused_explorer_and_shows_it_again(cx: &mut TestAppContext) {
    let directory = fixture();
    let explorer = Explorer::start(&[&directory.path().join("app")], cx);
    explorer.wait_for_labels(&["app", "docs", "src", "README.md"], cx);
    let tree = &explorer.tree;
    assert!(tree.is_attached(cx));
    tree.focus(cx);
    // Hiding the focused explorer closes the presentation the command was
    // captured on, so the command reports an invalid target.
    explorer.window.run_command("explorer.toggle", cx);
    assert!(!tree.is_attached(cx));
    assert_eq!(
        explorer.window.run_command("explorer.toggle", cx),
        CommandOutcome::Completed
    );
    assert!(tree.is_attached(cx) && tree.is_focused(cx));
    let _ = &explorer.product;
}

/// The tool window the layout shows in `slot`.
fn tool_in(layout: &serde_json::Value, slot: &str) -> Option<String> {
    layout["tools"]
        .as_array()?
        .iter()
        .find(|tool| tool["slot"] == slot && tool["shown"] == true)
        .and_then(|tool| tool["tool"].as_str().map(str::to_owned))
}

#[gpui::test]
fn the_explorer_is_an_ordinary_tool_for_layout_memory(cx: &mut TestAppContext) {
    let directory = fixture();
    let explorer = Explorer::start(&[&directory.path().join("app")], cx);
    explorer.wait_for_labels(&["app", "docs", "src", "README.md"], cx);
    let window = &explorer.window;
    assert_eq!(
        tool_in(&window.layout(cx), "leftTop").as_deref(),
        Some(VIEW),
        "the explorer starts in the left top slot"
    );

    window.move_tool(VIEW, "rightTop", cx);
    assert_eq!(
        tool_in(&window.layout(cx), "rightTop").as_deref(),
        Some(VIEW)
    );
    assert_eq!(tool_in(&window.layout(cx), "leftTop"), None);

    assert_eq!(
        window.run_command("workbench.reset-layout", cx),
        CommandOutcome::Completed
    );
    wait_until(cx, |cx| {
        tool_in(&window.layout(cx), "leftTop").as_deref() == Some(VIEW)
    });
}

/// Start `command` with the explorer focused and wait for its inline edit.
fn start_edit(
    explorer: &Explorer,
    command: &str,
    cx: &mut TestAppContext,
) -> knot::test_support::TestCommand {
    explorer.tree.focus(cx);
    let started = explorer.window.start_command(command, cx);
    wait_until(cx, |cx| explorer.tree.is_editing(cx));
    started
}

#[gpui::test]
fn new_file_creates_missing_folders_opens_a_tab_and_validates_the_name(cx: &mut TestAppContext) {
    let directory = fixture();
    let explorer = Explorer::start_windowed(&[&directory.path().join("app")], cx);
    explorer.wait_for_labels(&["app", "docs", "src", "README.md"], cx);
    let (window, tree) = (&explorer.window, &explorer.tree);
    tree.gesture("docs", "click", cx);
    explorer.wait_for_labels(&["app", "docs", "guide.md", "src", "README.md"], cx);

    // The new row is typed in place, first among the folder's children, and a
    // name that exists is refused.
    let command = start_edit(&explorer, "explorer.new-file", cx);
    assert_eq!(tree.edit_text(cx).as_deref(), Some(""));
    window.type_input("guide.md", cx);
    wait_until(cx, |cx| {
        tree.edit_message(cx).as_deref() == Some("guide.md already exists here")
    });
    window.press("enter", cx);
    assert!(tree.is_editing(cx), "the message blocks the commit");
    window.press("escape", cx);
    assert_eq!(command.finish(cx), CommandOutcome::Completed);
    assert!(!directory.path().join("app/docs/guide.md/x").exists());

    let command = start_edit(&explorer, "explorer.new-file", cx);
    window.type_input("deep/er/new.txt", cx);
    wait_until(cx, |cx| tree.edit_message(cx).is_none());
    window.press("enter", cx);
    assert_eq!(command.finish(cx), CommandOutcome::Completed);
    assert!(directory.path().join("app/docs/deep/er/new.txt").is_file());
    wait_until(cx, |cx| {
        window.document_tabs(cx) == [("new.txt".to_owned(), false)]
    });
    wait_until_eq(cx, |cx| tree.selected(cx), Some("new.txt".to_owned()));
    assert!(tree.labels(cx).contains(&"deep/er".to_owned()));
}

#[gpui::test]
fn new_folder_in_a_root_selects_the_folder(cx: &mut TestAppContext) {
    let directory = fixture();
    let explorer = Explorer::start_windowed(&[&directory.path().join("app")], cx);
    explorer.wait_for_labels(&["app", "docs", "src", "README.md"], cx);
    explorer.tree.gesture("app", "click", cx);
    let command = start_edit(&explorer, "explorer.new-folder", cx);
    explorer.window.type_input("assets", cx);
    explorer.window.press("enter", cx);
    assert_eq!(command.finish(cx), CommandOutcome::Completed);
    assert!(directory.path().join("app/assets").is_dir());
    wait_until(cx, |cx| {
        explorer.tree.selected(cx).as_deref() == Some("assets")
    });
    assert!(explorer.window.document_tabs(cx).is_empty());
}

#[gpui::test]
fn rename_selects_the_stem_and_open_documents_follow(cx: &mut TestAppContext) {
    let directory = fixture();
    let explorer = Explorer::start_windowed(&[&directory.path().join("app")], cx);
    explorer.wait_for_labels(&["app", "docs", "src", "README.md"], cx);
    let (window, tree) = (&explorer.window, &explorer.tree);
    window.open_path(&directory.path().join("app/README.md"), cx);
    wait_until_eq(cx, |cx| tree.selected(cx), Some("README.md".to_owned()));

    // F2 renames the selected row; typing replaces the stem only.
    tree.focus(cx);
    window.press("f2", cx);
    wait_until(cx, |cx| tree.is_editing(cx));
    assert_eq!(tree.edit_text(cx).as_deref(), Some("README.md"));
    window.type_input("NOTES", cx);
    assert_eq!(tree.edit_text(cx).as_deref(), Some("NOTES.md"));
    window.press("enter", cx);
    wait_until(cx, |_| directory.path().join("app/NOTES.md").is_file());
    assert!(!directory.path().join("app/README.md").exists());
    wait_until(cx, |cx| {
        window.document_tabs(cx) == [("NOTES.md".to_owned(), false)]
    });
    wait_until_eq(cx, |cx| tree.selected(cx), Some("NOTES.md".to_owned()));

    // A folder is selected whole, and an existing name is refused.
    tree.focus(cx);
    tree.gesture("src", "click", cx);
    tree.gesture("src", "rightClick", cx);
    window.press("f2", cx);
    wait_until(cx, |cx| tree.is_editing(cx));
    window.type_input("docs", cx);
    wait_until(cx, |cx| {
        tree.edit_message(cx).as_deref() == Some("docs already exists here")
    });
    window.press("escape", cx);
    wait_until(cx, |cx| !tree.is_editing(cx));
    assert!(directory.path().join("app/src").is_dir());
}

#[gpui::test]
fn delete_asks_first_then_moves_the_entry_to_the_trash(cx: &mut TestAppContext) {
    let directory = fixture();
    let explorer = Explorer::start_windowed(&[&directory.path().join("app")], cx);
    explorer.wait_for_labels(&["app", "docs", "src", "README.md"], cx);
    let (window, tree) = (&explorer.window, &explorer.tree);
    tree.gesture("README.md", "rightClick", cx);
    tree.focus(cx);

    window.press("delete", cx);
    wait_until(cx, |cx| cx.has_pending_prompt());
    cx.simulate_prompt_answer("Cancel");
    settle(cx);
    assert!(directory.path().join("app/README.md").exists());

    window.press("delete", cx);
    wait_until(cx, |cx| cx.has_pending_prompt());
    cx.simulate_prompt_answer("Move to Trash");
    wait_until(cx, |_| !directory.path().join("app/README.md").exists());
    explorer.wait_for_labels(&["app", "docs", "src"], cx);
}

#[gpui::test]
fn delete_without_confirmation_trashes_the_entry_without_asking(cx: &mut TestAppContext) {
    let directory = fixture();
    let explorer = Explorer::start_windowed(&[&directory.path().join("app")], cx);
    explorer.wait_for_labels(&["app", "docs", "src", "README.md"], cx);
    let (window, tree) = (&explorer.window, &explorer.tree);
    tree.gesture("README.md", "rightClick", cx);
    tree.focus(cx);

    window.press("shift-delete", cx);
    wait_until(cx, |_| !directory.path().join("app/README.md").exists());
    assert!(!cx.has_pending_prompt());
    explorer.wait_for_labels(&["app", "docs", "src"], cx);
}

#[gpui::test]
fn the_tab_menu_offers_file_actions_on_editor_tabs(cx: &mut TestAppContext) {
    let directory = fixture();
    let explorer = Explorer::start(&[&directory.path().join("app")], cx);
    explorer.wait_for_labels(&["app", "docs", "src", "README.md"], cx);
    explorer
        .window
        .open_path(&directory.path().join("app/src/main.rs"), cx);
    wait_until(cx, |cx| {
        explorer.window.document_tabs(cx).len() == 1 && !explorer.window.tab_menu(0, cx).is_empty()
    });
    let menu = explorer.window.tab_menu(0, cx);
    assert_eq!(menu.len(), 1, "the explorer contributes one group");
    assert_eq!(&menu[0][..1], ["Reveal in Explorer"]);
}

#[gpui::test]
fn tab_menu_items_act_on_the_clicked_tab_not_the_active_file(cx: &mut TestAppContext) {
    let directory = fixture();
    let explorer = Explorer::start(&[&directory.path().join("app")], cx);
    explorer.wait_for_labels(&["app", "docs", "src", "README.md"], cx);
    let (window, tree) = (&explorer.window, &explorer.tree);
    window.open_path(&directory.path().join("app/src/main.rs"), cx);
    window.open_path(&directory.path().join("app/README.md"), cx);
    wait_until_eq(cx, |cx| window.document_tabs(cx).len(), 2);

    // Focus the tree, so the clicked tab is unfocused: the items must still
    // read the clicked tab's document instead of the active file.
    tree.focus(cx);
    let main = platform_path(&directory.path().join("app/src/main.rs"));
    assert_eq!(
        window.run_tab_command(0, "file.copy-path", cx),
        CommandOutcome::Completed
    );
    assert_eq!(
        cx.read_from_clipboard().and_then(|item| item.text()),
        Some(main)
    );
    assert_eq!(
        window.run_tab_command(0, "file.copy-relative-path", cx),
        CommandOutcome::Completed
    );
    assert_eq!(
        cx.read_from_clipboard().and_then(|item| item.text()),
        Some("src/main.rs".to_owned())
    );

    // Revealing the clicked tab selects its file in the tree. The active
    // tab's own auto-reveal settles first, so it cannot land after this one.
    wait_until_eq(cx, |cx| tree.selected(cx), Some("README.md".to_owned()));
    assert_eq!(
        window.run_tab_command(0, "explorer.reveal-active-file", cx),
        CommandOutcome::Completed
    );
    wait_until_eq(cx, |cx| tree.selected(cx), Some("main.rs".to_owned()));
    assert!(tree.is_focused(cx));

    // Reveal in Finder opens the operating system's file manager, so the
    // automated check stops at its menu entry above; the manual check runs it.
}

#[gpui::test]
fn tab_menu_items_are_unavailable_on_untitled_documents(cx: &mut TestAppContext) {
    let directory = fixture();
    let explorer = Explorer::start(&[&directory.path().join("app")], cx);
    explorer.wait_for_labels(&["app", "docs", "src", "README.md"], cx);
    explorer.window.new_document(cx);
    wait_until_eq(cx, |cx| explorer.window.document_tabs(cx).len(), 1);
    for command in [
        "file.copy-path",
        "file.copy-relative-path",
        "explorer.reveal-active-file",
        "file.reveal",
    ] {
        assert_eq!(
            explorer.window.run_tab_command(0, command, cx),
            CommandOutcome::Unavailable,
            "{command}"
        );
    }
}

#[gpui::test]
fn roots_cannot_be_renamed_or_deleted(cx: &mut TestAppContext) {
    let directory = fixture();
    let explorer = Explorer::start(&[&directory.path().join("app")], cx);
    explorer.wait_for_labels(&["app", "docs", "src", "README.md"], cx);
    explorer.tree.gesture("app", "rightClick", cx);
    explorer.tree.focus(cx);
    for command in ["explorer.rename", "explorer.delete", "explorer.deleteNow"] {
        assert_eq!(
            explorer.window.run_command(command, cx),
            CommandOutcome::Unavailable,
            "{command}"
        );
    }
    assert!(!cx.has_pending_prompt());
}

/// The explorer and a package whose command saves the first document to
/// `target`, as Save As does.
fn with_save_to(target: &str) -> &'static [knot_bundled::BundledSource] {
    let main = format!(
        r#"import {{ commands, documents }} from "knot";
await commands.register("test.save-to", async () => {{
  const [document] = await documents.list();
  await documents.save(document.id, {{ uri: "{target}" }});
}}, {{ title: "Test: Save To" }});
"#
    );
    let main: &'static str = Box::leak(main.into_boxed_str());
    let mut packages = only(&["@knot/explorer"]).to_vec();
    packages.push(knot_bundled::BundledSource {
        manifest: r#"{ "name": "@knot/save-to", "apiVersion": 1, "version": "0.1.0", "main": "dist/main.js" }"#,
        data: &[],
        assets: &[],
        sources: Box::leak(vec![("dist/main.js", main)].into_boxed_slice()),
    });
    Box::leak(packages.into_boxed_slice())
}

#[gpui::test]
fn a_document_saved_under_a_new_name_is_selected_in_the_explorer(cx: &mut TestAppContext) {
    let directory = fixture();
    let target = file_uri(&directory.path().join("app/src/renamed.rs"));
    let explorer = Explorer::over(
        TestProduct::launch(with_save_to(&target), cx),
        &[&directory.path().join("app")],
        cx,
    );
    explorer.wait_for_labels(&["app", "docs", "src", "README.md"], cx);
    let (window, tree) = (&explorer.window, &explorer.tree);
    window.open_path(&directory.path().join("app/src/main.rs"), cx);
    wait_until_eq(cx, |cx| tree.selected(cx), Some("main.rs".to_owned()));

    window.focus_document(cx);
    assert_eq!(
        window.run_command("test.save-to", cx),
        CommandOutcome::Completed
    );
    wait_until_eq(cx, |cx| tree.selected(cx), Some("renamed.rs".to_owned()));
}

#[gpui::test]
fn several_selected_rows_are_opened_moved_and_deleted_together(cx: &mut TestAppContext) {
    let directory = fixture();
    let explorer = Explorer::start_windowed(&[&directory.path().join("app")], cx);
    explorer.wait_for_labels(&["app", "docs", "src", "README.md"], cx);
    let (window, tree) = (&explorer.window, &explorer.tree);
    let exists = |path: &str| directory.path().join("app").join(path).exists();
    let row = |label: &str, cx: &mut TestAppContext| tree.row_id(label, cx).unwrap();
    tree.gesture("src", "click", cx);
    explorer.wait_for_labels(
        &[
            "app",
            "docs",
            "src",
            "a9.rs",
            "a10.rs",
            "main.rs",
            "README.md",
        ],
        cx,
    );

    let (docs, a9, main) = (row("docs", cx), row("a9.rs", cx), row("main.rs", cx));
    tree.press_on(&[&docs, &a9, &main], "enter", cx);
    wait_until(cx, |cx| {
        window.document_tabs(cx) == [("a9.rs".to_owned(), false), ("main.rs".to_owned(), false)]
    });

    let readme = row("README.md", cx);
    tree.press_on(&[&a9, &readme], "secondary-x", cx);
    tree.press_on(&[&docs], "secondary-v", cx);
    wait_until(cx, |_| exists("docs/a9.rs") && exists("docs/README.md"));
    assert!(!exists("src/a9.rs") && !exists("README.md"));
    wait_until_eq(cx, |cx| tree.selected(cx), Some("README.md".to_owned()));

    // The file goes with its folder, so there is one item to confirm besides.
    let (src, guide) = (row("src", cx), row("guide.md", cx));
    tree.press_on(&[&guide, &src, &main], "delete", cx);
    wait_until(cx, |cx| cx.has_pending_prompt());
    cx.simulate_prompt_answer("Move to Trash");
    explorer.wait_for_labels(&["app", "docs", "a9.rs", "README.md"], cx);
    assert!(!exists("src") && !exists("docs/guide.md"));
}

#[gpui::test]
fn a_copy_made_while_a_cut_is_pasted_stays_to_paste_next(cx: &mut TestAppContext) {
    let directory = fixture();
    write(directory.path(), "app/assets/logo.svg", "logo");
    let explorer = Explorer::start_windowed(&[&directory.path().join("app")], cx);
    explorer.wait_for_labels(&["app", "assets", "docs", "src", "README.md"], cx);
    let (product, window, tree) = (&explorer.product, &explorer.window, &explorer.tree);
    let start = |row: &str, command: &str, cx: &mut TestAppContext| {
        tree.gesture(row, "click", cx);
        wait_until_eq(cx, |cx| tree.selected(cx), Some(row.to_owned()));
        tree.focus(cx);
        window.start_command(command, cx)
    };
    assert_eq!(
        start("src", "explorer.cut", cx).finish(cx),
        CommandOutcome::Completed
    );

    // `assets` is copied while the cut's move waits.
    product.hold_requests("renameFile", cx);
    let paste = start("docs", "explorer.paste", cx);
    product.wait_for_held_requests(1, cx);
    assert_eq!(
        start("assets", "explorer.copy", cx).finish(cx),
        CommandOutcome::Completed
    );
    product.release_held_requests(cx);
    assert_eq!(paste.finish(cx), CommandOutcome::Completed);
    assert!(directory.path().join("app/docs/src/main.rs").is_file());

    // The copy is still taken, so the next paste copies `assets`.
    assert_eq!(
        start("docs", "explorer.paste", cx).finish(cx),
        CommandOutcome::Completed
    );
    assert!(directory.path().join("app/docs/assets/logo.svg").is_file());
    assert!(directory.path().join("app/assets/logo.svg").is_file());
}

fn clipboard(cx: &mut TestAppContext) -> Option<String> {
    cx.read_from_clipboard().and_then(|item| item.text())
}

/// The path as the platform writes it, with one kind of separator.
fn platform_path(path: &Path) -> String {
    path.components()
        .collect::<std::path::PathBuf>()
        .display()
        .to_string()
}

#[gpui::test]
fn file_commands_act_on_the_selected_row_of_a_focused_tree(cx: &mut TestAppContext) {
    let directory = fixture();
    let explorer = Explorer::start(&[&directory.path().join("app")], cx);
    explorer.wait_for_labels(&["app", "docs", "src", "README.md"], cx);
    let window = &explorer.window;

    // Nothing is selected yet.
    explorer.tree.focus(cx);
    assert_eq!(
        window.run_command("file.copy-path", cx),
        CommandOutcome::Unavailable
    );

    explorer.tree.gesture("src", "click", cx);
    explorer.tree.focus(cx);
    let src = directory.path().join("app/src");
    assert_eq!(
        window.run_command("file.copy-path", cx),
        CommandOutcome::Completed
    );
    assert_eq!(clipboard(cx), Some(platform_path(&src)));
    assert_eq!(
        window.run_command("file.copy-relative-path", cx),
        CommandOutcome::Completed
    );
    assert_eq!(clipboard(cx), Some("src".to_owned()));
    assert_eq!(
        window.run_command("file.copy-name", cx),
        CommandOutcome::Completed
    );
    assert_eq!(clipboard(cx), Some("src".to_owned()));

    // The root's relative path is ".".
    explorer.tree.gesture("app", "click", cx);
    explorer.tree.focus(cx);
    window.run_command("file.copy-relative-path", cx);
    assert_eq!(clipboard(cx), Some(".".to_owned()));
}

#[gpui::test]
fn file_commands_take_a_uri_argument_and_act_on_a_row_from_its_menu(cx: &mut TestAppContext) {
    let directory = fixture();
    let explorer = Explorer::over(
        TestProduct::launch_windowed(only(&["@knot/explorer", "@knot/chrome"]), cx),
        &[&directory.path().join("app")],
        cx,
    );
    explorer.wait_for_labels(&["app", "docs", "src", "README.md"], cx);
    let readme = directory.path().join("app/README.md");

    assert_eq!(
        explorer
            .window
            .run_command_on("file.copy-name", &file_uri(&readme), cx),
        CommandOutcome::Completed
    );
    assert_eq!(clipboard(cx), Some("README.md".to_owned()));

    // A file row's menu has the file items, a folder's the folder items, and
    // neither reveals in the explorer it is in.
    let has = |menu: &[String], title: &str| menu.iter().any(|row| row == title);
    let readme_row = explorer.tree.row_id("README.md", cx).unwrap();
    let menu = explorer.tree.context_menu(&readme_row, cx);
    assert!(
        has(&menu, "Copy File Name") && has(&menu, "Rename…"),
        "{menu:?}"
    );
    assert!(
        !has(&menu, "Open in Terminal") && !has(&menu, "Reveal in Explorer"),
        "{menu:?}"
    );
    explorer.window.press("escape", cx);

    let docs = explorer.tree.row_id("docs", cx).unwrap();
    let menu = explorer.tree.context_menu(&docs, cx);
    assert!(
        has(&menu, "Open in Terminal") && has(&menu, "New File…"),
        "{menu:?}"
    );
    explorer.tree.choose_in_context_menu("Copy Path", cx);
    wait_until(cx, |cx| {
        clipboard(cx) == Some(platform_path(&directory.path().join("app/docs")))
    });
}

#[gpui::test]
fn file_commands_act_on_the_focused_editors_file(cx: &mut TestAppContext) {
    let directory = fixture();
    let explorer = Explorer::start(&[&directory.path().join("app")], cx);
    explorer.wait_for_labels(&["app", "docs", "src", "README.md"], cx);
    let window = &explorer.window;
    window.open_path(&directory.path().join("app/src/main.rs"), cx);
    wait_until_eq(cx, |cx| window.document_tabs(cx).len(), 1);
    assert_eq!(
        window.run_command("file.copy-relative-path", cx),
        CommandOutcome::Completed
    );
    assert_eq!(clipboard(cx), Some("src/main.rs".to_owned()));
    assert_eq!(
        window.run_command("file.copy-name", cx),
        CommandOutcome::Completed
    );
    assert_eq!(clipboard(cx), Some("main.rs".to_owned()));

    window.new_document(cx);
    wait_until_eq(cx, |cx| window.document_tabs(cx).len(), 2);
    assert_eq!(
        window.run_command("file.copy-path", cx),
        CommandOutcome::Unavailable
    );
}
