//! The bundled tasks package, serving task definitions to personal and folder
//! config.
use gpui::TestAppContext;

use super::bundled::only;
use knot::test_support::{TestProduct, wait_until, wait_until_eq};

const CONFIG: &str = r#"
import { commands } from "knot";
import { tasks } from "@knot/tasks";
const client = await tasks.client();
await client.define({ label: "Shell line", command: "make" });
await client.define({ label: "Program", command: { program: "cargo", args: ["test"] }, folder: "file:///repo" });
await client.define({
  label: "Computed",
  command: (context) => `echo ${context.line}`,
  cwd: (context) => context.root ?? "file:///repo",
  env: () => ({ A: "1", B: null }),
});
await commands.register("test.defined", () => {});
"#;

#[gpui::test]
fn config_defines_tasks_with_values_and_functions(cx: &mut TestAppContext) {
    let product = TestProduct::start_with_post_init(only(&["@knot/tasks"]), Some(CONFIG), cx);
    wait_until(cx, |cx| product.command_names(cx).contains("test.defined"));
    let names = product.command_names(cx);
    assert!(names.contains("tasks.run") && names.contains("tasks.rerun-last"));
}

fn defining(label: &str) -> String {
    format!(
        r#"import {{ commands }} from "knot";
import {{ tasks }} from "@knot/tasks";
await (await tasks.client()).define({{ label: "{label}", command: "make" }});
await commands.register("folder.{label}", () => {{}});
"#
    )
}

#[gpui::test]
fn editing_a_folder_config_replaces_its_tasks(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(directory.path()).unwrap();
    std::fs::create_dir(root.join(".knot")).unwrap();
    let init = root.join(".knot/init.js");
    std::fs::write(&init, defining("before")).unwrap();
    let product = TestProduct::launch(only(&["@knot/tasks"]), cx);
    product.watch_files(cx);
    let window = product.active_window(cx);
    window.set_roots(&[url::Url::from_file_path(&root).unwrap().as_str()], cx);
    wait_until(cx, |cx| product.command_names(cx).contains("folder.before"));

    std::fs::write(&init, defining("after")).unwrap();
    wait_until(cx, |cx| product.command_names(cx).contains("folder.after"));
    let _running = window.start_command("tasks.run", cx);
    wait_until(cx, |cx| window.transient_open(cx));
    assert_eq!(window.picker_labels(cx), ["after"]);
}

#[gpui::test]
fn a_task_is_given_the_file_and_line_of_the_editor(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(directory.path()).unwrap();
    std::fs::write(root.join("a.txt"), "a\nb\nc\n").unwrap();
    let config = r#"import { commands } from "knot";
import { tasks } from "@knot/tasks";
await (await tasks.client()).define({
  label: "Where",
  command: (context) => `echo ${context.uri.split("/").pop()}:${context.line} >> ran`,
});
await commands.register("test.defined", () => {});
"#;
    let product = TestProduct::launch_with_post_init(only(&["@knot/tasks"]), config, cx);
    let window = product.active_window(cx);
    window.set_roots(&[url::Url::from_file_path(&root).unwrap().as_str()], cx);
    window.open_path(&root.join("a.txt"), cx);
    wait_until(cx, |cx| product.command_names(cx).contains("test.defined"));

    window.press("down down", cx);
    let _running = window.start_command("tasks.run", cx);
    wait_until(cx, |cx| window.transient_open(cx));
    window.press("enter", cx);
    // `cmd.exe` echoes the space before the redirection and ends lines with CRLF.
    let ran = || {
        let text = std::fs::read_to_string(root.join("ran")).unwrap_or_default();
        text.trim().to_owned()
    };
    wait_until_eq(cx, |_| ran(), "a.txt:2");
}

const TASKS: &str = "builtin.tasks";

#[gpui::test]
fn a_task_runs_in_the_tasks_window_and_running_it_again_shows_the_window(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let runs = directory.path().join("runs");
    let config = format!(
        r#"import {{ commands }} from "knot";
import {{ tasks }} from "@knot/tasks";
await (await tasks.client()).define({{ label: "Count", command: "echo run >> runs", cwd: "{}" }});
await commands.register("test.defined", () => {{}});
"#,
        url::Url::from_directory_path(directory.path()).unwrap()
    );
    let count = || std::fs::read_to_string(&runs).map_or(0, |text| text.lines().count());
    let product = TestProduct::launch_with_post_init(only(&["@knot/tasks"]), &config, cx);
    let window = product.active_window(cx);
    wait_until(cx, |cx| product.command_names(cx).contains("test.defined"));
    wait_until(cx, |cx| window.has_tool(TASKS, cx));
    assert!(!window.tool_shown(TASKS, cx));

    // Showing the empty window opens the Run Task picker.
    window.click_tool_button(TASKS, cx);
    wait_until_eq(cx, |cx| window.picker_labels(cx), vec!["Count".to_owned()]);
    window.press("enter", cx);
    wait_until_eq(cx, |cx| window.terminals(TASKS, cx).len(), 1);
    assert!(
        window.terminals(TASKS, cx)[0].0,
        "the task is in the Tasks window"
    );
    wait_until_eq(cx, |_| count(), 1);

    window.run_command("builtin.tasks.toggle", cx);
    wait_until(cx, |cx| !window.tool_shown(TASKS, cx));
    window.run_command("tasks.rerun-last", cx);
    wait_until(cx, |cx| window.tool_shown(TASKS, cx));
    wait_until_eq(cx, |_| count(), 2);
    assert_eq!(window.terminals(TASKS, cx).len(), 1);
}
