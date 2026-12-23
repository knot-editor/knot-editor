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

/// A folder config's command, key binding and menu item reach only windows
/// that hold its root.
#[gpui::test]
fn a_configs_commands_show_only_in_windows_holding_its_root(cx: &mut TestAppContext) {
    let root = Root::new("unused");
    root.write_init(
        r#"import { commands, keymaps, menus, workbench } from "knot";
await commands.register("folder.hello", () => workbench.setKeyContext("folder.ran", true), { title: "Folder Hello" });
keymaps.bind("h", "folder.hello", { view: "editor" });
await menus.add("tab", { command: "folder.hello" });
"#,
    );
    let other = tempfile::tempdir().unwrap();
    let product = TestProduct::launch_windowed(&[], cx);
    let inside = product.active_window(cx);
    let outside = product.new_window(cx);
    inside.set_roots(&[&root.uri()], cx);
    outside.set_roots(&[&uri(other.path())], cx);
    wait_until(cx, |cx| has_command(&product, "folder.hello", cx));

    for window in [&inside, &outside] {
        window.new_document(cx);
    }
    let palette = |window: &crate::test_support::TestWindow, cx: &mut TestAppContext| {
        window
            .command_palette_labels(cx)
            .iter()
            .any(|label| label == "Folder Hello")
    };
    let menu = |window: &crate::test_support::TestWindow, cx: &mut TestAppContext| {
        window
            .tab_menu(0, cx)
            .concat()
            .iter()
            .any(|label| label == "Folder Hello")
    };
    assert!(palette(&inside, cx));
    assert!(!palette(&outside, cx));
    assert!(menu(&inside, cx));
    assert!(!menu(&outside, cx));

    // The binding falls through to typing outside the root.
    outside.press("h", cx);
    assert!(outside.document_texts(cx).contains(&"h".to_owned()));
    inside.press("h", cx);
    wait_until(cx, |cx| {
        cx.read(|cx| {
            cx.try_global::<crate::app::commands::ApplicationKeyContexts>()
                .is_some_and(|keys| keys.0.contains("folder.ran"))
        })
    });
    assert!(!inside.document_texts(cx).contains(&"h".to_owned()));

    assert_eq!(
        outside.run_command("folder.hello", cx),
        crate::test_support::CommandOutcome::Unavailable
    );

    // A window that adds the root gains the command.
    outside.set_roots(&[&uri(other.path()), &root.uri()], cx);
    assert!(palette(&outside, cx));
    assert!(menu(&outside, cx));
}

/// A folder config's status bar item, title prefix, tool window and composite
/// tabs follow the windows that hold its root, and go when a window drops it.
#[gpui::test]
fn a_configs_window_surfaces_follow_the_windows_holding_its_root(cx: &mut TestAppContext) {
    let root = Root::new("unused");
    root.write_init(
        r#"import { buffers, commands, windows, workbench } from "knot";
await workbench.registerStatusItem("folder", { text: "FolderItem", side: "left" });
await workbench.registerView({
  id: "folder.tool",
  title: "Folder Tool",
  content: { kind: "tree", provider: { getChildren: () => [] } },
});
const kind = await workbench.registerComposite({ id: "folder.view" });
await commands.register("folder.open", async () => {
  const buffer = await buffers.create({ text: "x\n" });
  await kind.open({ title: "FolderTab", layout: { type: "row", children: [{ type: "editor", buffer }] } });
});
for (const window of await windows.list()) {
  await windows.setTitle("folder", { window: window.target });
}
"#,
    );
    let other = tempfile::tempdir().unwrap();
    let product = TestProduct::launch_windowed(&[], cx);
    let first = product.active_window(cx);
    let second = product.new_window(cx);
    first.set_roots(&[&root.uri()], cx);
    second.set_roots(&[&uri(other.path())], cx);
    wait_until(cx, |cx| has_command(&product, "folder.open", cx));

    let shows = |window: &crate::test_support::TestWindow, cx: &mut TestAppContext| {
        (
            window.status_bar(cx).0.contains(&"FolderItem".to_owned()),
            window.window_title(cx).starts_with("folder"),
            window.has_tool("folder.tool", cx),
        )
    };
    assert_eq!(shows(&first, cx), (true, true, true));
    assert_eq!(shows(&second, cx), (false, false, false));

    // A window that adds the root gains the surfaces; one that drops it
    // loses them, and closes the config's composite tab, while the other
    // keeps them.
    second.set_roots(&[&root.uri()], cx);
    assert_eq!(shows(&second, cx), (true, true, true));
    first.run_command("folder.open", cx);
    wait_until(cx, |cx| !first.composite_titles(cx).is_empty());
    first.set_roots(&[&uri(other.path())], cx);
    wait_until(cx, |cx| first.composite_titles(cx).is_empty());
    assert_eq!(shows(&first, cx), (false, false, false));
    assert_eq!(shows(&second, cx), (true, true, true));
    assert_eq!(states(cx).get(&root.key()), Some(&true));

    // The kind opens only where the root is held.
    first.run_command("folder.open", cx);
    settle(cx);
    assert!(first.composite_titles(cx).is_empty());
    second.run_command("folder.open", cx);
    wait_until(cx, |cx| !second.composite_titles(cx).is_empty());
}

