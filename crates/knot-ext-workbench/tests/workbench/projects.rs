//! `@knot/projects` registry behavior in the launched product.

use knot::test_support::settle;

use std::path::Path;

use gpui::TestAppContext;
use serde_json::Value;

use super::bundled::only;
use knot::test_support::{CommandOutcome, TestProduct, TestWindow, wait_until, wait_until_eq};

pub(super) fn file_uri(path: &Path) -> String {
    url::Url::from_file_path(path).unwrap().to_string()
}

pub(super) fn wait_for_prompt(cx: &mut TestAppContext) {
    wait_until(cx, |cx| cx.has_pending_prompt());
}

/// Wait for the notice a failed action raises, and return its message after
/// emptying the history.
pub(super) fn take_notice(product: &TestProduct, cx: &mut TestAppContext) -> String {
    wait_until(cx, |cx| {
        settle(cx);
        !product.notice_messages(cx).is_empty()
    });
    let message = product.notice_messages(cx).pop().unwrap();
    product.clear_notices(cx);
    message
}

/// The product launched with the projects package.
pub(super) struct Projects {
    pub(super) product: TestProduct,
    /// The window the last switch focused.
    pub(super) window: TestWindow,
}

impl Projects {
    pub(super) fn start(cx: &mut TestAppContext) -> Self {
        Self::over(TestProduct::launch(only(&["@knot/projects"]), cx), cx)
    }

    /// Start with native windows, for a test that answers native prompts or
    /// an input.
    pub(super) fn start_windowed(cx: &mut TestAppContext) -> Self {
        Self::over(
            TestProduct::launch_windowed(only(&["@knot/projects"]), cx),
            cx,
        )
    }

    fn over(product: TestProduct, cx: &mut TestAppContext) -> Self {
        // These tests exercise switching a window in place.
        product.set_setting("projects.openInNewWindow", false.into(), cx);
        let window = product.active_window(cx);
        Self { product, window }
    }

    /// Follow the window a switch focused.
    pub(super) fn follow(&mut self, cx: &mut TestAppContext) {
        self.window = self.product.active_window(cx);
    }

    /// Remember `directory` as the project `name` from the focused window,
    /// then follow the window that shows it.
    pub(super) fn create(&mut self, directory: &Path, name: &str, cx: &mut TestAppContext) {
        self.window = create_project(&self.product, &self.window, directory, name, cx);
    }

    /// The registry's projects and sessions, as Copy Projects reports them.
    pub(super) fn list(&self, cx: &mut TestAppContext) -> Value {
        list_projects(&self.window, cx)
    }

    /// The id of the project `name`.
    pub(super) fn id(&self, name: &str, cx: &mut TestAppContext) -> String {
        project_id(&self.list(cx), name)
    }
}

pub(super) fn list_projects(window: &TestWindow, cx: &mut TestAppContext) -> Value {
    assert_eq!(
        window.run_command("projects.list", cx),
        CommandOutcome::Completed
    );
    cx.read(|cx| serde_json::from_str(&cx.read_from_clipboard().unwrap().text().unwrap()).unwrap())
}

