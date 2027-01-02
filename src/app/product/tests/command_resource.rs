//! The resources a command acts on, which native and JavaScript commands see
//! alike from tree rows, a tab, and a focused editor, which `resource:`
//! conditions gate, and the `resource` menu of rows and tabs.
use super::*;
use crate::app::tree_view::TreeView;
use crate::test_support::settle;
use knot_protocol::{ExtensionKey, TreeAction};

const FILE: &str = "mem://product/notes.txt";

const SOURCE: &str = r#"
import { commands, keymaps, menus, workbench } from "knot";
await workbench.registerView({
  id: "example.resources",
  title: "Resources",
  content: { kind: "tree", provider: {
    getChildren(parentId) {
      return parentId === null ? [
        { id: "file", label: "File", collapsibleState: "none",
          resource: { uri: "mem://product/notes.txt", kind: "file" } },
        { id: "folder", label: "Folder", collapsibleState: "none",
          resource: { uri: "mem://product/src", kind: "folder" } },
        { id: "bare", label: "Bare", collapsibleState: "none" },
        { id: "other", label: "Other", collapsibleState: "none",
          resource: { uri: "mem://product/other.txt", kind: "file" } },
      ] : [];
    },
  } },
});
await workbench.registerView({
  id: "example.references",
  title: "References",
  content: { kind: "tree", resourceMenu: false, provider: {
    getChildren(parentId) {
      return parentId === null ? [
        { id: "acted", label: "Acted", collapsibleState: "none",
          resource: { uri: "mem://product/notes.txt", kind: "file" },
          actions: [{ label: "Act", command: "test.resource", menuOnly: true }] },
        { id: "plain", label: "Plain", collapsibleState: "none",
          resource: { uri: "mem://product/notes.txt", kind: "file" } },
      ] : [];
    },
  } },
});
await commands.register("test.resource", async ({ resource }) => {
  await workbench.writeClipboardText(resource === null ? "none" : `${resource.kind} ${resource.uri}`);
});
await commands.register("test.resources", async ({ resource, resources }) => {
  const uris = resources.map(({ uri }) => uri.slice("mem://product/".length));
  await workbench.writeClipboardText(`${resource === null} ${uris.join(" ")}`);
}, { title: "Resources" });
await commands.register("test.files-only", async ({ resources }) => {
  await workbench.writeClipboardText(`files ${resources.length}`);
}, { title: "Files Only", when: ["resource:file"] });
await commands.register("test.folder-only", async ({ resource }) => {
  await workbench.writeClipboardText(`only ${resource.uri}`);
}, { title: "Folder Only", when: ["resource:folder"] });
await commands.register("test.in-folder", async () => {}, { title: "In Folder" });
await menus.add("resource", { command: "test.in-folder", when: ["!resource:file"], group: "1" });
await menus.add("resource", { command: "file.copy-path", multiple: true, group: "2", order: 0 });
await menus.add("resource", { command: "file.copy-name", multiple: true, group: "2", order: 1 });
await menus.add("resource", { command: "test.folder-only", group: "2", order: 2 });
await menus.add("resource", { command: "test.files-only", multiple: true, group: "3" });
keymaps.bind("f5", "test.resource");
keymaps.bind("f6", "file.copy-name");
keymaps.bind("f7", "test.folder-only");
keymaps.bind("f8", "test.resources");
"#;

struct Fixture {
    window: Entity<KnotWindow>,
    native_window: gpui::AnyWindowHandle,
    tree: Entity<TreeView>,
    editor: gpui::FocusHandle,
}

impl Fixture {
    /// A window whose editor shows the file `FILE`, with the tree focused.
    fn start(cx: &mut TestAppContext) -> Self {
        let documents = install_globals(cx);
        cx.update(super::super::bind_product_keys);
        let host = cx.update(install_host);
        let (filesystems, provider) = memory_filesystems_with_provider();
        cx.set_global(ApplicationFileSystems(filesystems));
        let uri = ResourceUri::parse(FILE).unwrap();
        let opened = pollster::block_on(provider.read(uri.clone())).unwrap();
        let model = cx.new(|_| Buffer::new(BufferModel::from_text("")));
        let document = documents.update(cx, |documents, cx| {
            documents.create_persisted("notes.txt", model.clone(), uri, 0, opened.version, cx)
        });
        let (window, native_window) = product_window(document, model, cx);
        let key = ExtensionKey::new(ExtensionId::new(991), ExtensionLifecycleId::new(1));
        let loaded = Arc::new(Mutex::new(None));
        let result = loaded.clone();
        host.update(cx, |host, cx| {
            let execution = host.load_test_source(key, SOURCE).unwrap();
            cx.spawn(async move |_, _| {
                *result.lock().unwrap() = Some(execution.await.map(|_| ()));
            })
            .detach();
        });
        wait_for_api_condition(cx, |_| loaded.lock().unwrap().is_some());
        loaded.lock().unwrap().take().unwrap().unwrap();
        let tree = wait_for_contributed_view(&window, "example.resources", cx);
        wait_for_api_condition(cx, |cx| tree.read(cx).root_labels().len() == 4);
        let editor = cx.read(|cx| {
            window
                .read(cx)
                .workbench
                .read(cx)
                .focused_editor()
                .unwrap()
                .focus_handle(cx)
        });
        let fixture = Self {
            window,
            native_window,
            tree,
            editor,
        };
        let handle = fixture.tree.read_with(cx, |tree, cx| tree.focus_handle(cx));
        fixture.focus(&handle, cx);
        fixture
    }

