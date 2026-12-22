//! Vim's `:e` lists the files Go to File provides, in the real editor. An
//! open Ex line keeps Vim busy, so keys go through `press_unsettled`.
use gpui::TestAppContext;
use knot::test_support::{TestEditor, TestProduct, resolved_tempdir, wait_until, wait_until_eq};

const ENABLE: &str = r#"import { settings } from "knot";
await settings.set("vim.enabled", true);
"#;

/// A Go to File that publishes the `workspace` contract and serves nothing, as
/// when it is restarting.
const INERT_GO_TO_FILE: knot_bundled::BundledSource = knot_bundled::BundledSource {
    manifest: r#"{
  "name": "@knot/search-everywhere",
  "apiVersion": 1,
  "version": "0.1.0",
  "main": "dist/main.js",
  "contract": "dist/contract.js",
}"#,
    assets: &[],
    sources: &[
        ("dist/main.js", "export {};"),
        (
            "dist/contract.js",
            r#"import { defineContract, s } from "knot/contract";
export const workspace = defineContract("workspace", {
  files: s.fn(s.string(), s.array(s.json())),
});"#,
        ),
    ],
};

/// Vim plus the package providing its file list: Go to File, or one that
/// serves nothing.
fn packages(with_files: bool) -> &'static [knot_bundled::BundledSource] {
    let mut packages = knot_ext_vim::PACKAGES.to_vec();
    packages.extend(knot_ext_workbench::PACKAGES.iter().filter(|package| {
        package.manifest.contains("\"name\": \"@knot/bookmarks\"")
            || package.manifest.contains("\"name\": \"@knot/projects\"")
            || (with_files
                && package
                    .manifest
                    .contains("\"name\": \"@knot/search-everywhere\""))
    }));
    if !with_files {
        packages.push(INERT_GO_TO_FILE);
    }
    Box::leak(packages.into_boxed_slice())
}

fn file_uri(path: &std::path::Path) -> String {
    url::Url::from_file_path(path).unwrap().to_string()
}

/// The path as typed into an Ex line: the key notation has no backslash.
fn typed(path: &std::path::Path) -> String {
    path.display().to_string().replace('\\', "/")
}

struct Fixture {
    _directory: tempfile::TempDir,
    directory: std::path::PathBuf,
    editor: TestEditor,
    product: TestProduct,
}

fn fixture(with_files: bool, cx: &mut TestAppContext) -> Fixture {
    fixture_with(packages(with_files), None, cx)
}

fn fixture_with(
    packages: &'static [knot_bundled::BundledSource],
    pre_init: Option<&'static str>,
    cx: &mut TestAppContext,
) -> Fixture {
    let directory = resolved_tempdir();
    let root = directory.path().to_path_buf();
    std::fs::create_dir_all(root.join("src/ui")).unwrap();
    std::fs::write(root.join("src/main.rs"), "fn main() {}").unwrap();
    std::fs::write(root.join("src/ui/button.rs"), "struct Button;").unwrap();
    std::fs::write(root.join("README.md"), "# readme").unwrap();
    let product = TestProduct::start_with_config(packages, pre_init, Some(ENABLE), cx);
    let editor = product.editor("scratch", None, (0, 0), cx);
    editor.set_roots(&[&file_uri(&root)], cx);
    Fixture {
        _directory: directory,
        directory: root,
        editor,
        product,
    }
}

fn opened(fixture: &Fixture, text: &str, cx: &mut TestAppContext) {
    wait_until_eq(cx, |cx| fixture.editor.active_text(cx), text);
}

#[gpui::test]
fn enter_on_a_listed_file_opens_it(cx: &mut TestAppContext) {
    let fixture = fixture(true, cx);
    fixture.editor.press_unsettled(":e butt<cr>", cx);
    opened(&fixture, "struct Button;", cx);
}

#[gpui::test]
fn tab_puts_the_highlighted_path_in_the_line(cx: &mut TestAppContext) {
    let fixture = fixture(true, cx);
    // The path is then run as typed, resolved like any other.
    fixture.editor.press_unsettled(":e butt<tab><cr>", cx);
    opened(&fixture, "struct Button;", cx);
}

#[gpui::test]
fn bare_e_lists_files_and_enter_opens_the_first(cx: &mut TestAppContext) {
    let fixture = fixture(true, cx);
    fixture.editor.press_unsettled(":e<cr>", cx);
    wait_until(cx, |cx| fixture.editor.active_text(cx) != "scratch");
}

