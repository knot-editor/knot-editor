//! Folder configuration lifecycles: `.knot/init.js` at trusted roots.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use gpui::TestAppContext;
use knot_model::workspace_trust::TrustDecision;

use crate::app::resource::ResourceUri;
use crate::test_support::{TestProduct, settle, wait_until};

/// A workspace root on disk whose `.knot/init.js` registers `command`.
struct Root {
    _directory: tempfile::TempDir,
    path: PathBuf,
}

impl Root {
    fn new(command: &str) -> Self {
        let directory = tempfile::tempdir().unwrap();
        let path = std::fs::canonicalize(directory.path()).unwrap();
        std::fs::create_dir(path.join(".knot")).unwrap();
        let root = Self {
            _directory: directory,
            path,
        };
        root.write_init(&registering(command));
        root
    }

    fn write_init(&self, source: &str) {
        std::fs::write(self.path.join(".knot/init.js"), source).unwrap();
    }

    fn uri(&self) -> String {
        uri(&self.path)
    }

    /// The folder identity the host keys the root by.
    fn key(&self) -> String {
        self.uri().trim_end_matches('/').to_owned()
    }
}

fn uri(path: &Path) -> String {
    url::Url::from_file_path(path).unwrap().to_string()
}

fn registering(command: &str) -> String {
    format!(
        r#"import {{ commands }} from "knot";
await commands.register("{command}", async () => {{}});
"#
    )
}

fn states(cx: &mut TestAppContext) -> BTreeMap<String, bool> {
    cx.read(|cx| {
        crate::app::extensions::host::entity(cx)
            .unwrap()
            .read(cx)
            .folder_config_states()
    })
}

fn has_command(product: &TestProduct, name: &str, cx: &mut TestAppContext) -> bool {
    product.command_names(cx).contains(name)
}

fn decide(root: &Root, decision: TrustDecision, cx: &mut TestAppContext) {
    let folder = ResourceUri::parse(&root.uri()).unwrap();
    cx.update(|cx| crate::app::workspace_trust::decide(&folder, decision, cx));
    settle(cx);
}

