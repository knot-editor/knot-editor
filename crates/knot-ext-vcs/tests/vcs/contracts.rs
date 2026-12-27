//! Registration of backends with `@knot/vcs`, by two test backends and by Git.
use gpui::TestAppContext;
use knot::test_support::{CommandOutcome, TestProduct, TestWindow, wait_until_eq};

use super::fake::package;

/// A backend named `id` with no repositories, which `{id}.withdraw` withdraws.
fn backend(id: &'static str) -> knot_bundled::BundledSource {
    let manifest = format!(
        r#"{{ "name": "@knot/test-{id}", "apiVersion": 1, "version": "0.1.0", "main": "dist/main.js", "requires": ["@knot/vcs"] }}"#
    );
    let main = format!(
        r#"
import {{ vcs }} from "@knot/vcs";
import {{ commands }} from "knot";
const registration = await (await vcs.client()).register({{
  id: "{id}",
  repositories: () => [],
  repositoryOf: () => null,
  baseline: () => null,
  blame: () => null,
  status: () => ({{ files: [], groups: [], ref: null }}),
  discard: () => {{}},
  stage: () => true,
  unstage: () => true,
  commitOptions: () => [],
  commitMessage: () => null,
  commit: () => null,
  hunkActions: () => [],
  refs: () => ({{ head: null, refs: [] }}),
  log: () => ({{ commits: [], cursor: null }}),
  commitDetails: () => ({{ message: "", parent: null, files: [] }}),
  textAt: () => null,
}});
await commands.register("{id}.withdraw", () => registration[Symbol.asyncDispose]());
"#
    );
    knot_bundled::BundledSource {
        manifest: Box::leak(manifest.into_boxed_str()),
        data: &[],
        assets: &[],
        sources: Box::leak(Box::new([(
            "dist/main.js",
            &*Box::leak(main.into_boxed_str()),
        )])),
    }
}

/// A package whose command lists the registered backends.
const LISTER: knot_bundled::BundledSource = knot_bundled::BundledSource {
    manifest: r#"{ "name": "@knot/test-lister", "apiVersion": 1, "version": "0.1.0", "main": "dist/main.js", "requires": ["@knot/vcs"] }"#,
    data: &[],
    assets: &[],
    sources: &[(
        "dist/main.js",
        r#"
import { vcs } from "@knot/vcs";
import { commands, workbench } from "knot";
await commands.register("lister.backends", async () =>
  workbench.writeClipboardText((await (await vcs.client()).backends()).join(" ")));
"#,
    )],
};

fn launch(
    mut packages: Vec<knot_bundled::BundledSource>,
    cx: &mut TestAppContext,
) -> (TestProduct, TestWindow) {
    packages.push(LISTER);
    let product = TestProduct::launch(Box::leak(packages.into_boxed_slice()), cx);
    let window = product.active_window(cx);
    (product, window)
}

/// The IDs of the registered backends, separated by spaces.
fn backends(window: &TestWindow, cx: &mut TestAppContext) -> String {
    assert_eq!(
        window.run_command("lister.backends", cx),
        CommandOutcome::Completed
    );
    cx.read(|cx| cx.read_from_clipboard().unwrap().text().unwrap_or_default())
}

#[gpui::test]
fn a_backend_goes_when_it_withdraws_or_its_package_stops(cx: &mut TestAppContext) {
    let packages = vec![
        package("@knot/diff"),
        package("@knot/vcs"),
        backend("alpha"),
        backend("beta"),
        backend("gamma"),
    ];
    let (product, window) = launch(packages, cx);
    assert_eq!(backends(&window, cx), "alpha beta gamma");

    product.stop_package("@knot/test-alpha", cx);
    wait_until_eq(cx, |cx| backends(&window, cx), "beta gamma");

    assert_eq!(
        window.run_command("beta.withdraw", cx),
        CommandOutcome::Completed
    );
    assert_eq!(backends(&window, cx), "gamma");

    product.restart_package("@knot/test-gamma", cx);
    wait_until_eq(cx, |cx| backends(&window, cx), "gamma");
}

#[gpui::test]
fn the_git_backend_registers_with_vcs(cx: &mut TestAppContext) {
    let (_product, window) = launch(knot_ext_vcs::PACKAGES.to_vec(), cx);
    assert_eq!(backends(&window, cx), "git");
}
