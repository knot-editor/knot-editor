//! Asking whether a workspace folder is trusted.

use std::path::{Path, PathBuf};

use gpui::TestAppContext;
use knot_model::workspace_trust::TrustDecision;

use crate::app::resource::ResourceUri;
use crate::app::workspace_trust::decision_for;
use crate::test_support::{CommandOutcome, TestProduct, TestWindow, settle};

const POST_INIT: &str = r#"
import { commands, workspaces } from "knot";
await commands.register("trust.request", async ({ arguments: { uri, expected } }) => {
  const trusted = await workspaces.requestTrust(uri);
  if (String(trusted) !== expected) throw new Error(`trusted ${trusted}`);
});
"#;

/// A folder tree on disk: `parent/a/inner`, `parent/b`, `parent/c`.
struct Folders {
    _directory: tempfile::TempDir,
    parent: PathBuf,
}

impl Folders {
    fn new() -> Self {
        let directory = tempfile::tempdir().unwrap();
        let parent = std::fs::canonicalize(directory.path())
            .unwrap()
            .join("parent");
        for folder in ["a/inner", "b", "c"] {
            std::fs::create_dir_all(parent.join(folder)).unwrap();
        }
        Self {
            _directory: directory,
            parent,
        }
    }

    fn uri(&self, folder: &str) -> String {
        let path = if folder.is_empty() {
            self.parent.clone()
        } else {
            self.parent.join(folder)
        };
        uri(&path)
    }
}

fn uri(path: &Path) -> String {
    url::Url::from_file_path(path).unwrap().to_string()
}

/// How a prompt shows `path`: from `~` under the home folder (the temporary
/// folder is there on Windows), absolute elsewhere.
fn shown_path(path: &Path) -> String {
    let home = std::fs::canonicalize(directories::BaseDirs::new().unwrap().home_dir()).unwrap();
    match path.strip_prefix(&home) {
        Ok(below) => format!("~/{}", below.to_string_lossy().replace('\\', "/")),
        Err(_) => path.display().to_string(),
    }
}

fn decision(uri: &str, cx: &mut TestAppContext) -> Option<TrustDecision> {
    let uri = ResourceUri::parse(uri).unwrap();
    cx.read(|cx| decision_for(&uri, cx))
}

/// Answer the window's trust modal with `keys`: Enter trusts, Escape does
/// not, and Tab reaches the parent checkbox, which Space flips.
fn answer(window: &TestWindow, keys: &str, cx: &mut TestAppContext) {
    settle(cx);
    assert!(window.modal_title(cx).is_some(), "a trust modal");
    window.press(keys, cx);
    assert_eq!(window.modal_title(cx), None);
}

fn asks(window: &TestWindow, cx: &mut TestAppContext) -> bool {
    window.modal_title(cx).is_some()
}

#[gpui::test]
fn an_undecided_root_asks_once_and_decisions_cover_the_folders_below(cx: &mut TestAppContext) {
    let folders = Folders::new();
    let product = TestProduct::launch_windowed(&[], cx);
    product.forget_local_trust(cx);
    let window = product.active_window(cx);

    window.set_roots(&[&folders.uri("a")], cx);
    assert_eq!(window.modal_title(cx).as_deref(), Some("Trust “a”?"));
    assert_eq!(
        window.modal_labels(cx)[0],
        shown_path(&folders.parent.join("a"))
    );
    answer(&window, "enter", cx);
    assert_eq!(
        decision(&folders.uri("a"), cx),
        Some(TrustDecision::Trusted)
    );

    window.set_roots(&[&folders.uri("a/inner")], cx);
    window.set_roots(&[&folders.uri("a")], cx);
    assert!(!asks(&window, cx));

    window.set_roots(&[&folders.uri("b")], cx);
    answer(&window, "escape", cx);
    assert_eq!(decision(&folders.uri("b"), cx), Some(TrustDecision::Denied));
    window.set_roots(&[&folders.uri("b")], cx);
    assert!(!asks(&window, cx));
}

#[gpui::test]
fn the_parent_checkbox_trusts_the_parent_folder(cx: &mut TestAppContext) {
    let folders = Folders::new();
    let product = TestProduct::launch_windowed(&[], cx);
    product.forget_local_trust(cx);
    let window = product.active_window(cx);

    window.set_roots(&[&folders.uri("c")], cx);
    answer(&window, "tab space shift-tab enter", cx);
    assert_eq!(decision(&folders.uri(""), cx), Some(TrustDecision::Trusted));
    window.set_roots(&[&folders.uri("b")], cx);
    assert!(!asks(&window, cx));
}