pub(super) fn project_id(listed: &Value, name: &str) -> String {
    listed["projects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|project| project["name"] == name)
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// Remember `directory` as a project named `name`, as the caller's window
/// shows it afterwards. A window without roots opens the folder itself;
/// otherwise a fresh window does, and the caller's window then switches to the
/// project, suspending the one it showed.
pub(super) fn create_project(
    product: &TestProduct,
    window: &TestWindow,
    directory: &Path,
    name: &str,
    cx: &mut TestAppContext,
) -> TestWindow {
    let uri = file_uri(directory);
    let in_place = window.roots(cx).is_empty();
    let fresh;
    let opened = if in_place {
        window
    } else {
        fresh = product.new_window(cx);
        &fresh
    };
    opened.set_roots(&[&uri], cx);
    let mut id = None;
    wait_until(cx, |cx| {
        let listed = list_projects(window, cx);
        id = listed["projects"]
            .as_array()
            .unwrap()
            .iter()
            .find(|project| project["roots"][0] == uri.as_str())
            .map(|project| project["id"].as_str().unwrap().to_owned());
        id.is_some()
    });
    let id = id.unwrap();
    // The window shows the project once it is bound; renaming it names it.
    let command = opened.start_command("projects.rename-current", cx);
    opened.wait_for_input(cx);
    opened.press("secondary-a", cx);
    opened.type_input(name, cx);
    opened.press("enter", cx);
    drop(command);
    wait_until(cx, |cx| {
        list_projects(window, cx)["projects"]
            .as_array()
            .unwrap()
            .iter()
            .any(|project| project["id"] == id.as_str() && project["name"] == name)
    });
    if !in_place {
        assert_eq!(
            opened.run_command("window.close", cx),
            CommandOutcome::Completed
        );
        switch_to_project(window, name, cx);
        wait_until(cx, |cx| {
            product.has_active_window(cx) && product.active_window(cx).roots(cx) == [uri.clone()]
        });
    }
    settle(cx);
    if in_place {
        window.clone()
    } else {
        product.active_window(cx)
    }
}

/// Start switching `window` to the project `name` with the Projects picker.
pub(super) fn switch_to_project(window: &TestWindow, name: &str, cx: &mut TestAppContext) {
    let command = window.start_command("projects.open", cx);
    wait_until(cx, |cx| window.transient_open(cx));
    window.type_input(name, cx);
    window.press("enter", cx);
    // The switch runs on; callers wait for its effects, and it may replace the
    // window the command ran in.
    drop(command);
}

fn shows(labels: Vec<String>, label: &str) -> bool {
    labels.iter().any(|shown| shown == label)
}

/// Open the Projects picker in `window` and wait for its rows.
fn open_picker(window: &TestWindow, cx: &mut TestAppContext) -> knot::test_support::TestCommand {
    let command = window.start_command("projects.open", cx);
    wait_until(cx, |cx| !window.picker_labels(cx).is_empty());
    command
}

#[gpui::test]
fn bundled_projects_registry_manages_roots_and_persists(cx: &mut TestAppContext) {
    let mut projects = Projects::start_windowed(cx);

    let project_dir = tempfile::tempdir().unwrap();
    let uri = file_uri(project_dir.path());
    projects.create(project_dir.path(), "Knot Editor", cx);
    // Creating the project replaced the blank window with the project's.
    assert_eq!(projects.window.roots(cx), std::slice::from_ref(&uri));

    let listed = projects.list(cx);
    let id = listed["projects"][0]["id"].as_str().unwrap().to_string();
    assert_eq!(listed["projects"][0]["name"], "Knot Editor");
    assert_eq!(listed["projects"][0]["roots"][0], uri);
    assert_eq!(listed["recentProjectId"], id);
    assert_eq!(listed["sessions"][&id]["state"], "active");

    // The picker lists the project under Open and the folder row below it.
    let command = open_picker(&projects.window, cx);
    assert_eq!(
        projects.window.picker_labels(cx),
        ["Knot Editor", "Open Folder…"]
    );
    projects.window.press("escape", cx);
    drop(command);

    let command = projects.window.start_command("projects.rename-current", cx);
    projects.window.wait_for_input(cx);
    projects.window.press("secondary-a", cx);
    projects.window.type_input("Renamed", cx);
    projects.window.press("enter", cx);
    drop(command);
    wait_until(cx, |cx| {
        projects.list(cx)["projects"][0]["name"] == "Renamed"
    });

    // A reload keeps the record and re-registers the commands.
    projects.product.reload_packages(cx);
    let listed = projects.list(cx);
    assert_eq!(listed["projects"][0]["id"], id);
    assert_eq!(listed["projects"][0]["name"], "Renamed");

    // Forget is an action of the row, and it asks before it forgets.
    let command = open_picker(&projects.window, cx);
    // The rows can open with the folder row alone, and `secondary-k` acts on the
    // selected row.
    wait_until(cx, |cx| {
        projects.window.picker_labels(cx) == ["Renamed", "Open Folder…"]
    });
    projects.window.press("secondary-k", cx);
    // Typing before the row's actions show would filter the projects instead.
    wait_until(cx, |cx| {
        projects
            .window
            .picker_labels(cx)
            .contains(&"Forget…".to_owned())
    });
    projects.window.type_input("Forget", cx);
    wait_until_eq(cx, |cx| projects.window.picker_labels(cx), ["Forget…"]);
    projects.window.press("enter", cx);
    wait_for_prompt(cx);
    cx.simulate_prompt_answer("Forget");
    // The picker reopens on the remaining rows.
    wait_until(cx, |cx| {
        projects.window.picker_labels(cx) == ["Open Folder…"]
    });
    projects.window.press("escape", cx);
    drop(command);
    assert!(projects.list(cx)["projects"].as_array().unwrap().is_empty());
}

#[gpui::test]
fn a_project_whose_folder_is_gone_is_disabled_and_keeps_its_record_until_forgotten(
    cx: &mut TestAppContext,
) {
    let mut projects = Projects::start_windowed(cx);

    let gone_dir = tempfile::tempdir().unwrap();
    let path = gone_dir.path().to_path_buf();
    projects.create(&path, "Gone", cx);
    let other_dir = tempfile::tempdir().unwrap();
    let other_uri = file_uri(other_dir.path());
    projects.create(other_dir.path(), "Other", cx);
    let listed = projects.list(cx);
    let (gone, other) = (project_id(&listed, "Gone"), project_id(&listed, "Other"));
    assert_eq!(listed["sessions"][&gone]["state"], "suspended");
    assert_eq!(listed["sessions"][&other]["state"], "active");

    std::fs::remove_dir_all(&path).unwrap();
    let command = open_picker(&projects.window, cx);
    projects.window.type_input("Gone", cx);
    projects.window.press("enter", cx);
    // Enter on a missing project does nothing: the picker stays open, and the
    // source window stays on its project.
    settle(cx);
    assert_eq!(projects.window.picker_labels(cx), ["Gone"]);
    assert!(!cx.has_pending_prompt());
    projects.window.press("escape", cx);
    drop(command);

    let listed = projects.list(cx);
    assert!(
        listed["projects"]
            .as_array()
            .unwrap()
            .iter()
            .any(|project| project["id"] == gone.as_str())
    );
    assert_eq!(listed["sessions"][&other]["state"], "active");
    assert_eq!(projects.window.roots(cx), [other_uri]);
}

#[gpui::test]
fn choosing_an_open_project_focuses_its_window_and_leaves_this_one(cx: &mut TestAppContext) {
    let mut projects = Projects::start(cx);
    let first_dir = tempfile::tempdir().unwrap();
    let first_uri = file_uri(first_dir.path());
    projects.create(first_dir.path(), "First", cx);
    let first = projects.window;

    let second = projects.product.new_window(cx);
    let second_dir = tempfile::tempdir().unwrap();
    let second_uri = file_uri(second_dir.path());
    // The blank second window is replaced by the new project's window.
    let second = create_project(&projects.product, &second, second_dir.path(), "Second", cx);

    // First has a window, so choosing it from the second window focuses that
    // window instead of replacing this one.
    switch_to_project(&second, "First", cx);
    wait_until(cx, |cx| {
        projects.product.active_window(cx).roots(cx) == [first_uri.clone()]
    });
    assert_eq!(second.roots(cx), [second_uri]);
    assert_eq!(first.roots(cx), [first_uri]);
}

#[gpui::test]
fn opening_a_folder_remembers_it_as_an_unnamed_project(cx: &mut TestAppContext) {
    let projects = Projects::start(cx);
    let directory = tempfile::tempdir().unwrap();
    let uri = file_uri(directory.path());
    let folder = directory.path().file_name().unwrap().to_str().unwrap();

    projects.window.set_roots(&[&uri], cx);
    let mut listed = Value::Null;
    wait_until(cx, |cx| {
        listed = projects.list(cx);
        !listed["projects"].as_array().unwrap().is_empty()
    });
    let project = &listed["projects"][0];
    assert_eq!(project["name"], Value::Null);
    assert_eq!(project["roots"][0], uri);
    let id = project["id"].as_str().unwrap();
    assert_eq!(listed["sessions"][id]["state"], "active");

    // The picker names it after its folder.
    let command = open_picker(&projects.window, cx);
    assert!(shows(projects.window.picker_labels(cx), folder));
    projects.window.press("escape", cx);
    drop(command);
}

/// The suspended projects First and Second, a window on a third project, and
/// a blank window.
struct Suspended {
    projects: Projects,
    blank: TestWindow,
    first: String,
    second: String,
    third: String,
    _directories: [tempfile::TempDir; 3],
}

impl Suspended {
    fn start(cx: &mut TestAppContext) -> Self {
        let mut projects = Projects::start(cx);
        let directories = [(); 3].map(|()| tempfile::tempdir().unwrap());
        for (directory, name) in directories.iter().zip(["First", "Second", "Third"]) {
            projects.create(directory.path(), name, cx);
        }
        let [first, second, third] = directories.each_ref().map(|dir| file_uri(dir.path()));
        Self {
            blank: projects.product.new_window(cx),
            projects,
            first,
            second,
            third,
            _directories: directories,
        }
    }

    /// Wait until the windows show the third project and exactly `others`,
    /// each a window's root or `None` for a window without one.
    fn wait_for_windows(&self, others: &[Option<&String>], cx: &mut TestAppContext) {
        let mut expected: Vec<Vec<String>> = others
            .iter()
            .chain([&Some(&self.third)])
            .map(|root| root.iter().map(|root| (*root).clone()).collect())
            .collect();
        expected.sort();
        wait_until(cx, |cx| {
            let mut roots: Vec<_> = self
                .projects
                .product
                .windows(cx)
                .iter()
                .map(|window| window.roots(cx))
                .collect();
            roots.sort();
            roots == expected
        });
    }
}

/// Open the picker in `window`, filter it to `name`, and press `keys`.
fn pick(window: &TestWindow, name: &str, keys: &str, cx: &mut TestAppContext) {
    let command = open_picker(window, cx);
    window.type_input(name, cx);
    wait_until_eq(cx, |cx| window.picker_labels(cx), [name]);
    window.press(keys, cx);
    // Opening the project runs on; callers wait for its effects.
    drop(command);
}

#[gpui::test]
fn a_project_opens_in_a_new_window_by_default_and_the_alternate_accept_replaces(
    cx: &mut TestAppContext,
) {
    let suspended = Suspended::start(cx);
    let Suspended {
        projects,
        blank,
        first,
        second,
        ..
    } = &suspended;
    projects
        .product
        .set_setting("projects.openInNewWindow", true.into(), cx);

    pick(blank, "First", "enter", cx);
    suspended.wait_for_windows(&[None, Some(first)], cx);
    assert!(blank.is_open(cx));

    pick(blank, "Second", "secondary-enter", cx);
    suspended.wait_for_windows(&[Some(first), Some(second)], cx);
    assert!(!blank.is_open(cx));
}

#[gpui::test]
fn with_the_setting_off_the_alternate_accept_and_the_row_action_open_a_new_window(
    cx: &mut TestAppContext,
) {
    let suspended = Suspended::start(cx);
    let Suspended {
        blank,
        first,
        second,
        ..
    } = &suspended;

    pick(blank, "First", "secondary-enter", cx);
    suspended.wait_for_windows(&[None, Some(first)], cx);

    pick(blank, "Second", "secondary-k", cx);
    wait_until(cx, |cx| {
        shows(blank.picker_labels(cx), "Open in New Window")
    });
    blank.type_input("Open in New Window", cx);
    wait_until_eq(cx, |cx| blank.picker_labels(cx), ["Open in New Window"]);
    blank.press("enter", cx);
    suspended.wait_for_windows(&[None, Some(first), Some(second)], cx);
    assert!(blank.is_open(cx));
}