    fn focus(&self, handle: &gpui::FocusHandle, cx: &mut TestAppContext) {
        cx.update_window(self.native_window, |_, native_window, cx| {
            handle.focus(native_window, cx);
            focus_view(handle, native_window, cx);
        })
        .unwrap();
        settle(cx);
    }

    fn focus_editor(&self, cx: &mut TestAppContext) {
        self.focus(&self.editor.clone(), cx);
    }

    fn press(&self, keys: &str, cx: &mut TestAppContext) {
        cx.refresh().unwrap();
        cx.simulate_keystrokes(self.native_window, keys);
        crate::app::product::driver::settle_window(&self.window, cx);
    }

    fn right_click(&self, index: usize, cx: &mut TestAppContext) {
        settle(cx);
        cx.refresh().unwrap();
        let mut window_cx = VisualTestContext::from_window(self.native_window, cx);
        let row = window_cx
            .debug_bounds(
                [
                    "extension-tree-row-0",
                    "extension-tree-row-1",
                    "extension-tree-row-2",
                    "extension-tree-row-3",
                ][index],
            )
            .expect("the row is laid out")
            .center();
        window_cx.simulate_mouse_down(row, MouseButton::Right, Modifiers::default());
        window_cx.simulate_mouse_up(row, MouseButton::Right, Modifiers::default());
        settle(cx);
    }

    fn select(&self, rows: &[&str], cx: &mut TestAppContext) {
        self.tree.update(cx, |tree, cx| tree.select_items(rows, cx));
        settle(cx);
    }

    fn menu(&self, cx: &TestAppContext) -> Vec<String> {
        cx.read(|cx| self.tree.read(cx).context_menu_rows_for_test(cx))
    }

    fn selected(&self, cx: &TestAppContext) -> Option<String> {
        cx.read(|cx| self.tree.read(cx).selected_label())
    }

    /// Press `keys` and wait for the clipboard to read `text`.
    fn expect(&self, keys: &str, text: &str, cx: &mut TestAppContext) {
        cx.write_to_clipboard(gpui::ClipboardItem::new_string("cleared".into()));
        self.press(keys, cx);
        wait_for_api_condition(cx, |cx| {
            cx.read_from_clipboard()
                .is_some_and(|item| item.text().as_deref() == Some(text))
        });
    }

    fn run(&self, name: &'static str, cx: &mut TestAppContext) -> CommandOutcome {
        let execution = dispatch_tree_command(&self.window, self.native_window, name, cx);
        wait_for_command(execution, cx)
    }

    /// Run `name` against the center's tab, captured as a tab menu captures
    /// a clicked tab while the tree keeps focus.
    fn run_on_tab(&self, name: &'static str, cx: &mut TestAppContext) -> CommandOutcome {
        let target = cx
            .update_window(self.native_window, |_, _, cx| {
                self.window.update(cx, |window, cx| {
                    let workbench = window.workbench.read(cx);
                    let pane = workbench.pane(workbench.center_pane().unwrap()).unwrap();
                    let (pane, tab) = (pane.id(), pane.active_tab().id());
                    window.capture_tab_target(pane, tab, cx).unwrap()
                })
            })
            .unwrap();
        let dispatcher = cx.read(|cx| cx.global::<ApplicationProductCommands>().0.clone());
        let execution = dispatcher.update(cx, |dispatcher, cx| {
            dispatcher.dispatch(
                Command {
                    name: name.into(),
                    arguments: CommandArgumentValue::Null,
                },
                target,
                cx,
            )
        });
        wait_for_command(execution, cx)
    }

