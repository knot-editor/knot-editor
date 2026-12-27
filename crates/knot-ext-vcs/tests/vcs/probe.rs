//! A package between `@knot/vcs` and `@knot/git` that asks the Git backend a
//! question and reports the answer.
use gpui::TestAppContext;
use knot::test_support::{CommandOutcome, TestProduct, TestWindow};
use serde_json::{Value, json};

/// Packages load in name order after what they require, so this one serves
/// `vcs` before `@knot/git` looks for it.
const MANIFEST: &str = r#"{ "name": "@knot/backend-probe", "apiVersion": 1, "version": "0.1.0", "main": "dist/main.js", "requires": ["@knot/vcs"] }"#;
/// Passes every call on to `@knot/vcs`, and keeps the backend that registers.
const PROBE: &str = r#"
import { vcs } from "@knot/vcs";
import { commands, workbench } from "knot";
const real = await vcs.client();
let backend;
const forward = Object.fromEntries(Object.keys(vcs.methods).map((name) => [name, (argument) => real[name](argument)]));
await vcs.serve({
  ...forward,
  register: (given) => {
    backend = given;
    return real.register(Object.fromEntries(Object.entries(given).map(([name, value]) =>
      [name, typeof value === "function" ? (argument) => value(argument) : value])));
  },
});
await commands.register("probe.ask", async ({ arguments: { method, argument } }) => {
  await workbench.writeClipboardText(JSON.stringify(await backend[method](argument)));
});
"#;

/// The product with this crate's packages and the probe.
pub(crate) fn launch(cx: &mut TestAppContext) -> (TestProduct, TestWindow) {
    let mut packages = knot_ext_vcs::PACKAGES.to_vec();
    packages.push(knot_bundled::BundledSource {
        manifest: MANIFEST,
        data: &[],
        assets: &[],
        sources: &[("dist/main.js", PROBE)],
    });
    let product = TestProduct::launch(Box::leak(packages.into_boxed_slice()), cx);
    let window = product.active_window(cx);
    (product, window)
}

/// What the Git backend's `method` answers `argument`.
pub(crate) fn ask(
    window: &TestWindow,
    method: &str,
    argument: Value,
    cx: &mut TestAppContext,
) -> Value {
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(String::new()));
    assert_eq!(
        window.run_command_json(
            "probe.ask",
            json!({ "method": method, "argument": argument }),
            cx
        ),
        CommandOutcome::Completed
    );
    let text = cx.read(|cx| cx.read_from_clipboard().unwrap().text().unwrap());
    serde_json::from_str(&text).unwrap()
}
