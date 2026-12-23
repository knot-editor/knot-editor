//! Changes made outside Knot with the `git` program or on disk, which only
//! the operating system's file events report: the gutter, the explorer's
//! decorations, and the status bar follow them.
use std::path::Path;

use gpui::TestAppContext;

use super::repo::{git, git_trimmed, repository};
use knot::test_support::{
    TestProduct, TestTree, TestWindow, resolved_tempdir, settle, wait_until, wait_until_eq,
};

const BASE: &str = "a\nb\nc\nd\n";

fn uri(path: &Path) -> String {
    url::Url::from_file_path(path).unwrap().to_string()
}

fn bars(window: &TestWindow, cx: &mut TestAppContext) -> Vec<(usize, &'static str, String)> {
    window.gutter_bars(0, cx)
}

/// A watching window showing `file.txt` of a repository whose HEAD holds
/// `BASE`, written as `text`, once its marks are `marks`.
fn open(
    directory: &Path,
    text: &str,
    marks: &[(usize, &'static str, String)],
    cx: &mut TestAppContext,
) -> (TestProduct, TestWindow) {
    repository(directory, &[("file.txt", BASE.as_bytes())]);
    std::fs::write(directory.join("file.txt"), text).unwrap();
    let product = TestProduct::launch(knot_ext_vcs::PACKAGES, cx);
    product.watch_files(cx);
    let window = product.active_window(cx);
    window.set_roots(&[&uri(directory)], cx);
    window.open_path(&directory.join("file.txt"), cx);
    wait_until_eq(cx, |cx| bars(&window, cx), marks);
    (product, window)
}

fn mark(line: usize, color: &str) -> (usize, &'static str, String) {
    (line, "bar", color.to_owned())
}

#[gpui::test]
fn a_commit_clears_the_marks_and_a_soft_reset_brings_them_back(cx: &mut TestAppContext) {
    let directory = resolved_tempdir();
    let added = [mark(4, "diff.added")];
    let (_product, window) = open(directory.path(), "a\nb\nc\nd\ne\n", &added, cx);
    git(directory.path(), &["commit", "-q", "-a", "-m", "more"]);
    wait_until(cx, |cx| bars(&window, cx).is_empty());
    // The soft reset leaves the index holding the line.
    git(directory.path(), &["reset", "-q", "--soft", "HEAD~1"]);
    wait_until_eq(cx, |cx| bars(&window, cx), [mark(4, "diff.added.staged")]);
}

#[gpui::test]
fn a_branch_switch_changes_the_baseline(cx: &mut TestAppContext) {
    let directory = resolved_tempdir();
    let added = [mark(4, "diff.added")];
    let (_product, window) = open(directory.path(), "a\nb\nc\nd\ne\n", &added, cx);
    // A branch whose file already has the added line, reached without
    // touching the working tree.
    git(directory.path(), &["branch", "other"]);
    git(directory.path(), &["checkout", "-q", "other"]);
    git(directory.path(), &["commit", "-q", "-a", "-m", "more"]);
    wait_until(cx, |cx| bars(&window, cx).is_empty());
    git(
        directory.path(),
        &["symbolic-ref", "HEAD", "refs/heads/main"],
    );
    // The index still holds the line.
    wait_until_eq(cx, |cx| bars(&window, cx), [mark(4, "diff.added.staged")]);
}

#[gpui::test]
fn staging_dims_the_hunks_and_unstaging_restores_them(cx: &mut TestAppContext) {
    let directory = resolved_tempdir();
    let modified = [mark(1, "diff.modified")];
    let (_product, window) = open(directory.path(), "a\nB\nc\nd\n", &modified, cx);
    git(directory.path(), &["add", "file.txt"]);
    wait_until_eq(
        cx,
        |cx| bars(&window, cx),
        [mark(1, "diff.modified.staged")],
    );
    git(directory.path(), &["reset", "-q", "file.txt"]);
    wait_until_eq(cx, |cx| bars(&window, cx), modified);
}

#[gpui::test]
fn deleting_the_repository_ends_the_gutter(cx: &mut TestAppContext) {
    let directory = resolved_tempdir();
    let added = [mark(4, "diff.added")];
    let (_product, window) = open(directory.path(), "a\nb\nc\nd\ne\n", &added, cx);
    std::fs::remove_dir_all(directory.path().join(".git")).unwrap();
    wait_until(cx, |cx| bars(&window, cx).is_empty());
}

#[gpui::test]
fn the_status_bar_follows_a_checkout_at_its_right_end(cx: &mut TestAppContext) {
    let directory = resolved_tempdir();
    let root = directory.path();
    repository(root, &[("a.txt", b"a\n")]);
    let product = TestProduct::launch(knot_ext_vcs::PACKAGES, cx);
    product.watch_files(cx);
    let window = product.active_window(cx);
    window.set_roots(&[&uri(root)], cx);
    let shows = |text: &str, cx: &mut TestAppContext| {
        let (_, right) = window.status_bar(cx);
        right.last().is_some_and(|item| item == text)
    };
    wait_until(cx, |cx| shows("main", cx));

    git(root, &["checkout", "-q", "--detach"]);
    let short = git_trimmed(root, &["rev-parse", "--short", "HEAD"]);
    wait_until(cx, |cx| shows(&short, cx));
}

type Decoration = Option<(Option<String>, Option<String>, Option<String>)>;

fn row(tree: &TestTree, label: &str, cx: &mut TestAppContext) -> Decoration {
    let id = tree.row_id(label, cx)?;
    tree.decoration(&id, cx)
}

/// A watching window whose explorer shows `src` of a repository holding
/// `src/lib.txt` and ignoring `build/`.
fn explore(cx: &mut TestAppContext) -> (TestProduct, TestTree, tempfile::TempDir) {
    let directory = resolved_tempdir();
    repository(
        directory.path(),
        &[("src/lib.txt", b"lib\n"), (".gitignore", b"build/\n")],
    );
    let mut packages = knot_ext_vcs::PACKAGES.to_vec();
    packages.push(super::fake::workbench_package("@knot/explorer"));
    let product = TestProduct::launch(Box::leak(packages.into_boxed_slice()), cx);
    product.watch_files(cx);
    let window = product.active_window(cx);
    window.set_roots(&[&uri(directory.path())], cx);
    let tree = window.tree("builtin.explorer", cx);
    wait_until(cx, |cx| tree.labels(cx).iter().any(|label| label == "src"));
    tree.gesture("src", "click", cx);
    wait_until(cx, |cx| {
        tree.labels(cx).iter().any(|label| label == "lib.txt")
    });
    (product, tree, directory)
}

#[gpui::test]
fn an_edit_and_a_new_file_on_disk_update_the_explorer(cx: &mut TestAppContext) {
    let (_product, tree, directory) = explore(cx);
    let root = directory.path();
    // Neither change goes through git, so no metadata watch reports it.
    std::fs::write(root.join("src/lib.txt"), "edited\n").unwrap();
    std::fs::write(root.join("src/second.txt"), "second\n").unwrap();
    let modified = Some((
        Some("vcs.modified".to_owned()),
        Some("text:M".to_owned()),
        Some("Modified".to_owned()),
    ));
    let untracked = Some((
        Some("vcs.untracked".to_owned()),
        Some("text:U".to_owned()),
        Some("Untracked".to_owned()),
    ));
    wait_until_eq(
        cx,
        |cx| (row(&tree, "lib.txt", cx), row(&tree, "second.txt", cx)),
        (modified, untracked),
    );

    std::fs::write(root.join("src/lib.txt"), "lib\n").unwrap();
    std::fs::remove_file(root.join("src/second.txt")).unwrap();
    wait_until_eq(
        cx,
        |cx| (row(&tree, "lib.txt", cx), row(&tree, "second.txt", cx)),
        (None, None),
    );
}

#[gpui::test]
fn output_in_an_ignored_folder_shows_nothing(cx: &mut TestAppContext) {
    let (_product, tree, directory) = explore(cx);
    let root = directory.path();
    std::fs::create_dir_all(root.join("build")).unwrap();
    std::fs::write(root.join("build/out.txt"), "out\n").unwrap();
    // A later change is seen, which means the ignored one was settled before it.
    std::fs::write(root.join("src/lib.txt"), "edited\n").unwrap();
    wait_until(cx, |cx| row(&tree, "lib.txt", cx).is_some());
    assert!(
        tree.row_id("build", cx)
            .is_none_or(|id| tree.decoration(&id, cx).is_none())
    );
}

#[gpui::test]
fn a_commit_made_with_git_clears_the_explorer_decorations(cx: &mut TestAppContext) {
    let (_product, tree, directory) = explore(cx);
    let root = directory.path();
    std::fs::write(root.join("src/lib.txt"), "edited\n").unwrap();
    std::fs::write(root.join("src/second.txt"), "second\n").unwrap();
    wait_until(cx, |cx| {
        row(&tree, "lib.txt", cx).is_some() && row(&tree, "second.txt", cx).is_some()
    });
    git(root, &["add", "-A"]);
    git(root, &["commit", "-q", "-m", "all"]);
    wait_until_eq(
        cx,
        |cx| (row(&tree, "lib.txt", cx), row(&tree, "second.txt", cx)),
        (None, None),
    );
}

#[gpui::test]
fn staging_with_git_moves_a_file_between_the_changes_groups(cx: &mut TestAppContext) {
    let directory = resolved_tempdir();
    let root = directory.path();
    repository(root, &[("a.txt", b"a1\n")]);
    std::fs::write(root.join("a.txt"), "a2\n").unwrap();
    let product = TestProduct::launch(knot_ext_vcs::PACKAGES, cx);
    product.watch_files(cx);
    let window = product.active_window(cx);
    window.set_roots(&[&uri(root)], cx);
    let tree = window.tree("vcs.changes.tree", cx);
    wait_until_eq(
        cx,
        |cx| crate::change_rows(&tree, cx),
        ["Unstaged", "a.txt"],
    );
    git(root, &["add", "a.txt"]);
    wait_until_eq(cx, |cx| crate::change_rows(&tree, cx), ["Staged", "a.txt"]);
}

/// A watching window whose Changes tree shows `a.txt` of a repository,
/// modified.
fn changes(cx: &mut TestAppContext) -> (TestProduct, TestTree, tempfile::TempDir) {
    let directory = resolved_tempdir();
    let root = directory.path();
    repository(root, &[("a.txt", b"a1\n")]);
    std::fs::write(root.join("a.txt"), "a2\n").unwrap();
    let product = TestProduct::launch(knot_ext_vcs::PACKAGES, cx);
    product.watch_files(cx);
    let window = product.active_window(cx);
    window.set_roots(&[&uri(root)], cx);
    let tree = window.tree("vcs.changes.tree", cx);
    wait_until_eq(
        cx,
        |cx| crate::change_rows(&tree, cx),
        ["Unstaged", "a.txt"],
    );
    (product, tree, directory)
}

#[gpui::test]
fn a_commit_made_while_a_status_pull_is_in_flight_empties_the_changes_tree(
    cx: &mut TestAppContext,
) {
    let (_product, tree, directory) = changes(cx);
    let root = directory.path();
    // An edit starts a pull, and the commit follows at once.
    std::fs::write(root.join("a.txt"), "a3\n").unwrap();
    git(root, &["commit", "-q", "-a", "-m", "all"]);
    wait_until_eq(cx, |cx| crate::change_rows(&tree, cx), ["No changes"]);
}

#[gpui::test]
fn a_commit_whose_hook_edits_files_shows_what_the_hook_left(cx: &mut TestAppContext) {
    let (_product, tree, directory) = changes(cx);
    let root = directory.path();
    let hook = root.join(".git/hooks/post-commit");
    std::fs::write(&hook, "#!/bin/sh\nsleep 0.3\necho hook > a.txt\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    git(root, &["commit", "-q", "-a", "-m", "all"]);
    wait_until_eq(
        cx,
        |cx| crate::change_rows(&tree, cx),
        ["Unstaged", "a.txt"],
    );
}

/// A watching window rooted at `root`, with its Changes tree.
fn rooted(root: &Path, cx: &mut TestAppContext) -> (TestProduct, TestTree) {
    let product = TestProduct::launch(knot_ext_vcs::PACKAGES, cx);
    product.watch_files(cx);
    let window = product.active_window(cx);
    window.set_roots(&[&uri(root)], cx);
    let tree = window.tree("vcs.changes.tree", cx);
    (product, tree)
}

fn lists(tree: &TestTree, label: &str, cx: &mut TestAppContext) -> bool {
    tree.labels(cx).iter().any(|row| row == label)
}

#[gpui::test]
fn a_clone_made_inside_a_repository_is_found_and_forgotten_when_deleted(cx: &mut TestAppContext) {
    let directory = resolved_tempdir();
    let root = directory.path();
    repository(root, &[("a.txt", b"a1\n")]);
    std::fs::write(root.join("a.txt"), "a2\n").unwrap();
    let (_product, tree) = rooted(root, cx);
    wait_until(cx, |cx| lists(&tree, "a.txt", cx));

    let clone = root.join("clone");
    repository(&clone, &[("inner.txt", b"i1\n")]);
    std::fs::write(clone.join("inner.txt"), "i2\n").unwrap();
    wait_until(cx, |cx| lists(&tree, "inner.txt", cx));

    std::fs::remove_dir_all(&clone).unwrap();
    wait_until(cx, |cx| !lists(&tree, "inner.txt", cx));
}

#[gpui::test]
fn a_submodule_is_found_when_it_is_checked_out(cx: &mut TestAppContext) {
    let source = resolved_tempdir();
    repository(source.path(), &[("inner.txt", b"i1\n")]);
    let directory = resolved_tempdir();
    let root = directory.path();
    repository(root, &[("a.txt", b"a1\n")]);
    let from = source.path().to_str().unwrap();
    git(root, &["submodule", "add", "-q", from, "module"]);
    git(root, &["commit", "-q", "-m", "module"]);
    git(root, &["submodule", "deinit", "-q", "-f", "module"]);
    std::fs::write(root.join("a.txt"), "a2\n").unwrap();
    let (_product, tree) = rooted(root, cx);
    wait_until(cx, |cx| lists(&tree, "a.txt", cx));

    git(root, &["submodule", "update", "-q", "--init"]);
    std::fs::write(root.join("module/inner.txt"), "i2\n").unwrap();
    wait_until(cx, |cx| lists(&tree, "inner.txt", cx));
}

#[gpui::test]
fn a_repository_made_below_a_root_that_is_in_none_is_found(cx: &mut TestAppContext) {
    let directory = resolved_tempdir();
    let root = directory.path();
    repository(&root.join("one"), &[("a.txt", b"a1\n")]);
    std::fs::write(root.join("one/a.txt"), "a2\n").unwrap();
    let (_product, tree) = rooted(root, cx);
    wait_until(cx, |cx| lists(&tree, "a.txt", cx));

    let two = root.join("group/two");
    repository(&two, &[("b.txt", b"b1\n")]);
    std::fs::write(two.join("b.txt"), "b2\n").unwrap();
    wait_until(cx, |cx| lists(&tree, "b.txt", cx));
}

/// How many debug lines of the Version Control output hold `message`.
fn traced(window: &TestWindow, message: &str, cx: &mut TestAppContext) -> usize {
    window
        .tool_text("vcs.output", cx)
        .map_or(0, |text| text.matches(message).count())
}

/// Stages `a.txt` from the Changes tree of a `changes` window and waits until
/// the watcher has reported the write of the index.
fn stage(product: &TestProduct, tree: &TestTree, cx: &mut TestAppContext) -> TestWindow {
    product.set_setting("vcs.debug", true.into(), cx);
    let window = product.active_window(cx);
    let id = tree.row_id("a.txt", cx).unwrap();
    tree.invoke(&id, "git.stage", cx);
    wait_until_eq(cx, |cx| crate::change_rows(tree, cx), ["Staged", "a.txt"]);
    wait_until(cx, |cx| traced(&window, "(1 relevant)", cx) > 0);
    settle(cx);
    window
}

#[gpui::test]
fn staging_from_knot_refreshes_once(cx: &mut TestAppContext) {
    let (product, tree, _directory) = changes(cx);
    let window = stage(&product, &tree, cx);
    assert_eq!(traced(&window, "changed received", cx), 1);
}

#[gpui::test]
fn staging_with_git_after_staging_from_knot_refreshes(cx: &mut TestAppContext) {
    let (product, tree, directory) = changes(cx);
    let window = stage(&product, &tree, cx);
    git(directory.path(), &["reset", "-q", "a.txt"]);
    wait_until_eq(
        cx,
        |cx| crate::change_rows(&tree, cx),
        ["Unstaged", "a.txt"],
    );
    assert_eq!(traced(&window, "changed received", cx), 2);
}

#[gpui::test]
fn staging_with_git_while_knot_stages_refreshes(cx: &mut TestAppContext) {
    let (_product, tree, directory) = changes(cx);
    let root = directory.path();
    std::fs::write(root.join("b.txt"), "b\n").unwrap();
    wait_until(cx, |cx| lists(&tree, "b.txt", cx));
    let id = tree.row_id("a.txt", cx).unwrap();
    tree.invoke(&id, "git.stage", cx);
    // As soon as Knot's write lands, before the watcher reports it.
    wait_until(cx, |_| {
        !super::repo::cached_changes(root, "a.txt").is_empty()
    });
    git(root, &["add", "b.txt"]);
    wait_until_eq(
        cx,
        |cx| crate::change_rows(&tree, cx),
        ["Staged", "a.txt", "b.txt"],
    );
}
