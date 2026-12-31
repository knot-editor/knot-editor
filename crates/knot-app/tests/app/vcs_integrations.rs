//! Integration between `@knot/vcs` and bundled workbench packages (Explorer and
//! Search Everywhere).

use gpui::TestAppContext;
use knot::test_support::git::{git, repository};
use knot::test_support::{TestProduct, TestTree, resolved_tempdir, wait_until, wait_until_eq};
use serde_json::{Value, json};

use super::fake::{Repository, uri};

type Decoration = Option<(Option<String>, Option<String>, Option<String>)>;

fn package(name: &str) -> knot_bundled::BundledSource {
    *knot_app::packages()
        .iter()
        .find(|package| package.manifest.contains(&format!("\"name\": \"{name}\"")))
        .unwrap_or_else(|| panic!("unknown bundled package {name}"))
}

fn shown(color: &str, badge: &str, tooltip: &str) -> Decoration {
    Some((
        Some(color.to_owned()),
        Some(format!("text:{badge}")),
        Some(tooltip.to_owned()),
    ))
}

fn row(tree: &TestTree, label: &str, cx: &mut TestAppContext) -> Decoration {
    let id = tree.row_id(label, cx)?;
    tree.decoration(&id, cx)
}

/// A watching window whose explorer shows `src` of a real git repository
/// holding `src/lib.txt` and ignoring `build/`.
fn explore(cx: &mut TestAppContext) -> (TestProduct, TestTree, tempfile::TempDir) {
    let directory = resolved_tempdir();
    repository(
        directory.path(),
        &[("src/lib.txt", b"lib\n"), (".gitignore", b"build/\n")],
    );
    let mut packages = knot_ext_vcs::PACKAGES.to_vec();
    packages.push(package("@knot/explorer"));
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
    let modified = shown("vcs.modified", "M", "Modified");
    let untracked = shown("vcs.untracked", "U", "Untracked");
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

/// A fake repository with `a.txt` and `src/lib.txt`, where `a.txt` is edited
/// and `src/new.txt` is untracked, shown in the explorer.
fn show_decorated_explorer(cx: &mut TestAppContext) -> (Repository, TestTree) {
    let repository = Repository::launch(
        &[
            ("a.txt", "b\n"),
            ("src/lib.txt", "lib\n"),
            ("src/new.txt", "new\n"),
        ],
        false,
        &[package("@knot/explorer")],
        cx,
    );
    repository.set_status(
        &[
            ("Unstaged", &[("a.txt", "modified")]),
            ("Untracked", &[("src/new.txt", "untracked")]),
        ],
        cx,
    );
    let tree = repository.window.tree("builtin.explorer", cx);
    wait_until(cx, |cx| tree.labels(cx).iter().any(|label| label == "src"));
    tree.gesture("src", "click", cx);
    wait_until(cx, |cx| {
        tree.labels(cx).iter().any(|label| label == "new.txt")
    });
    (repository, tree)
}

#[gpui::test]
fn the_explorer_shows_each_changed_file_and_the_folders_that_hold_changes(cx: &mut TestAppContext) {
    let (_repository, tree) = show_decorated_explorer(cx);
    wait_until_eq(
        cx,
        |cx| row(&tree, "a.txt", cx),
        shown("vcs.modified", "M", "Modified"),
    );
    assert_eq!(
        row(&tree, "new.txt", cx),
        shown("vcs.untracked", "U", "Untracked")
    );
    assert_eq!(row(&tree, "lib.txt", cx), None);
    // The folder takes its color without a badge or a tooltip.
    assert_eq!(
        row(&tree, "src", cx),
        Some((Some("vcs.untracked".to_owned()), None, None))
    );
}

#[gpui::test]
fn a_status_without_changes_clears_the_decorations(cx: &mut TestAppContext) {
    let (repository, tree) = show_decorated_explorer(cx);
    let window = &repository.window;
    window.open_path(&repository.root().join("a.txt"), cx);
    wait_until(cx, |cx| row(&tree, "a.txt", cx).is_some());

    repository.set_status(&[], cx);
    wait_until_eq(
        cx,
        |cx| {
            ["a.txt", "new.txt", "src"]
                .map(|label| row(&tree, label, cx))
                .to_vec()
        },
        [None, None, None],
    );
    assert_eq!(
        window.resource_decoration(&repository.file("a.txt"), cx),
        None
    );
}

#[gpui::test]
fn the_palette_finds_the_log_as_git_log(cx: &mut TestAppContext) {
    let repository = Repository::launch(&[], true, &[package("@knot/search-everywhere")], cx);
    let window = &repository.window;
    for query in ["git log", "vcs log", "commit history"] {
        let _palette = window.start_command("workbench.show-command-palette", cx);
        wait_until(cx, |cx| !window.picker_labels(cx).is_empty());
        window.type_input(query, cx);
        wait_until(cx, |cx| {
            window.picker_labels(cx).first().map(String::as_str) == Some("VCS: Show Log")
        });
        window.press("escape", cx);
        wait_until(cx, |cx| window.picker_labels(cx).is_empty());
    }
}

#[gpui::test]
fn the_menu_of_a_file_in_the_explorer_shows_its_history(cx: &mut TestAppContext) {
    const ITEM: &str = "Show File History";
    let repository = Repository::launch(
        &[("new.txt", "three\n")],
        true,
        &[package("@knot/explorer")],
        cx,
    );
    let window = &repository.window;
    let (old, new) = (repository.file("old.txt"), repository.file("new.txt"));
    let commits: Vec<Value> = (1..=4)
        .rev()
        .map(|number| {
            json!({
                "id": format!("c{number}"),
                "parents": if number == 1 { vec![] } else { vec![format!("c{}", number - 1)] },
                "author": "Ada",
                "email": "ada@example.com",
                "date": 1_900_000_000_000_u64,
                "summary": format!("Commit {number}"),
                "message": format!("Commit {number}\n\nWhy {number}."),
                "files": [{ "file": format!("file:///r/src/{number}.txt"), "status": "modified" }],
            })
        })
        .collect();
    let mut state = json!({
        "refs": {
            "head": { "commit": "c4", "ref": "main" },
            "refs": [
                { "id": "main", "name": "main", "kind": "branch", "commit": "c4" },
                { "id": "topic", "name": "topic", "kind": "branch", "commit": "c2" },
            ],
        },
        "commits": commits,
    });
    let entries = state["commits"].as_array_mut().unwrap();
    for (commit, files, texts) in [
        (
            1,
            json!([{ "file": new, "status": "modified" }]),
            json!({ new.as_str(): "three\n" }),
        ),
        (
            2,
            json!([{ "file": new, "status": "renamed", "oldFile": old }]),
            json!({ new.as_str(): "two\n" }),
        ),
        (
            3,
            json!([{ "file": old, "status": "added" }]),
            json!({ old.as_str(): "one\n" }),
        ),
    ] {
        entries[commit]["files"] = files;
        entries[commit]["texts"] = texts;
    }
    repository.set(state, cx);

    let files = window.tree("builtin.explorer", cx);
    wait_until(cx, |cx| files.row_id("new.txt", cx).is_some());
    let row = files.row_id("new.txt", cx).unwrap();
    let menu = files.context_menu(&row, cx);
    assert!(menu.contains(&ITEM.to_owned()), "{menu:?}");
    files.choose_in_context_menu(ITEM, cx);
    let key = format!("commits:{}", repository.file("new.txt"));
    let tree = window.member_tree("vcs.log.tree", &key, cx);
    wait_until_eq(
        cx,
        |cx| tree.labels(cx),
        ["Commit 3", "Commit 2", "Commit 1"],
    );
}
