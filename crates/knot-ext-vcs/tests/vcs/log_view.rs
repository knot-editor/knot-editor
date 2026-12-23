//! The Log tool window over the fake backend.
use gpui::TestAppContext;
use serde_json::{Value, json};

use super::fake::{Repository, uri, workbench_package};
use super::texts;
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

/// The lines under the files of the selected commit.
fn message(repository: &Repository, cx: &mut TestAppContext) -> Vec<String> {
    let label = repository.window.tool_labels(TOOL, cx).remove(1);
    label.split('\n').map(str::to_owned).collect()
}

/// The header over the commits.
fn header(repository: &Repository, cx: &mut TestAppContext) -> String {
    repository.window.tool_labels(TOOL, cx).remove(0)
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
    let titled = |path, branch: &str| format!("Commits in {} on {branch}", name(path));
    let first = repository.root();
    assert_eq!(header(&repository, cx), titled(first, "all branches"));
    choose(&repository, "vcs.log.chooseBranch", "ref:topic", cx);
    wait_until_eq(cx, |cx| tree.labels(cx), ["Commit 2", "Commit 1"]);
    assert_eq!(header(&repository, cx), titled(first, "topic"));

    let other = knot::test_support::resolved_tempdir();
    let root = uri(other.path());
    let mut state = history(5);
    state["repository"] = json!(root);
    repository.set(state, cx);
    window.set_roots(&[&uri(repository.root()), &root], cx);
    settle(cx);
    assert_eq!(header(&repository, cx), titled(first, "topic"));
    let choice = format!("fake\0{}", root.trim_end_matches('/'));
    choose(&repository, "vcs.log.chooseRepository", &choice, cx);
    wait_until(cx, |cx| tree.labels(cx) == summaries((1..=5).rev()));
    assert_eq!(
        header(&repository, cx),
        titled(other.path(), "all branches")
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
    assert_eq!(message(&repository, cx), ["Select a commit"]);

    tree.focus(cx);
    for (key, number) in [("end", 1), ("up", 2)] {
        window.press(key, cx);
        settle(cx);
        advance(cx, REST);
        wait_until_eq(cx, |cx| files.labels(cx), [format!("{number}.txt")]);
        let lines = message(&repository, cx);
        assert_eq!(lines[0], format!("Commit {number}"));
        assert!(lines[1].starts_with("Ada · ") && lines[1].ends_with(&format!(" · c{number}")));
        assert_eq!(lines[2..], [String::new(), format!("Why {number}.")]);
        assert!(tree.is_focused(cx));
    }

    // The selected commit is not in the new history.
    repository.set(history(1), cx);
    wait_until(cx, |cx| tree.labels(cx) == ["Commit 1"]);
    settle(cx);
    advance(cx, REST);
    wait_until(cx, |cx| files.labels(cx).is_empty());
    assert_eq!(message(&repository, cx), ["Select a commit"]);
}

#[gpui::test]
fn a_commits_rows_look_like_those_of_the_changes_view(cx: &mut TestAppContext) {
    let (repository, tree) = show(1, cx);
    let window = &repository.window;
    let files = |status: &str| json!([{ "file": repository.file("src/a.txt"), "status": status }]);
    let mut state = history(1);
    state["commits"][0]["files"] = files("deleted");
    state["refs"]["refs"][1]["commit"] = json!("c1");
    repository.set(state, cx);
    // The working tree says otherwise.
    repository.set_status(&[("Changes", &[("src/a.txt", "modified")])], cx);
    let commit = window.tree(FILES, cx);
    let shown = |tree: &TestTree, cx: &mut TestAppContext| {
        let row = tree.row_id("a.txt", cx)?;
        tree.decoration(&row, cx)
    };
    tree.focus(cx);
    window.press("end", cx);
    settle(cx);
    advance(cx, REST);
    wait_until_eq(cx, |cx| commit.labels(cx), ["a.txt"]);
    let deleted = shown(&commit, cx);
    assert_eq!(
        deleted,
        Some((
            Some("vcs.deleted".into()),
            Some("text:D".into()),
            Some("Deleted".into())
        ))
    );

    repository.set_status(&[("Changes", &[("src/a.txt", "deleted")])], cx);
    window.run_command("vcs.showChanges", cx);
    let changes = window.tree("vcs.changes.tree", cx);
    wait_until(cx, |cx| shown(&changes, cx) == deleted);
}

/// Two commits that changed files in every way, with the log shown: `c2` over
/// `c1`, each file's text naming the commit.
fn show_changes(cx: &mut TestAppContext) -> (Repository, TestTree, TestTree) {
    let repository = Repository::launch(&[], true, &[], cx);
    let file = |name: &str| repository.file(name);
    let mut state = history(2);
    state["commits"][0]["files"] = json!([
        { "file": file("added.txt"), "status": "added" },
        { "file": file("binary.txt"), "status": "modified" },
        { "file": file("gone.txt"), "status": "deleted" },
        { "file": file("modified.txt"), "status": "modified" },
        { "file": file("new.txt"), "status": "renamed", "oldFile": file("old.txt") },
    ]);
    state["commits"][0]["texts"] = json!({
        file("added.txt"): "added 2\n",
        file("modified.txt"): "modified 2\n",
        file("new.txt"): "new 2\n",
    });
    state["commits"][1]["files"] = json!([{ "file": file("modified.txt"), "status": "added" }]);
    state["commits"][1]["texts"] = json!({
        file("binary.txt"): "text 1\n",
        file("gone.txt"): "gone 1\n",
        file("modified.txt"): "modified 1\n",
        file("old.txt"): "old 1\n",
    });
    repository.set(state, cx);
    repository.window.run_command("vcs.showLog", cx);
    let tree = repository.window.tree(TREE, cx);
    wait_until_eq(cx, |cx| tree.labels(cx), ["Commit 2", "Commit 1"]);
    let files = repository.window.tree(FILES, cx);
    select(&repository, &tree, "home", cx);
    wait_until(cx, |cx| files.labels(cx).len() == 5);
    (repository, tree, files)
}

/// Selects a commit with `key` and lets the selection rest.
fn select(repository: &Repository, tree: &TestTree, key: &str, cx: &mut TestAppContext) {
    tree.focus(cx);
    repository.window.press(key, cx);
    settle(cx);
    advance(cx, REST);
}

fn pair(original: &str, modified: &str) -> Vec<(String, String)> {
    vec![(original.to_owned(), modified.to_owned())]
}

#[gpui::test]
fn a_click_previews_what_the_commit_did_to_a_file(cx: &mut TestAppContext) {
    let (repository, _tree, files) = show_changes(cx);
    let window = &repository.window;
    for (name, texts_shown, labels) in [
        ("added.txt", pair("", "added 2\n"), ["Empty", "c2"]),
        (
            "modified.txt",
            pair("modified 1\n", "modified 2\n"),
            ["c1", "c2"],
        ),
        ("gone.txt", pair("gone 1\n", ""), ["c1", "Empty"]),
        ("new.txt", pair("old 1\n", "new 2\n"), ["c1", "c2"]),
    ] {
        files.gesture(name, "click", cx);
        wait_until_eq(cx, |cx| texts(window, cx), texts_shown);
        assert_eq!(window.composite_titles(cx), [format!("Diff: {name} (c2)")]);
        assert_eq!(window.composite_labels(cx), labels);
        assert_eq!(window.composite_previews(cx), [true]);
        assert!(files.is_focused(cx), "a click keeps the list focused");
    }

    // A binary file has no diff, and leaves the one shown.
    files.gesture("binary.txt", "click", cx);
    wait_until_eq(
        cx,
        |cx| window.message(cx),
        Some("This file is binary, so its changes cannot be shown.".to_owned()),
    );
    assert_eq!(window.composite_titles(cx), ["Diff: new.txt (c2)"]);
}

#[gpui::test]
fn each_commit_and_file_has_one_diff_which_enter_keeps(cx: &mut TestAppContext) {
    let (repository, tree, files) = show_changes(cx);
    let window = &repository.window;
    files.gesture("modified.txt", "click", cx);
    wait_until_eq(cx, |cx| window.composite_previews(cx), [true]);
    files.gesture("modified.txt", "enter", cx);
    wait_until_eq(cx, |cx| window.composite_previews(cx), [false]);
    assert!(!files.is_focused(cx), "Enter focuses the diff");

    // The same file of another commit has a diff of its own.
    select(&repository, &tree, "end", cx);
    wait_until_eq(cx, |cx| files.labels(cx), ["modified.txt"]);
    files.gesture("modified.txt", "doubleClick", cx);
    let both = ["Diff: modified.txt (c2)", "Diff: modified.txt (c1)"];
    wait_until_eq(cx, |cx| window.composite_titles(cx), both);

    select(&repository, &tree, "home", cx);
    wait_until(cx, |cx| files.labels(cx).len() == 5);
    files.gesture("modified.txt", "click", cx);
    settle(cx);
    assert_eq!(window.composite_titles(cx), both);
    assert_eq!(window.composite_previews(cx), [false, false]);
}

/// Types `text` into the log's filter input and accepts it.
fn filter(repository: &Repository, text: &str, cx: &mut TestAppContext) {
    let window = &repository.window;
    let _filter = window.start_command("vcs.log.filter", cx);
    wait_until(cx, |cx| window.transient_open(cx));
    window.press("secondary-a", cx);
    window.type_input(text, cx);
    window.press("enter", cx);
    wait_until(cx, |cx| !window.transient_open(cx));
}

#[gpui::test]
fn a_filter_lists_the_matching_commits_until_cleared(cx: &mut TestAppContext) {
    let (repository, tree) = show(3, cx);
    let window = &repository.window;
    let mut state = history(3);
    state["commits"][1]["author"] = json!("Bob Ray");
    repository.set(state, cx);
    let all = summaries((1..=3).rev());
    let unfiltered = header(&repository, cx);
    let buttons = |cx: &mut TestAppContext| {
        let buttons = window.tool_buttons(TOOL, cx).into_iter();
        buttons.map(|(label, _)| label).collect::<Vec<_>>()
    };
    let clearable = |cx: &mut TestAppContext| buttons(cx).contains(&"Clear Filter".to_owned());
    assert!(buttons(cx).contains(&"Filter Commits".to_owned()));
    assert!(!clearable(cx));
    for (text, found, suffix) in [
        ("COMMIT 1", vec!["Commit 1"], " matching COMMIT 1"),
        ("author:bob ray", vec!["Commit 2"], " by bob ray"),
        ("absent", vec!["No matching commits"], " matching absent"),
    ] {
        filter(&repository, text, cx);
        wait_until_eq(cx, |cx| tree.labels(cx), found);
        assert_eq!(header(&repository, cx), format!("{unfiltered}{suffix}"));
        assert!(clearable(cx));
    }
    window.run_command("vcs.log.clearFilter", cx);
    wait_until(cx, |cx| tree.labels(cx) == all);
    assert_eq!(header(&repository, cx), unfiltered);
    assert!(!clearable(cx));
}

/// Three commits of a file: `c1` adds `old.txt`, `c2` renames it to
/// `new.txt`, and `c3` edits that. A last one changes another file.
fn renamed(repository: &Repository, cx: &mut TestAppContext) {
    let (old, new) = (repository.file("old.txt"), repository.file("new.txt"));
    let mut state = history(4);
    let commits = state["commits"].as_array_mut().unwrap();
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
        commits[commit]["files"] = files;
        commits[commit]["texts"] = texts;
    }
    repository.set(state, cx);
}

