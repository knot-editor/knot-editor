//! Integration between `@knot/vim` and bundled workbench, language, and VCS
//! packages.
use std::path::{Path, PathBuf};

use gpui::TestAppContext;
use knot::test_support::cases::unmark;
use knot::test_support::{
    CommandOutcome, ServedFiles, TestEditor, TestProduct, TestWindow, resolved_tempdir, wait_until,
    wait_until_eq,
};

const ENABLE: &str = r#"import { settings } from "knot";
await settings.set("vim.enabled", true);
"#;

const VIM_WORKBENCH: &[&str] = &[
    "@knot/vim",
    "@knot/search-everywhere",
    "@knot/bookmarks",
    "@knot/projects",
];

fn only(names: &[&str]) -> &'static [knot_bundled::BundledSource] {
    let chosen: Vec<_> = knot_app::packages()
        .iter()
        .filter(|package| {
            names
                .iter()
                .any(|name| package.manifest.contains(&format!("\"name\": \"{name}\"")))
        })
        .copied()
        .collect();
    assert_eq!(chosen.len(), names.len(), "unknown package in {names:?}");
    Box::leak(chosen.into_boxed_slice())
}

fn start(names: &[&str], cx: &mut TestAppContext) -> TestProduct {
    TestProduct::start_with_post_init(only(names), Some(ENABLE), cx)
}

fn start_over(test_editor: &TestEditor, cx: &mut TestAppContext) {
    cx.update(|cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string(String::new())));
    test_editor.run_command("vim.reset", cx);
}

fn mode(test_editor: &TestEditor, cx: &mut TestAppContext) -> String {
    let contexts = test_editor
        .contexts(cx)
        .into_iter()
        .filter(|context| context != "vim.escapable")
        .collect::<Vec<_>>();
    let mode = match contexts.as_slice() {
        [context] => context.trim_start_matches("vim.").to_owned(),
        other => return format!("{other:?}"),
    };
    let (left, _) = test_editor.status(cx);
    if left.iter().any(|text| text == "-- VISUAL --") {
        "visual".into()
    } else if left.iter().any(|text| text == "-- VISUAL LINE --") {
        "visual-line".into()
    } else {
        mode
    }
}

fn file_uri(path: &Path) -> String {
    url::Url::from_file_path(path).unwrap().to_string()
}

/// The path as typed into an Ex line: the key notation has no backslash.
fn typed(path: &Path) -> String {
    path.display().to_string().replace('\\', "/")
}

struct EditFixture {
    _directory: tempfile::TempDir,
    directory: PathBuf,
    editor: TestEditor,
}

fn edit_fixture(pre_init: Option<&'static str>, cx: &mut TestAppContext) -> EditFixture {
    let directory = resolved_tempdir();
    let root = directory.path().to_path_buf();
    std::fs::create_dir_all(root.join("src/ui")).unwrap();
    std::fs::write(root.join("src/main.rs"), "fn main() {}").unwrap();
    std::fs::write(root.join("src/ui/button.rs"), "struct Button;").unwrap();
    std::fs::write(root.join("README.md"), "# readme").unwrap();
    let product = TestProduct::start_with_config(only(VIM_WORKBENCH), pre_init, Some(ENABLE), cx);
    let editor = product.editor("scratch", None, (0, 0), cx);
    editor.set_roots(&[&file_uri(&root)], cx);
    EditFixture {
        _directory: directory,
        directory: root,
        editor,
    }
}

fn opened(fixture: &EditFixture, text: &str, cx: &mut TestAppContext) {
    wait_until_eq(cx, |cx| fixture.editor.active_text(cx), text);
}

#[gpui::test]
fn enter_on_a_listed_file_opens_it(cx: &mut TestAppContext) {
    let fixture = edit_fixture(None, cx);
    fixture.editor.press_unsettled(":e butt<cr>", cx);
    opened(&fixture, "struct Button;", cx);
}

#[gpui::test]
fn tab_puts_the_highlighted_path_in_the_line(cx: &mut TestAppContext) {
    let fixture = edit_fixture(None, cx);
    // The path is then run as typed, resolved like any other.
    fixture.editor.press_unsettled(":e butt<tab><cr>", cx);
    opened(&fixture, "struct Button;", cx);
}

