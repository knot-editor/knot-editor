//! File status painted on the explorer's rows and on document tabs, over the
//! fake backend.
use gpui::TestAppContext;

use super::fake::{Repository, workbench_package};
use knot::test_support::{TestTree, wait_until, wait_until_eq};

type Decoration = Option<(Option<String>, Option<String>, Option<String>)>;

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

/// A repository with `a.txt` and `src/lib.txt`, where `a.txt` is edited and
/// `src/new.txt` is untracked, shown in the explorer.
fn show(cx: &mut TestAppContext) -> (Repository, TestTree) {
    let repository = Repository::launch(
        &[
            ("a.txt", "b\n"),
            ("src/lib.txt", "lib\n"),
            ("src/new.txt", "new\n"),
        ],
        false,
        &[workbench_package("@knot/explorer")],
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
    let (_repository, tree) = show(cx);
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
fn a_document_tab_takes_the_color_of_its_file(cx: &mut TestAppContext) {
    let (repository, _tree) = show(cx);
    let window = &repository.window;
    window.open_path(&repository.root().join("a.txt"), cx);
    wait_until_eq(
        cx,
        |cx| window.resource_decoration(&repository.file("a.txt"), cx),
        Some((Some("vcs.modified".to_owned()), Some("Modified".to_owned()))),
    );
}

#[gpui::test]
fn a_status_without_changes_clears_the_decorations(cx: &mut TestAppContext) {
    let (repository, tree) = show(cx);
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