/// The commits in the tab with the history of `file`.
fn history_tree(repository: &Repository, file: &str, cx: &mut TestAppContext) -> TestTree {
    let key = format!("commits:{}", repository.file(file));
    repository.window.member_tree(TREE, &key, cx)
}

/// Opens `file` in the editor and shows its history.
fn show_history(repository: &Repository, file: &str, cx: &mut TestAppContext) -> TestTree {
    let window = &repository.window;
    window.open_path(&repository.root().join(file), cx);
    window.run_command("vcs.showFileHistory", cx);
    history_tree(repository, file, cx)
}

#[gpui::test]
fn a_files_history_opens_its_diffs_across_a_rename(cx: &mut TestAppContext) {
    let repository = Repository::launch(&[("new.txt", "three\n")], true, &[], cx);
    let window = &repository.window;
    renamed(&repository, cx);
    assert!(!window.tool_shown(TOOL, cx));
    let tree = show_history(&repository, "new.txt", cx);
    wait_until_eq(
        cx,
        |cx| tree.labels(cx),
        ["Commit 3", "Commit 2", "Commit 1"],
    );
    assert!(window.tool_shown(TOOL, cx));
    assert!(header(&repository, cx).ends_with(" that changed new.txt"));

    for (commit, title, shown) in [
        ("Commit 3", "Diff: new.txt (c3)", pair("two\n", "three\n")),
        ("Commit 2", "Diff: new.txt (c2)", pair("one\n", "two\n")),
        ("Commit 1", "Diff: old.txt (c1)", pair("", "one\n")),
    ] {
        tree.gesture(commit, "click", cx);
        wait_until_eq(cx, |cx| texts(window, cx), shown);
        assert_eq!(window.composite_titles(cx), [title]);
        assert_eq!(window.composite_previews(cx), [true]);
        assert!(tree.is_focused(cx), "a click keeps the list focused");
    }

    // The diff follows the keys too, once the selection rests.
    settle(cx);
    advance(cx, REST);
    for (key, title) in [
        ("up", "Diff: new.txt (c2)"),
        ("up", "Diff: new.txt (c3)"),
        ("end", "Diff: old.txt (c1)"),
    ] {
        select(&repository, &tree, key, cx);
        wait_until_eq(cx, |cx| window.composite_titles(cx), [title]);
        assert_eq!(window.composite_previews(cx), [true]);
        assert!(tree.is_focused(cx), "the keys keep the list focused");
    }
}