/// A folder config's completion and paste providers and resource decorations
/// reach only documents and files under its root.
#[gpui::test]
fn a_configs_providers_and_decorations_apply_only_under_its_root(cx: &mut TestAppContext) {
    let root = Root::new("unused");
    let other = tempfile::tempdir().unwrap();
    let inside = root.path.join("a.txt");
    let outside = std::fs::canonicalize(other.path()).unwrap().join("a.txt");
    std::fs::write(&inside, "").unwrap();
    std::fs::write(&outside, "").unwrap();
    root.write_init(&format!(
        r#"import {{ commands, completionContract, decorations, languages, pasteContract }} from "knot";
await languages.register({{ id: "rust", name: "Rust", grammar: "rust", queries: {{ highlights: "(string_literal) @string" }} }});
await completionContract.serve({{
  provideCompletions: () => ({{ items: [{{ label: "a.folder", insertText: "a.folder" }}] }}),
}}, {{ triggerCharacters: ["."] }});
await pasteContract("rust").serve({{ providePaste: ({{ text }}) => `<${{text}}>` }});
const source = await decorations.createSource();
await source.set({{
  "{inside}": {{ color: "error", propagate: true }},
  "{outside}": {{ color: "error" }},
}});
await commands.register("folder.ready", () => {{}});
"#,
        inside = uri(&inside),
        outside = uri(&outside),
    ));
    let product = TestProduct::launch_windowed(&[], cx);
    let window = product.active_window(cx);
    window.set_roots(&[&root.uri()], cx);
    wait_until(cx, |cx| has_command(&product, "folder.ready", cx));

    assert!(window.resource_decoration(&uri(&inside), cx).is_some());
    assert!(window.resource_decoration(&root.key(), cx).is_some());
    assert_eq!(window.resource_decoration(&uri(&outside), cx), None);
    let above = uri(root.path.parent().unwrap());
    assert_eq!(window.resource_decoration(&above, cx), None);

    for (path, applies) in [(&inside, true), (&outside, false)] {
        window.open_path(path, cx);
        window.type_input("a.", cx);
        let expected = if applies { vec!["a.folder"] } else { vec![] };
        assert_eq!(window.completion_labels(cx), expected, "{}", path.display());

        window.press("escape", cx);
        cx.update(|cx| {
            let documents = cx.global::<crate::app::documents::ApplicationDocuments>();
            let model = documents
                .0
                .read(cx)
                .documents()
                .find(|document| {
                    document
                        .resource_uri()
                        .is_some_and(|found| found.to_string() == uri(path))
                })
                .unwrap()
                .model()
                .clone();
            model.update(cx, |model, _| model.reset_to_text(""));
            let uri = ResourceUri::parse(&uri(path)).unwrap();
            let rust = Some("rust".into());
            crate::app::languages::set_document_language(&model, Some(&uri), rust, cx);
            cx.write_to_clipboard(gpui::ClipboardItem::new_string("url".into()));
        });
        settle(cx);
        window.run_command(crate::app::commands::dispatch::PASTE_COMMAND, cx);
        let expected = if applies { "<url>" } else { "url" };
        wait_until(cx, |cx| {
            window.document_texts(cx).contains(&expected.to_owned())
        });
    }
}

/// A folder config's languages, associations and language defaults reach only
/// documents under its root.
#[gpui::test]
fn a_configs_languages_apply_only_under_its_root(cx: &mut TestAppContext) {
    let root = Root::new("unused");
    root.write_init(
        r#"import { commands, languages, workbench } from "knot";
await languages.register({
  id: "folder-rust",
  name: "Folder Rust",
  grammar: "rust",
  queries: { highlights: "(string_literal) @string" },
  settings: { "editor.tabSize": 7 },
});
await languages.associate("folder-rust", { fileExtensions: ["folder"] });
await commands.register("folder.ready", () => {});
await commands.register("folder.forFile", async ({ arguments: uris }) => {
  await workbench.writeClipboardText((await Promise.all(uris.map(languages.forFile))).join(" "));
});
"#,
    );
    let other = tempfile::tempdir().unwrap();
    let inside = root.path.join("a.folder");
    let outside = std::fs::canonicalize(other.path())
        .unwrap()
        .join("a.folder");
    std::fs::write(&inside, "x").unwrap();
    std::fs::write(&outside, "x").unwrap();
    let product = TestProduct::launch_windowed(&[], cx);
    let window = product.active_window(cx);
    window.set_roots(&[&root.uri()], cx);
    wait_until(cx, |cx| has_command(&product, "folder.ready", cx));

    for (path, language, tab_size) in [(&inside, "folder-rust", 7), (&outside, "plaintext", 4)] {
        window.open_path(path, cx);
        let found = cx.read(|cx| {
            let documents = cx.global::<crate::app::documents::ApplicationDocuments>();
            let document = documents
                .0
                .read(cx)
                .documents()
                .find(|document| {
                    document
                        .resource_uri()
                        .is_some_and(|found| found.to_string() == uri(path))
                })
                .unwrap();
            let language = crate::app::languages::effective_language(document.model().read(cx));
            let scope = crate::app::settings::SettingsScope {
                language: Some(language.clone()),
                resource: document.resource_uri().cloned(),
                ..Default::default()
            };
            (language, crate::app::settings::editor_tab_size(&scope, cx))
        });
        assert_eq!(found, (language.to_owned(), tab_size), "{}", path.display());
    }
    let uris = serde_json::json!([uri(&inside), uri(&outside)]);
    assert_eq!(
        window.run_command_json("folder.forFile", uris, cx),
        crate::test_support::CommandOutcome::Completed
    );
    let answers = cx.read(|cx| cx.read_from_clipboard().unwrap().text().unwrap());
    assert_eq!(answers, "folder-rust plaintext");
}