    fn clipboard(&self, cx: &TestAppContext) -> Option<String> {
        cx.read(|cx| cx.read_from_clipboard().and_then(|item| item.text()))
    }
}

#[gpui::test]
fn native_and_script_commands_act_on_the_selected_row(cx: &mut TestAppContext) {
    let fixture = Fixture::start(cx);
    fixture.press("down", cx);
    assert_eq!(fixture.selected(cx).as_deref(), Some("File"));
    fixture.expect("f5", &format!("file {FILE}"), cx);
    fixture.expect("f6", "notes.txt", cx);

    fixture.press("down", cx);
    fixture.expect("f5", "folder mem://product/src", cx);
    fixture.expect("f6", "src", cx);

    // A row without a resource gives commands none.
    fixture.press("down", cx);
    assert_eq!(fixture.selected(cx).as_deref(), Some("Bare"));
    fixture.expect("f5", "none", cx);
    assert_eq!(
        fixture.run("file.copy-name", cx),
        CommandOutcome::Unavailable
    );
}

#[gpui::test]
fn a_row_action_acts_on_its_row_rather_than_the_selection(cx: &mut TestAppContext) {
    let fixture = Fixture::start(cx);
    fixture.press("down down down", cx);
    assert_eq!(fixture.selected(cx).as_deref(), Some("Bare"));
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("cleared".into()));
    fixture.tree.update(cx, |tree, cx| {
        tree.invoke_action(
            vec!["folder".into()],
            TreeAction {
                label: "Resource".into(),
                command: "test.resource".into(),
                arguments: CommandArgumentValue::Null,
                icon: None,
                menu_only: false,
                group: None,
                order: 0.0,
                show_on_hover: false,
                toggled: false,
                multiple: false,
            },
            cx,
        )
    });
    wait_for_api_condition(cx, |cx| {
        cx.read_from_clipboard()
            .is_some_and(|item| item.text().as_deref() == Some("folder mem://product/src"))
    });
}

#[gpui::test]
fn the_focused_editor_and_a_clicked_tab_give_their_document(cx: &mut TestAppContext) {
    let fixture = Fixture::start(cx);
    // The tree has focus and no selection, so the tab's document is the
    // resource, not the tree's.
    assert_eq!(
        fixture.run_on_tab("test.resource", cx),
        CommandOutcome::Completed
    );
    assert_eq!(fixture.clipboard(cx), Some(format!("file {FILE}")));
    assert_eq!(
        fixture.run_on_tab("file.copy-name", cx),
        CommandOutcome::Completed
    );
    assert_eq!(fixture.clipboard(cx).as_deref(), Some("notes.txt"));

    fixture.focus_editor(cx);
    fixture.expect("f5", &format!("file {FILE}"), cx);
    fixture.expect("f6", "notes.txt", cx);
}

#[gpui::test]
fn resource_conditions_gate_commands_and_their_keys_on_a_row(cx: &mut TestAppContext) {
    let fixture = Fixture::start(cx);
    fixture.press("down", cx);
    assert_eq!(
        fixture.run("test.folder-only", cx),
        CommandOutcome::Unavailable
    );
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("cleared".into()));
    fixture.press("f7", cx);
    settle(cx);
    assert_eq!(fixture.clipboard(cx).as_deref(), Some("cleared"));

    fixture.press("down", cx);
    fixture.expect("f7", "only mem://product/src", cx);
}

#[gpui::test]
fn a_row_menu_ends_with_the_resource_items_for_its_kind(cx: &mut TestAppContext) {
    let fixture = Fixture::start(cx);
    // A row without actions opens a menu for its resource; a file shows no
    // folder items, and a command unavailable on it is disabled.
    fixture.right_click(0, cx);
    assert_eq!(
        fixture.menu(cx),
        [
            "Copy Path",
            "Copy File Name",
            "(Folder Only)",
            "-",
            "Files Only"
        ]
    );
    fixture.press("down down enter", cx);
    wait_for_api_condition(cx, |cx| {
        cx.read_from_clipboard()
            .is_some_and(|item| item.text().as_deref() == Some("notes.txt"))
    });

    fixture.right_click(1, cx);
    let folder = [
        "In Folder",
        "-",
        "Copy Path",
        "Copy File Name",
        "Folder Only",
        "-",
        "(Files Only)",
    ];
    assert_eq!(fixture.menu(cx), folder);
    fixture.press("escape", cx);

    // Shift+F10 opens the same menu, and a row without a resource has none.
    fixture.press("shift-f10", cx);
    assert_eq!(fixture.menu(cx), folder);
    fixture.press("escape down", cx);
    fixture.press("shift-f10", cx);
    assert!(fixture.menu(cx).is_empty());
}