#[gpui::test]
fn each_history_is_a_tab_with_its_own_branch_and_selection(cx: &mut TestAppContext) {
    let files = [("new.txt", "three\n"), ("other.txt", "other\n")];
    let repository = Repository::launch(&files, true, &[], cx);
    let window = &repository.window;
    let other = repository.file("other.txt");
    renamed(&repository, cx);
    window.run_command("vcs.showLog", cx);
    let log = window.tree(TREE, cx);
    wait_until(cx, |cx| log.labels(cx).len() == 4);
    assert_eq!(window.tool_tabs(TOOL, cx), None);
    select(&repository, &log, "home", cx);

    let new = show_history(&repository, "new.txt", cx);
    wait_until(cx, |cx| new.labels(cx).len() == 3);
    assert!(new.is_focused(cx));
    choose(&repository, "vcs.log.chooseBranch", "ref:topic", cx);
    wait_until(cx, |cx| new.labels(cx) != summaries((1..=3).rev()));
    let on_topic = new.labels(cx);
    let empty = show_history(&repository, "other.txt", cx);
    wait_until_eq(cx, |cx| empty.labels(cx), ["No matching commits"]);
    let titles = |names: &[&str]| {
        names
            .iter()
            .map(|&name| name.to_owned())
            .collect::<Vec<_>>()
    };
    let all = titles(&["Log", "new.txt", "other.txt"]);
    assert_eq!(window.tool_tabs(TOOL, cx), Some((all.clone(), 2)));

    // The same file again shows its tab, as it was left.
    show_history(&repository, "new.txt", cx);
    wait_until_eq(cx, |cx| window.tool_tabs(TOOL, cx), Some((all.clone(), 1)));
    assert_eq!(new.labels(cx), on_topic);

    // The log kept its rows and selection, and only the tab shown asks.
    window.click_tool_tab(0, false, cx);
    assert_eq!(window.tool_tabs(TOOL, cx), Some((all, 0)));
    assert!(log.is_focused(cx));
    assert_eq!(log.selected(cx).as_deref(), Some("Commit 4"));
    let before = repository.asked(cx).len();
    let mut state = history(5);
    state["commits"][0]["files"] = json!([{ "file": other, "status": "modified" }]);
    repository.set(state, cx);
    wait_until(cx, |cx| log.labels(cx).len() == 5);
    settle(cx);
    assert_eq!(repository.asked(cx)[before..], ["refs", "log"]);
    window.click_tool_tab(2, false, cx);
    wait_until_eq(cx, |cx| empty.labels(cx), ["Commit 5"]);
    assert_eq!(
        repository.asked(cx)[before..],
        ["refs", "log", "refs", "log"]
    );

    // Closing the tab shown shows its neighbor, and the log alone has no strip.
    window.click_tool_tab(2, true, cx);
    wait_until_eq(
        cx,
        |cx| window.tool_tabs(TOOL, cx),
        Some((titles(&["Log", "new.txt"]), 1)),
    );
    window.click_tool_tab(1, true, cx);
    wait_until_eq(cx, |cx| window.tool_tabs(TOOL, cx), None);
    assert_eq!(log.labels(cx).len(), 5);
    assert_eq!(log.selected(cx).as_deref(), Some("Commit 4"));
}