#[gpui::test]
fn a_trusted_root_loads_its_config_until_the_window_drops_it(cx: &mut TestAppContext) {
    let root = Root::new("unused");
    std::fs::create_dir(root.path.join(".knot/lib")).unwrap();
    std::fs::write(
        root.path.join(".knot/lib/register.js"),
        registering("folder.hello"),
    )
    .unwrap();
    root.write_init(r#"import "./lib/register.js";"#);
    let product = TestProduct::launch(&[], cx);
    let window = product.active_window(cx);

    window.set_roots(&[&root.uri()], cx);
    wait_until(cx, |cx| has_command(&product, "folder.hello", cx));
    assert_eq!(states(cx), BTreeMap::from([(root.key(), true)]));

    window.set_roots(&[], cx);
    assert!(states(cx).is_empty());
    assert!(!has_command(&product, "folder.hello", cx));
}

#[gpui::test]
fn an_untrusted_or_undecided_root_loads_nothing_and_revoking_trust_unloads(
    cx: &mut TestAppContext,
) {
    let root = Root::new("folder.hello");
    let product = TestProduct::launch(&[], cx);
    product.forget_local_trust(cx);
    let window = product.active_window(cx);

    window.set_roots(&[&root.uri()], cx);
    assert!(states(cx).is_empty(), "undecided");
    decide(&root, TrustDecision::Denied, cx);
    assert!(states(cx).is_empty(), "denied");
    assert!(!has_command(&product, "folder.hello", cx));

    decide(&root, TrustDecision::Trusted, cx);
    wait_until(cx, |cx| has_command(&product, "folder.hello", cx));

    decide(&root, TrustDecision::Denied, cx);
    assert!(states(cx).is_empty());
    assert!(!has_command(&product, "folder.hello", cx));
}

#[gpui::test]
fn windows_holding_one_root_share_its_lifecycle(cx: &mut TestAppContext) {
    let root = Root::new("folder.shared");
    let product = TestProduct::launch(&[], cx);
    let first = product.active_window(cx);
    let second = product.new_window(cx);

    first.set_roots(&[&root.uri()], cx);
    second.set_roots(&[&root.uri()], cx);
    wait_until(cx, |cx| has_command(&product, "folder.shared", cx));
    let lifecycles = cx.read(|cx| {
        crate::app::extensions::host::entity(cx)
            .unwrap()
            .read(cx)
            .lifecycle_count()
    });
    assert_eq!(states(cx), BTreeMap::from([(root.key(), true)]));

    first.set_roots(&[], cx);
    assert_eq!(states(cx), BTreeMap::from([(root.key(), true)]));
    assert!(has_command(&product, "folder.shared", cx));
    second.set_roots(&[], cx);
    assert!(states(cx).is_empty());
    let after = cx.read(|cx| {
        crate::app::extensions::host::entity(cx)
            .unwrap()
            .read(cx)
            .lifecycle_count()
    });
    assert_eq!(after, lifecycles - 1);
}

#[gpui::test]
fn an_edit_restarts_the_config(cx: &mut TestAppContext) {
    let root = Root::new("folder.before");
    let product = TestProduct::launch(&[], cx);
    product.watch_files(cx);
    let window = product.active_window(cx);
    window.set_roots(&[&root.uri()], cx);
    wait_until(cx, |cx| has_command(&product, "folder.before", cx));

    root.write_init(&registering("folder.after"));
    wait_until(cx, |cx| {
        has_command(&product, "folder.after", cx) && !has_command(&product, "folder.before", cx)
    });
}

#[gpui::test]
fn a_config_loads_once_its_watch_runs(cx: &mut TestAppContext) {
    let root = Root::new("folder.before");
    let product = TestProduct::launch(&[], cx);
    let held = product.hold_watch_starts(cx);
    let window = product.active_window(cx);
    window.set_roots(&[&root.uri()], cx);
    settle(cx);

    // The watch would miss this edit, so the load must read it afterwards.
    root.write_init(&registering("folder.after"));
    held.release();
    wait_until(cx, |cx| has_command(&product, "folder.after", cx));
    assert!(!has_command(&product, "folder.before", cx));
}

#[gpui::test]
fn a_failing_config_stays_unloaded_until_edited(cx: &mut TestAppContext) {
    let root = Root::new("unused");
    root.write_init("throw new Error('broken on purpose');");
    let product = TestProduct::launch(&[], cx);
    product.watch_files(cx);
    let window = product.active_window(cx);
    window.set_roots(&[&root.uri()], cx);
    wait_until(cx, |cx| !product.notice_messages(cx).is_empty());
    assert_eq!(states(cx), BTreeMap::from([(root.key(), false)]));
    let notices = product.notice_messages(cx);
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert!(
        notices[0].starts_with("Folder configuration of ")
            && notices[0].contains("broken on purpose"),
        "{}",
        notices[0]
    );

    // Nothing loads it again while its file stays the same.
    let other = tempfile::tempdir().unwrap();
    window.set_roots(&[&root.uri(), &uri(other.path())], cx);
    assert!(!states(cx)[&root.key()]);

    root.write_init(&registering("folder.fixed"));
    wait_until(cx, |cx| has_command(&product, "folder.fixed", cx));
}

#[gpui::test]
fn a_config_sees_its_own_root(cx: &mut TestAppContext) {
    let source = r#"import { commands, folderConfig } from "knot";
await commands.register(`folder.root ${await folderConfig.root()}`, async () => {});
"#;
    let first = Root::new("unused");
    let second = Root::new("unused");
    first.write_init(source);
    second.write_init(source);
    let product = TestProduct::launch(&[], cx);
    let window = product.active_window(cx);
    window.set_roots(&[&first.uri(), &second.uri()], cx);
    let named = |root: &Root| format!("folder.root {}", root.uri());
    wait_until(cx, |cx| {
        has_command(&product, &named(&first), cx) && has_command(&product, &named(&second), cx)
    });
}
