//! The Log tool window over the fake backend.
use gpui::TestAppContext;
use serde_json::{Value, json};

use super::fake::{Repository, uri, workbench_package};
use knot::test_support::{CommandOutcome, TestTree, advance, settle, wait_until, wait_until_eq};

const TOOL: &str = "vcs.log";
const TREE: &str = "vcs.log.tree";
const FILES: &str = "vcs.log.files";
/// The details follow a selection that rests this long.
const REST: std::time::Duration = std::time::Duration::from_millis(150);

/// `refs` and `commits` for `test.vcs.set`: a line of `count` commits with
/// `main` on the last, and `topic` on the second.
fn history(count: usize) -> Value {
    let commits: Vec<Value> = (1..=count)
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
    json!({
        "refs": {
            "head": { "commit": format!("c{count}"), "ref": "main" },
            "refs": [
                { "id": "main", "name": "main", "kind": "branch", "commit": format!("c{count}") },
                { "id": "topic", "name": "topic", "kind": "branch", "commit": "c2" },
            ],
        },
        "commits": commits,
    })
}

fn summaries(numbers: impl Iterator<Item = usize>) -> Vec<String> {
    numbers.map(|number| format!("Commit {number}")).collect()
}

/// A repository of `count` commits, with the log shown.
fn show(count: usize, cx: &mut TestAppContext) -> (Repository, TestTree) {
    let repository = Repository::launch(&[], true, &[], cx);
    repository.set(history(count), cx);
    repository.window.run_command("vcs.showLog", cx);
    let tree = repository.window.tree(TREE, cx);
    let first = summaries((count.saturating_sub(199).max(1)..=count).rev());
    wait_until(cx, |cx| tree.labels(cx) == first);
    (repository, tree)
}

fn choose(repository: &Repository, command: &str, choice: &str, cx: &mut TestAppContext) {
    let outcome = repository
        .window
        .run_command_json(command, json!({ "choice": choice }), cx);
    assert_eq!(outcome, CommandOutcome::Completed);
}

#[gpui::test]
fn the_end_of_the_loaded_commits_loads_the_next_page(cx: &mut TestAppContext) {
    let (repository, tree) = show(450, cx);
    tree.focus(cx);
    repository.window.press("end", cx);
    wait_until(cx, |cx| tree.labels(cx).len() == 400);
    repository.window.press("end", cx);
    wait_until(cx, |cx| tree.labels(cx) == summaries((1..=450).rev()));
}

#[gpui::test]
fn a_refresh_keeps_the_loaded_rows_and_the_selection(cx: &mut TestAppContext) {
    let (repository, tree) = show(450, cx);
    tree.focus(cx);
    repository.window.press("end", cx);
    wait_until(cx, |cx| tree.labels(cx).len() == 400);
    assert_eq!(tree.selected(cx).as_deref(), Some("Commit 251"));
    repository.set(history(451), cx);
    wait_until(cx, |cx| {
        tree.labels(cx).first().map(String::as_str) == Some("Commit 451")
    });
    assert_eq!(tree.labels(cx).len(), 400);
    assert_eq!(tree.selected(cx).as_deref(), Some("Commit 251"));
}

#[gpui::test]
fn the_dropdowns_choose_the_branch_and_the_repository(cx: &mut TestAppContext) {
    let (repository, tree) = show(3, cx);
    let window = &repository.window;
    let name = |path: &std::path::Path| path.file_name().unwrap().to_str().unwrap().to_owned();
    let header = |path, branch: &str| [format!("Commits in {} on {branch}", name(path))];
    let first = repository.root();
    assert_eq!(window.tool_labels(TOOL, cx), header(first, "all branches"));
    choose(&repository, "vcs.log.chooseBranch", "ref:topic", cx);
    wait_until_eq(cx, |cx| tree.labels(cx), ["Commit 2", "Commit 1"]);
    assert_eq!(window.tool_labels(TOOL, cx), header(first, "topic"));

    let other = knot::test_support::resolved_tempdir();
    let root = uri(other.path());
    let mut state = history(5);
    state["repository"] = json!(root);
    repository.set(state, cx);
    window.set_roots(&[&uri(repository.root()), &root], cx);
    settle(cx);
    assert_eq!(window.tool_labels(TOOL, cx), header(first, "topic"));
    let choice = format!("fake\0{}", root.trim_end_matches('/'));
    choose(&repository, "vcs.log.chooseRepository", &choice, cx);
    wait_until(cx, |cx| tree.labels(cx) == summaries((1..=5).rev()));
    assert_eq!(
        window.tool_labels(TOOL, cx),
        header(other.path(), "all branches")
    );
}