#[gpui::test]
fn a_tree_without_the_resource_menu_shows_only_its_row_actions(cx: &mut TestAppContext) {
    let fixture = Fixture::start(cx);
    let tree = wait_for_contributed_view(&fixture.window, "example.references", cx);
    wait_for_api_condition(cx, |cx| tree.read(cx).root_labels().len() == 2);
    let open = |id: &str, cx: &mut TestAppContext| {
        cx.update_window(fixture.native_window, |_, native_window, cx| {
            tree.update(cx, |tree, cx| {
                tree.open_context_menu(id, gpui::Point::default(), native_window, cx)
            })
        })
        .unwrap()
    };
    assert!(open("acted", cx));
    settle(cx);
    assert_eq!(
        cx.read(|cx| tree.read(cx).context_menu_rows_for_test(cx)),
        ["Act"]
    );
    assert!(!open("plain", cx));
}

#[gpui::test]
fn a_file_tab_menu_shows_the_items_of_a_file_row(cx: &mut TestAppContext) {
    let fixture = Fixture::start(cx);
    let titles = cx
        .update_window(fixture.native_window, |_, _, cx| {
            fixture.window.update(cx, |window, cx| {
                let workbench = window.workbench.read(cx);
                let pane = workbench.pane(workbench.center_pane().unwrap()).unwrap();
                let (pane, tab) = (pane.id(), pane.active_tab().id());
                let target = window.capture_tab_target(pane, tab, cx).unwrap();
                window
                    .menu_groups(crate::app::menus::MenuLocation::Tab, &target, cx)
                    .into_iter()
                    .map(|group| group.into_iter().map(|entry| entry.title).collect())
                    .collect::<Vec<Vec<String>>>()
            })
        })
        .unwrap();
    assert_eq!(
        titles,
        [
            vec!["Copy Path", "Copy File Name", "Folder Only"],
            vec!["Files Only"]
        ]
    );
}

#[gpui::test]
fn commands_act_on_the_resources_of_several_rows(cx: &mut TestAppContext) {
    let fixture = Fixture::start(cx);
    fixture.press("down", cx);
    fixture.expect("f8", "false notes.txt", cx);

    fixture.select(&["file", "folder", "other"], cx);
    fixture.expect("f5", "none", cx);
    fixture.expect("f8", "true notes.txt src other.txt", cx);
    fixture.expect("f6", "notes.txt\nsrc\nother.txt", cx);
    for command in ["file.copy-path", "file.copy-relative-path"] {
        assert_eq!(fixture.run(command, cx), CommandOutcome::Completed);
        assert_eq!(
            fixture.clipboard(cx).as_deref(),
            Some("/notes.txt\n/src\n/other.txt"),
            "{command}"
        );
    }

    // A command that knows one file, or needs files alone, does not run.
    for command in ["file.reveal", "test.files-only", "test.folder-only"] {
        assert_eq!(
            fixture.run(command, cx),
            CommandOutcome::Unavailable,
            "{command}"
        );
    }
    fixture.select(&["file", "other"], cx);
    assert_eq!(
        fixture.run("test.files-only", cx),
        CommandOutcome::Completed
    );

    // A row without a resource is skipped, but the others are still several.
    fixture.select(&["file", "bare"], cx);
    fixture.expect("f5", "none", cx);
    fixture.expect("f8", "true notes.txt", cx);
}

#[gpui::test]
fn the_menu_of_several_rows_shows_only_multiple_resource_items(cx: &mut TestAppContext) {
    let fixture = Fixture::start(cx);
    fixture.select(&["file", "other"], cx);
    fixture.right_click(0, cx);
    let files = ["Copy Path", "Copy File Name", "-", "Files Only"];
    assert_eq!(fixture.menu(cx), files);
    fixture.press("down down enter", cx);
    wait_for_api_condition(cx, |cx| {
        cx.read_from_clipboard()
            .is_some_and(|item| item.text().as_deref() == Some("notes.txt\nother.txt"))
    });

    fixture.select(&["file", "folder"], cx);
    fixture.press("shift-f10", cx);
    assert_eq!(
        fixture.menu(cx),
        ["Copy Path", "Copy File Name", "-", "(Files Only)"]
    );
    fixture.press("escape", cx);

    // One row without a resource leaves the items out, and so the menu.
    fixture.select(&["file", "bare"], cx);
    fixture.press("shift-f10", cx);
    assert!(fixture.menu(cx).is_empty());
}