#[gpui::test]
fn a_prompt_for_a_background_window_waits_until_it_is_the_main_window(cx: &mut TestAppContext) {
    let folders = Folders::new();
    let product = TestProduct::launch_windowed(&[], cx);
    product.forget_local_trust(cx);
    let first = product.active_window(cx);
    let second = product.new_window(cx);

    second.activate(cx);
    first.set_roots(&[&folders.uri("a")], cx);
    assert!(!asks(&first, cx));
    first.activate(cx);
    answer(&first, "enter", cx);
    assert_eq!(
        decision(&folders.uri("a"), cx),
        Some(TrustDecision::Trusted)
    );

    // A closed window drops its prompt without a decision.
    second.activate(cx);
    first.set_roots(&[&folders.uri("b")], cx);
    first.run_command("window.close", cx);
    settle(cx);
    assert_eq!(decision(&folders.uri("b"), cx), None);
    second.set_roots(&[&folders.uri("b")], cx);
    assert!(asks(&second, cx));
}

#[gpui::test]
fn request_trust_asks_only_without_a_decision(cx: &mut TestAppContext) {
    let folders = Folders::new();
    let product = TestProduct::launch_windowed_with_post_init(&[], POST_INIT, cx);
    product.forget_local_trust(cx);
    let window = product.active_window(cx);
    let request = |uri: &str, expected: &str, cx: &mut TestAppContext| {
        window.start_command_with_text("trust.request", &[("uri", uri), ("expected", expected)], cx)
    };

    let asked = request(&folders.uri("a"), "true", cx);
    answer(&window, "enter", cx);
    assert_eq!(asked.finish(cx), CommandOutcome::Completed);
    assert_eq!(
        request(&folders.uri("a/inner"), "true", cx).finish(cx),
        CommandOutcome::Completed
    );

    let asked = request(&folders.uri("b"), "false", cx);
    answer(&window, "escape", cx);
    assert_eq!(asked.finish(cx), CommandOutcome::Completed);
    assert_eq!(
        request(&folders.uri("b"), "false", cx).finish(cx),
        CommandOutcome::Completed
    );
    assert!(!asks(&window, cx));
}

const TRUST_CHANGES: &str = r#"
import { commands, workbench } from "knot";
let changes = 0;
await workbench.observe(event => { if (event.type === "trustChanged") changes++; });
await commands.register("trust.changes", async ({ arguments: { expected } }) => {
  for (let turn = 0; String(changes) !== expected && turn < 100; turn++) await Promise.resolve();
  if (String(changes) !== expected) throw new Error(`changes ${changes}`);
});
"#;

#[gpui::test]
fn manage_trusted_folders_lists_changes_and_forgets_decisions(cx: &mut TestAppContext) {
    let folders = Folders::new();
    let product = TestProduct::launch_windowed_with_post_init(&[], TRUST_CHANGES, cx);
    product.forget_local_trust(cx);
    let window = product.active_window(cx);
    let changes = |expected: &str, cx: &mut TestAppContext| {
        assert_eq!(
            window
                .start_command_with_text("trust.changes", &[("expected", expected)], cx)
                .finish(cx),
            CommandOutcome::Completed
        );
    };
    let manage = |cx: &mut TestAppContext| {
        assert_eq!(
            window.run_command("workspace.manage-trusted-folders", cx),
            CommandOutcome::Completed
        );
        crate::test_support::wait_until(cx, |cx| window.transient_open(cx));
    };

    assert_eq!(
        window.run_command("workspace.manage-trusted-folders", cx),
        CommandOutcome::Completed
    );
    assert!(!window.transient_open(cx));

    cx.update(|cx| {
        for (folder, decision) in [("a", TrustDecision::Trusted), ("b", TrustDecision::Denied)] {
            let folder = ResourceUri::parse(&folders.uri(folder)).unwrap();
            crate::app::workspace_trust::decide(&folder, decision, cx);
        }
    });
    // Forgetting local trust was the first change.
    changes("3", cx);

    manage(cx);
    assert_eq!(
        window.picker_labels(cx),
        [
            shown_path(&folders.parent.join("a")),
            shown_path(&folders.parent.join("b"))
        ]
    );
    window.press("enter", cx);
    assert_eq!(window.picker_labels(cx), ["Don't Trust", "Forget"]);
    window.press("enter", cx);
    assert_eq!(decision(&folders.uri("a"), cx), Some(TrustDecision::Denied));
    changes("4", cx);

    manage(cx);
    window.press("down enter", cx);
    assert_eq!(window.picker_labels(cx), ["Trust", "Forget"]);
    window.press("down enter", cx);
    assert_eq!(decision(&folders.uri("b"), cx), None);
    changes("5", cx);
}