#[gpui::test]
fn with_no_match_enter_opens_the_typed_path(cx: &mut TestAppContext) {
    let fixture = fixture(true, cx);
    let keys = format!(":e {}/fresh.txt<cr>", typed(&fixture.directory));
    fixture.editor.press_unsettled(&keys, cx);
    opened(&fixture, "", cx);
    assert!(!fixture.directory.join("fresh.txt").exists());
}

#[gpui::test]
fn without_a_served_file_list_the_path_still_opens(cx: &mut TestAppContext) {
    let fixture = fixture(false, cx);
    let keys = format!(":e {}/src/main.rs<cr>", typed(&fixture.directory));
    fixture.editor.press_unsettled(&keys, cx);
    opened(&fixture, "fn main() {}", cx);
}

/// Go to File and Bookmarks are installed but disabled: Vim still loads, and
/// `:e` completion lists nothing while a typed path opens.
#[gpui::test]
fn vim_loads_and_completes_no_files_with_its_optional_packages_disabled(cx: &mut TestAppContext) {
    const DISABLE: &str = r#"import { settings } from "knot";
await settings.set("extensions.disabled", ["@knot/search-everywhere", "@knot/bookmarks"]);
"#;
    let packages = packages(true);
    let fixture = fixture_with(packages, Some(DISABLE), cx);
    wait_until(cx, |cx| {
        fixture.editor.active_contexts(cx) == ["vim.normal"]
    });
    fixture.editor.press_unsettled(":e butt<tab><cr>", cx);
    // With no row to take, the typed word opens as a new, empty file.
    opened(&fixture, "", cx);
    assert!(
        !fixture
            .editor
            .tab_titles(cx)
            .contains(&"button.rs".to_owned())
    );
    wait_until(cx, |cx| {
        fixture.editor.active_contexts(cx) == ["vim.normal"]
    });
    let keys = format!(":e {}/src/main.rs<cr>", typed(&fixture.directory));
    fixture.editor.press_unsettled(&keys, cx);
    opened(&fixture, "fn main() {}", cx);
}

fn read(fixture: &Fixture, name: &str) -> String {
    std::fs::read_to_string(fixture.directory.join(name)).unwrap()
}

/// Opens `name` of the fixture's directory in the active tab.
fn open_file(fixture: &Fixture, name: &str, text: &str, cx: &mut TestAppContext) {
    let keys = format!(":e {}/{name}<cr>", typed(&fixture.directory));
    fixture.editor.press_unsettled(&keys, cx);
    opened(fixture, text, cx);
    // Vim follows the opened editor a moment later.
    wait_until(cx, |cx| {
        fixture.editor.active_contexts(cx) == ["vim.normal"]
    });
}

#[gpui::test]
fn e_bang_reverts_the_document_to_its_file_and_undo_takes_it_back(cx: &mut TestAppContext) {
    let fixture = fixture(false, cx);
    open_file(&fixture, "README.md", "# readme", cx);
    fixture.editor.press("A!<esc>", cx);
    assert_eq!(fixture.editor.active_text(cx), "# readme!");
    assert!(fixture.editor.active_is_dirty(cx));
    fixture.editor.press_unsettled(":e!<cr>", cx);
    opened(&fixture, "# readme", cx);
    assert!(!fixture.editor.active_is_dirty(cx));
    wait_until(cx, |cx| {
        fixture.editor.active_contexts(cx) == ["vim.normal"]
    });
    fixture.editor.press("u", cx);
    assert_eq!(fixture.editor.active_text(cx), "# readme!");
}

#[gpui::test]
fn e_bang_with_a_path_discards_the_changes_and_opens_the_file(cx: &mut TestAppContext) {
    let fixture = fixture(false, cx);
    open_file(&fixture, "README.md", "# readme", cx);
    fixture.editor.press("A!<esc>", cx);
    let keys = format!(":e! {}/src/main.rs<cr>", typed(&fixture.directory));
    fixture.editor.press_unsettled(&keys, cx);
    opened(&fixture, "fn main() {}", cx);
    wait_until(cx, |cx| {
        !fixture
            .editor
            .tab_titles(cx)
            .contains(&"README.md".to_owned())
    });
    // Focus left README.md for the new file before it closed, and no
    // automatic save wrote its changes.
    fixture.editor.settle(cx);
    assert_eq!(read(&fixture, "README.md"), "# readme");
}