#[gpui::test]
fn bare_e_lists_files_and_enter_opens_the_first(cx: &mut TestAppContext) {
    let fixture = edit_fixture(None, cx);
    fixture.editor.press_unsettled(":e<cr>", cx);
    wait_until(cx, |cx| fixture.editor.active_text(cx) != "scratch");
}

#[gpui::test]
fn with_no_match_enter_opens_the_typed_path(cx: &mut TestAppContext) {
    let fixture = edit_fixture(None, cx);
    let keys = format!(":e {}/fresh.txt<cr>", typed(&fixture.directory));
    fixture.editor.press_unsettled(&keys, cx);
    opened(&fixture, "", cx);
    assert!(!fixture.directory.join("fresh.txt").exists());
}

/// Go to File and Bookmarks are installed but disabled: Vim still loads, and
/// `:e` completion lists nothing while a typed path opens.
#[gpui::test]
fn vim_loads_and_completes_no_files_with_its_optional_packages_disabled(cx: &mut TestAppContext) {
    const DISABLE: &str = r#"import { settings } from "knot";
await settings.set("extensions.disabled", ["@knot/search-everywhere", "@knot/bookmarks"]);
"#;
    let fixture = edit_fixture(Some(DISABLE), cx);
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

#[gpui::test]
fn a_visual_put_of_a_url_over_selected_markdown_text_makes_a_link(cx: &mut TestAppContext) {
    const URL: &str = "https://example.com/a";
    let product = start(&["@knot/vim", "@knot/language-markdown"], cx);
    let put = |keys: &str, cx: &mut TestAppContext| {
        let text = format!("word {URL}");
        let test_editor = product.editor(&text, Some("markdown"), (0, 0), cx);
        start_over(&test_editor, cx);
        test_editor.press(keys, cx);
        test_editor.marked(cx)
    };
    // From the clipboard, then from a named register.
    assert_eq!(put("wyiW0viwp", cx), format!("[word]({URL}‸) {URL}"));
    assert_eq!(put("w\"ayiW0viw\"ap", cx), format!("[word]({URL}‸) {URL}"));
    // The replaced word is what the unnamed register holds now.
    assert_eq!(put("wyiW0viwp$p", cx), format!("[word]({URL}) {URL}wor‸d"));
}

#[gpui::test]
fn tag_objects_read_the_bundled_html_language(cx: &mut TestAppContext) {
    let product = start(
        &[
            "@knot/vim",
            "@knot/language-html",
            "@knot/language-typescript",
        ],
        cx,
    );
    let run = |before: &str, keys: &str, cx: &mut TestAppContext| {
        let (text, selection) = unmark(&[before.to_owned()]);
        let test_editor = product.editor(&text, Some("html"), selection.unwrap(), cx);
        start_over(&test_editor, cx);
        test_editor.press(keys, cx);
        test_editor.marked(cx)
    };
    assert_eq!(
        run("<ul><li class=\"a\">x‸y</li><li>z</li></ul>", "dit", cx),
        "<ul><li class=\"a\">‸</li><li>z</li></ul>"
    );
    assert_eq!(
        run("<ul><li class=\"a\">x‸y</li><li>z</li></ul>", "vatd", cx),
        "<ul>‸<li>z</li></ul>"
    );
    assert_eq!(run("<p>a<br‸></p>", "dat", cx), "<p>a‸</p>");
    // The script's JavaScript has no tag objects, so its element answers.
    assert_eq!(run("<script>let x‸ = 1;</script>", "dat", cx), "‸");
}

/// Two files of two lines each, served from `mem://product/dir/`.
fn marked_files(product: &TestProduct, cx: &mut TestAppContext) -> ServedFiles {
    product.serve_files(
        "mem://product/dir",
        &[("a.txt", "one\ntwo"), ("b.txt", "red\ngreen")],
        cx,
    )
}

#[gpui::test]
fn a_global_mark_jumps_to_another_file_open_or_closed_and_moves_elsewhere(cx: &mut TestAppContext) {
    let product = start(VIM_WORKBENCH, cx);
    let files = marked_files(&product, cx);
    let test_editor = product.open_file(&files, "mem://product/dir/a.txt", cx);
    test_editor.press("jmA", cx);
    test_editor.press(":e b.txt<cr>", cx);
    assert_eq!(test_editor.active_title(cx), "b.txt");

    test_editor.press("'A", cx);
    assert_eq!(test_editor.active_title(cx), "a.txt", "an open file");
    assert_eq!(test_editor.active_marked(cx), "one\n‸two");

    // ctrl-o crosses back to the file the jump left, and ctrl-i forward.
    test_editor.press("<c-o>", cx);
    assert_eq!(test_editor.active_title(cx), "b.txt");
    test_editor.press("<c-i>", cx);
    assert_eq!(test_editor.active_title(cx), "a.txt");
    assert_eq!(test_editor.active_marked(cx), "one\n‸two");

    // A closed file opens at its line.
    test_editor.press("gg:bd<cr>:e b.txt<cr>`A", cx);
    assert_eq!(test_editor.active_title(cx), "a.txt", "a closed file");
    assert_eq!(test_editor.active_marked(cx), "one\n‸two");

    // The mark is one: setting it in another file moves it.
    test_editor.press(":e b.txt<cr>jmA:e a.txt<cr>'A", cx);
    assert_eq!(test_editor.active_title(cx), "b.txt");
    assert_eq!(test_editor.active_marked(cx), "red\n‸green");
}

#[gpui::test]
fn lowercase_marks_belong_to_their_file_and_survive_a_package_reload(cx: &mut TestAppContext) {
    let product = start(VIM_WORKBENCH, cx);
    let files = marked_files(&product, cx);
    let test_editor = product.open_file(&files, "mem://product/dir/a.txt", cx);
    test_editor.press("jma:e b.txt<cr>", cx);
    test_editor.press("ma", cx);
    test_editor.press("gg`a", cx);
    assert_eq!(
        test_editor.active_marked(cx),
        "‸red\ngreen",
        "b.txt has its own a"
    );
    test_editor.press(":e a.txt<cr>", cx);
    test_editor.press("gg'a", cx);
    assert_eq!(test_editor.active_marked(cx), "one\n‸two");

    // The Bookmarks tool window lists both.
    let window = test_editor.window(cx);
    window.click_tool_button("builtin.bookmarks", cx);
    let tree = window.tree("builtin.bookmarks", cx);
    window.focus_document(cx);
    wait_until(cx, |cx| {
        tree.labels(cx)
            == [
                "Current file",
                "2 · two",
                "Other bookmarks",
                "b.txt",
                "1 · red",
            ]
    });
    test_editor.press(":e b.txt<cr>", cx);
    wait_until(cx, |cx| {
        tree.labels(cx)
            == [
                "Current file",
                "1 · red",
                "Other bookmarks",
                "a.txt",
                "2 · two",
            ]
    });
    test_editor.press(":e a.txt<cr>", cx);

    product.restart_package("@knot/bookmarks", cx);
    test_editor.press("gg'a", cx);
    assert_eq!(test_editor.active_marked(cx), "one\n‸two", "after a reload");
    test_editor.press("ggd'a", cx);
    assert_eq!(test_editor.active_text(cx), "");
}

#[gpui::test]
fn delmarks_removes_the_bookmarks_of_its_marks(cx: &mut TestAppContext) {
    let product = start(VIM_WORKBENCH, cx);
    let files = marked_files(&product, cx);
    let test_editor = product.open_file(&files, "mem://product/dir/a.txt", cx);
    test_editor.press("jma:e b.txt<cr>", cx);
    wait_until_eq(cx, |cx| test_editor.active_title(cx), "b.txt");
    test_editor.press("mamAjmc", cx);

    // Only the marks of the current file and the global ones are deleted.
    test_editor.press(":delm a A c<cr>", cx);
    test_editor.press("G`a", cx);
    assert_eq!(test_editor.active_marked(cx), "red\n‸green", "a is gone");
    test_editor.press("gg`c", cx);
    assert_eq!(test_editor.active_marked(cx), "‸red\ngreen", "c is gone");
    test_editor.press("G'A", cx);
    assert_eq!(test_editor.active_title(cx), "b.txt", "A is gone");
    assert_eq!(test_editor.active_marked(cx), "red\n‸green");
    test_editor.press(":e a.txt<cr>gg'a", cx);
    assert_eq!(
        test_editor.active_marked(cx),
        "one\n‸two",
        "a.txt keeps its a"
    );
}

#[gpui::test]
fn marks_lists_the_marks_and_a_row_jumps_to_its_mark(cx: &mut TestAppContext) {
    let product = start(VIM_WORKBENCH, cx);
    let files = marked_files(&product, cx);
    let test_editor = product.open_file(&files, "mem://product/dir/a.txt", cx);
    test_editor.press("jmajmA:e b.txt<cr>", cx);
    wait_until_eq(cx, |cx| test_editor.active_title(cx), "b.txt");
    test_editor.press("jmb", cx);

    let window = test_editor.window(cx);
    test_editor.press(":marks<cr>", cx);
    assert_eq!(window.composite_titles(cx), ["Marks"]);
    assert_eq!(
        window.composite_editors(cx)[0].text,
        "mark line  col file/text\n b      2    0 green\n A      2    0 mem://product/dir/a.txt\n"
    );
    test_editor.press("jj<cr>", cx);
    assert_eq!(test_editor.active_title(cx), "a.txt");
    assert_eq!(test_editor.active_marked(cx), "one\n‸two");

    test_editor.press(":e b.txt<cr>:marks b<cr>", cx);
    assert_eq!(
        window.composite_titles(cx),
        ["Marks"],
        "the tab is replaced"
    );
    assert!(window.composite_editors(cx)[0].text.ends_with("green\n"));

    // Vim's own marks are listed too.
    test_editor.press(":bd<cr>ggvl<esc>:marks<cr>", cx);
    let listing = window.composite_editors(cx)[0].text.clone();
    assert!(
        listing.contains(" <      1    0 red\n >      1    1 red\n"),
        "{listing}"
    );
}

/// Points git at no global or system config and a fixed identity, for this
/// process and the extension's git, which inherits it.
fn isolate_git() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let environment = [
            ("GIT_CONFIG_GLOBAL", "/dev/null"),
            ("GIT_CONFIG_NOSYSTEM", "1"),
            ("GIT_AUTHOR_NAME", "T"),
            ("GIT_AUTHOR_EMAIL", "t@example.com"),
            ("GIT_COMMITTER_NAME", "T"),
            ("GIT_COMMITTER_EMAIL", "t@example.com"),
            ("GIT_OPTIONAL_LOCKS", "0"),
            ("GIT_CONFIG_COUNT", "1"),
            ("GIT_CONFIG_KEY_0", "commit.gpgsign"),
            ("GIT_CONFIG_VALUE_0", "false"),
        ];
        for (name, value) in environment {
            // SAFETY: this runs once, before the process starts any git.
            unsafe { std::env::set_var(name, value) };
        }
    });
}