#[gpui::test]
fn a_file_outside_any_repository_has_no_history(cx: &mut TestAppContext) {
    let repository = Repository::launch(&[], true, &[], cx);
    let window = &repository.window;
    let other = knot::test_support::resolved_tempdir();
    let file = other.path().join("loose.txt");
    std::fs::write(&file, "loose\n").unwrap();
    window.open_path(&file, cx);
    window.run_command("vcs.showFileHistory", cx);
    wait_until_eq(
        cx,
        |cx| window.message(cx),
        Some("This file is not in a repository, so it has no history.".to_owned()),
    );
    assert!(!window.tool_shown(TOOL, cx));
}

#[gpui::test]
fn the_menu_of_a_file_in_the_explorer_shows_its_history(cx: &mut TestAppContext) {
    const ITEM: &str = "Show File History";
    let explorer = workbench_package("@knot/explorer");
    let repository = Repository::launch(&[("new.txt", "three\n")], true, &[explorer], cx);
    let window = &repository.window;
    renamed(&repository, cx);
    let files = window.tree("builtin.explorer", cx);
    wait_until(cx, |cx| files.row_id("new.txt", cx).is_some());
    let row = files.row_id("new.txt", cx).unwrap();
    let menu = files.context_menu(&row, cx);
    assert!(menu.contains(&ITEM.to_owned()), "{menu:?}");
    files.choose_in_context_menu(ITEM, cx);
    let tree = history_tree(&repository, "new.txt", cx);
    wait_until_eq(
        cx,
        |cx| tree.labels(cx),
        ["Commit 3", "Commit 2", "Commit 1"],
    );
}