#[gpui::test]
fn w_with_a_path_writes_a_copy_and_keeps_the_document(cx: &mut TestAppContext) {
    let fixture = fixture(false, cx);
    open_file(&fixture, "README.md", "# readme", cx);
    fixture.editor.press("A!<esc>", cx);
    fixture.editor.press_unsettled(":w copy.md<cr>", cx);
    wait_until(cx, |_| fixture.directory.join("copy.md").exists());
    assert_eq!(read(&fixture, "copy.md"), "# readme!");
    assert_eq!(read(&fixture, "README.md"), "# readme");
    assert_eq!(fixture.editor.active_title(cx), "README.md");
    assert!(fixture.editor.active_is_dirty(cx));
}

#[gpui::test]
fn an_existing_target_needs_a_bang(cx: &mut TestAppContext) {
    let fixture = fixture(false, cx);
    open_file(&fixture, "README.md", "# readme", cx);
    fixture.editor.press("A!<esc>", cx);
    fixture.editor.press_unsettled(":w src/main.rs<cr>", cx);
    wait_until(cx, |cx| {
        fixture
            .editor
            .status(cx)
            .0
            .iter()
            .any(|item| item.starts_with("E13"))
    });
    assert_eq!(read(&fixture, "src/main.rs"), "fn main() {}");
    fixture.editor.press_unsettled(":w! src/main.rs<cr>", cx);
    wait_until_eq(cx, |_| read(&fixture, "src/main.rs"), "# readme!");
    fixture
        .editor
        .press_unsettled(":sav src/ui/button.rs<cr>", cx);
    wait_until(cx, |cx| {
        fixture
            .editor
            .status(cx)
            .0
            .iter()
            .any(|item| item.starts_with("E13"))
    });
    assert_eq!(read(&fixture, "src/ui/button.rs"), "struct Button;");
    assert_eq!(fixture.editor.active_title(cx), "README.md");
}

#[gpui::test]
fn sav_writes_the_document_and_becomes_the_new_file(cx: &mut TestAppContext) {
    let fixture = fixture(false, cx);
    open_file(&fixture, "README.md", "# readme", cx);
    fixture.editor.press("A!<esc>", cx);
    fixture.editor.press_unsettled(":sav notes.md<cr>", cx);
    wait_until(cx, |_| fixture.directory.join("notes.md").exists());
    wait_until_eq(cx, |cx| fixture.editor.active_title(cx), "notes.md");
    assert_eq!(read(&fixture, "notes.md"), "# readme!");
    assert_eq!(read(&fixture, "README.md"), "# readme");
    assert!(!fixture.editor.active_is_dirty(cx));
}

#[gpui::test]
fn w_with_a_path_names_an_untitled_document(cx: &mut TestAppContext) {
    let fixture = fixture(false, cx);
    fixture.editor.press_unsettled(":w fresh.txt<cr>", cx);
    wait_until_eq(cx, |cx| fixture.editor.active_title(cx), "fresh.txt");
    assert_eq!(read(&fixture, "fresh.txt"), "scratch");
    assert!(!fixture.editor.active_is_dirty(cx));
}

#[gpui::test]
fn an_uppercase_mark_in_an_untitled_document_says_it_needs_a_file(cx: &mut TestAppContext) {
    let fixture = fixture(false, cx);
    fixture.editor.press_unsettled("mA", cx);
    let window = fixture.editor.window(cx);
    wait_until(cx, |cx| {
        window.message(cx).as_deref() == Some("Uppercase marks need a saved file.")
    });
    assert!(fixture.product.notice_messages(cx).is_empty());
}

/// Escape with the completion list open closes it and leaves insert mode.
#[gpui::test]
fn escape_with_completions_open_leaves_insert(cx: &mut TestAppContext) {
    const PROVIDER: &str = r#"
import { completionContract } from "knot";
await completionContract.serve({
  provideCompletions: () => ({ items: [{ label: "food", insertText: "food" }] }),
});
"#;
    let fixture = fixture_with(packages(true), Some(PROVIDER), cx);
    wait_until(cx, |cx| {
        fixture.editor.active_contexts(cx) == ["vim.normal"]
    });
    fixture.editor.press("i", cx);
    fixture.editor.press("f", cx);
    fixture.editor.run_command("editor.show-completions", cx);
    wait_until(cx, |cx| fixture.editor.completion_rows(cx).is_some());
    fixture.editor.press_unsettled("<esc>", cx);
    wait_until(cx, |cx| {
        fixture.editor.active_contexts(cx) == ["vim.normal"]
    });
    assert!(fixture.editor.completion_rows(cx).is_none());
}