fn git(directory: &Path, args: &[&str]) {
    isolate_git();
    let output = std::process::Command::new("git")
        .args(args)
        .current_dir(directory)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn vim_and_vcs_packages() -> &'static [knot_bundled::BundledSource] {
    let mut packages = only(VIM_WORKBENCH).to_vec();
    packages.extend_from_slice(knot_ext_vcs::PACKAGES);
    Box::leak(packages.into_boxed_slice())
}

/// A repository whose `a.txt` differs from its commit in line 1, shown as a
/// diff in a window where Vim follows `post_init`'s settings.
fn show_diff(
    post_init: &str,
    cx: &mut TestAppContext,
) -> (TestProduct, TestWindow, tempfile::TempDir) {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    git(root, &["init", "-q", "-b", "main"]);
    std::fs::write(root.join("a.txt"), "one\ntwo\nthree\n").unwrap();
    git(root, &["add", "."]);
    git(root, &["commit", "-q", "-m", "base"]);
    std::fs::write(root.join("a.txt"), "one\nTWO\nthree\n").unwrap();

    let product = TestProduct::launch_with_post_init(vim_and_vcs_packages(), post_init, cx);
    let window = product.active_window(cx);
    window.set_roots(&[url::Url::from_file_path(root).unwrap().as_str()], cx);
    window.open_path(&root.join("a.txt"), cx);
    wait_until(cx, |cx| !window.gutter_bars(0, cx).is_empty());
    window.focus_document(cx);
    window.run_command("vcs.showChanges", cx);
    wait_until(cx, |cx| !window.composite_titles(cx).is_empty());
    (product, window, directory)
}

