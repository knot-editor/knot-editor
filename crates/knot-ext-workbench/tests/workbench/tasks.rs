//! The bundled tasks package, serving task definitions to personal config.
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