#[gpui::test]
fn a_hidden_log_asks_the_backend_nothing_and_refreshes_once_when_shown(cx: &mut TestAppContext) {
    let repository = Repository::launch(&[], true, &[], cx);
    let window = &repository.window;
    repository.set(history(3), cx);
    settle(cx);
    assert!(!window.tool_shown(TOOL, cx));
    assert_eq!(repository.asked(cx), Vec::<Value>::new());

    window.run_command("vcs.showLog", cx);
    let tree = window.tree(TREE, cx);
    wait_until(cx, |cx| tree.labels(cx) == summaries((1..=3).rev()));
    assert_eq!(repository.asked(cx), ["refs", "log"]);

    window.click_tool_button(TOOL, cx);
    wait_until(cx, |cx| !window.tool_shown(TOOL, cx));
    settle(cx);
    repository.set(history(4), cx);
    repository.set(history(5), cx);
    settle(cx);
    assert_eq!(repository.asked(cx), ["refs", "log"]);

    window.click_tool_button(TOOL, cx);
    wait_until(cx, |cx| tree.labels(cx) == summaries((1..=5).rev()));
    assert_eq!(repository.asked(cx), ["refs", "log", "refs", "log"]);
}

#[gpui::test]
fn the_row_menu_copies_the_commit_hash(cx: &mut TestAppContext) {
    let (_repository, tree) = show(3, cx);
    let row = tree.row_id("Commit 2", cx).unwrap();
    assert_eq!(tree.context_menu(&row, cx), ["Copy Commit Hash"]);
    tree.choose_in_context_menu("Copy Commit Hash", cx);
    wait_until(cx, |cx| {
        cx.read_from_clipboard().and_then(|item| item.text()) == Some("c2".to_owned())
    });
}

#[gpui::test]
fn the_palette_finds_the_log_as_git_log(cx: &mut TestAppContext) {
    let search = workbench_package("@knot/search-everywhere");
    let repository = Repository::launch(&[], true, &[search], cx);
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
fn the_pane_follows_the_selected_commit(cx: &mut TestAppContext) {
    let (repository, tree) = show(3, cx);
    let window = &repository.window;
    let files = window.tree(FILES, cx);
    assert_eq!(files.labels(cx), Vec::<String>::new());
    assert_eq!(window.tool_text(TOOL, cx).as_deref(), Some(""));

    tree.focus(cx);
    for (key, number) in [("end", 1), ("up", 2)] {
        window.press(key, cx);
        settle(cx);
        advance(cx, REST);
        wait_until_eq(cx, |cx| files.labels(cx), [format!("{number}.txt")]);
        let text = window.tool_text(TOOL, cx).unwrap();
        assert!(text.starts_with(&format!("c{number}\nAda <ada@example.com>\n")));
        assert!(text.ends_with(&format!("\n\nCommit {number}\n\nWhy {number}.")));
        assert!(tree.is_focused(cx));
    }

    // The selected commit is not in the new history.
    repository.set(history(1), cx);
    wait_until(cx, |cx| tree.labels(cx) == ["Commit 1"]);
    settle(cx);
    advance(cx, REST);
    wait_until(cx, |cx| files.labels(cx).is_empty());
    assert_eq!(window.tool_text(TOOL, cx).as_deref(), Some(""));
}