/// Press `keys` one at a time in an editor of the diff, and wait for it to show
/// `expected`, the text with the caret marked.
fn diff_keys(
    window: &TestWindow,
    index: usize,
    keys: &str,
    expected: &str,
    cx: &mut TestAppContext,
) {
    window.press_each(keys, cx);
    let shown = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        wait_until_eq(cx, |cx| window.composite_marked(index, cx), expected)
    }));
    assert!(
        shown.is_ok(),
        "after {keys}: expected {expected:?}, have {:?}",
        window.composite_marked(index, cx)
    );
}

/// Vim follows each editor of a diff, a document or a snapshot, and keeps
/// each one's marks while the other has focus.
#[gpui::test]
fn vim_follows_both_sides_of_a_diff_and_keeps_each_sides_marks(cx: &mut TestAppContext) {
    let (_product, window, _directory) = show_diff(ENABLE, cx);

    // The snapshot side has no document, and Vim follows it all the same.
    window.focus_composite_editor(0, cx);
    diff_keys(&window, 0, "j l m a", "one\nt‸wo\nthree\n", cx);
    diff_keys(&window, 0, "g g", "‸one\ntwo\nthree\n", cx);
    // The modified side is a document, and takes the edit.
    window.focus_composite_editor(1, cx);
    diff_keys(&window, 1, "j x", "one\n‸WO\nthree\n", cx);
    diff_keys(&window, 1, "m a j", "one\nWO\n‸three\n", cx);
    diff_keys(&window, 1, "` a", "one\n‸WO\nthree\n", cx);

    // Each side keeps its own mark and its own caret.
    window.focus_composite_editor(0, cx);
    diff_keys(&window, 0, "` a", "one\nt‸wo\nthree\n", cx);
}

