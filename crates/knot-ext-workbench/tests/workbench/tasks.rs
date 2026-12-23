//! The bundled tasks package, serving task definitions to personal and folder
//! config.
use gpui::TestAppContext;

use super::bundled::only;
use knot::test_support::{TestProduct, wait_until};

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