/// `do` obtains the hunk from the other side; `dp` puts it there.
#[gpui::test]
fn vim_dp_and_do_move_a_hunk_between_the_sides_of_a_diff(cx: &mut TestAppContext) {
    let (_product, window, _directory) = show_diff(ENABLE, cx);
    let modified = |cx: &mut TestAppContext| window.composite_editors(cx)[1].text.clone();
    // `do` on the document side obtains the snapshot's lines.
    window.focus_composite_editor(1, cx);
    window.press_each("j d o", cx);
    wait_until_eq(cx, |cx| modified(cx), "one\ntwo\nthree\n".to_owned());
}

#[gpui::test]
fn vim_dp_puts_the_snapshot_hunk_into_the_document(cx: &mut TestAppContext) {
    let (_product, window, _directory) = show_diff(ENABLE, cx);
    let modified = |cx: &mut TestAppContext| window.composite_editors(cx)[1].text.clone();
    window.focus_composite_editor(0, cx);
    window.press_each("j d p", cx);
    wait_until_eq(cx, |cx| modified(cx), "one\ntwo\nthree\n".to_owned());
}

/// Vim refuses every change in a snapshot side with `'modifiable'`'s error
/// and never enters insert mode there, while the document side takes them.
#[gpui::test]
fn vim_refuses_changes_in_a_read_only_diff_side(cx: &mut TestAppContext) {
    let (_product, window, _directory) = show_diff(ENABLE, cx);
    let refused = "E21: Cannot make changes, 'modifiable' is off";
    let shows_refusal = |window: &TestWindow, cx: &mut TestAppContext| -> bool {
        window.status_bar(cx).0.iter().any(|item| item == refused)
    };

    window.focus_composite_editor(0, cx);
    let unchanged = "one\ntwo\nthree\n";
    for (keys, caret) in [
        ("x", "‸one\ntwo\nthree\n"),
        ("d d", "‸one\ntwo\nthree\n"),
        ("i", "‸one\ntwo\nthree\n"),
        ("o", "‸one\ntwo\nthree\n"),
        ("c w", "‸one\ntwo\nthree\n"),
        ("y y p", "‸one\ntwo\nthree\n"),
    ] {
        diff_keys(&window, 0, keys, caret, cx);
        wait_until(cx, |cx| shows_refusal(&window, cx));
        window.press_each("l", cx);
        window.press_each("h", cx);
        assert_eq!(
            window.composite_editors(cx)[0].text,
            unchanged,
            "after {keys}"
        );
    }
    // The side is still in normal mode, so motions work.
    diff_keys(&window, 0, "j", "one\n‸two\nthree\n", cx);

    // The document side is editable.
    window.focus_composite_editor(1, cx);
    diff_keys(&window, 1, "j x", "one\n‸WO\nthree\n", cx);
}

/// `]c` and `[c` move between the hunks of a composite diff, wrapping.
#[gpui::test]
fn vim_moves_between_the_hunks_of_a_package_diff(cx: &mut TestAppContext) {
    let post_init = format!(
        r#"{ENABLE}
import {{ diffs }} from "@knot/diff";
import {{ commands }} from "knot";
await commands.register("try.diff", async () => {{
  await (await diffs.client()).open({{
    original: {{ label: "HEAD", text: "a\nb\nc\nd\ne\nf\n" }},
    modified: {{ label: "Now", text: "a\nB\nc\nd\nE\nf\n" }},
  }});
}});
"#
    );
    let product = TestProduct::launch_with_post_init(vim_and_vcs_packages(), &post_init, cx);
    let window = product.active_window(cx);
    // An open document, so the welcome surface does not hold the empty center.
    let directory = resolved_tempdir();
    std::fs::write(directory.path().join("file.txt"), "text").unwrap();
    window.open_path(&directory.path().join("file.txt"), cx);
    assert_eq!(
        window.run_command("try.diff", cx),
        CommandOutcome::Completed
    );
    wait_until(cx, |cx| !window.composite_links(cx).is_empty());
    window.focus_composite_editor(1, cx);
    let caret = |cx: &mut TestAppContext| window.composite_editors(cx)[1].caret_line;
    for (keys, line) in [("] c", 1), ("] c", 4), ("] c", 1), ("[ c", 4), ("2 [ c", 4)] {
        window.press_each(keys, cx);
        wait_until_eq(cx, |cx| caret(cx), line);
    }
}

/// The inline layout shows the modified editor alone, and Vim follows it.
#[gpui::test]
fn vim_follows_the_modified_editor_of_an_inline_diff(cx: &mut TestAppContext) {
    let post_init = format!("{ENABLE}await settings.set(\"diff.layout\", \"inline\");\n");
    let (_product, window, _directory) = show_diff(&post_init, cx);
    window.focus_composite_editor(0, cx);
    diff_keys(&window, 0, "j x", "one\n‸WO\nthree\n", cx);
    diff_keys(&window, 0, "u", "one\n‸TWO\nthree\n", cx);
}

/// A motion and an edit cost a bounded number of host requests across every
/// extension that reacts to the key: Vim's reads and writes, the status
/// bar's position, word highlight, which clears its highlights on an edit,
/// and Projects, which tracks documents and refreshes the window title.
#[gpui::test]
fn a_key_costs_a_bounded_number_of_requests_across_extensions(cx: &mut TestAppContext) {
    let product = start(
        &[
            "@knot/vim",
            "@knot/search-everywhere",
            "@knot/bookmarks",
            "@knot/projects",
            "@knot/chrome",
            "@knot/word-highlight",
        ],
        cx,
    );
    let test_editor = product.windowed_editor("one two three\nfour five six\nseven eight\n", cx);
    assert_eq!(mode(&test_editor, cx), "normal", "Vim follows the editor");
    // The first key also pays for following the editor.
    test_editor.work_per_key(&["l"], cx);
    let keys = ["j", "w", "x"];
    // At most this many foreground requests per key.
    let bounds = [10, 8, 24];
    let counts = test_editor.work_per_key(&keys, cx);
    let report = keys
        .iter()
        .zip(&counts)
        .map(|(key, counts)| {
            format!(
                "{key}: {} requests {:?}",
                counts.requests.len(),
                counts.requests
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    for (counts, bound) in counts.iter().zip(bounds) {
        assert!(counts.requests.len() <= bound, "\n{report}");
    }
}
