//! Dragging tree rows that stand for a resource, and files from another
//! application, onto the editor area.
use super::operations::empty_product_window;
use super::*;
use crate::app::product::windows_by_activation;
use crate::app::workbench::Area;
use crate::test_support::settle;
use gpui::{
    ExternalPaths, FileDropEvent, Modifiers, MouseButton, Pixels, Point, VisualTestContext, point,
    px,
};
use knot_model::tree::TreeProviderIdentity;
use knot_protocol::{
    ExtensionId, ExtensionKey, ExtensionLifecycleId, TreeChildrenResponse, TreeCollapsibleState,
    TreeItem, TreeItemKind, TreeProviderRegistrationId,
};

fn row(id: &str, resource: Option<&str>) -> TreeItem {
    TreeItem {
        id: id.into(),
        label: id.into(),
        description: None,
        tooltip: None,
        detail: None,
        detail_max_lines: None,
        bold: false,
        loading: false,
        icon: None,
        collapsible_state: TreeCollapsibleState::None,
        command: None,
        arguments: CommandArgumentValue::Null,
        kind: TreeItemKind::Item,
        selectable: true,
        header: false,
        muted: false,
        status_text: None,
        keys: None,
        icon_color: None,
        badge: None,
        actions: Vec::new(),
        draggable: true,
        drop_target: false,
        resource: resource.map(|uri| knot_protocol::TreeResource {
            uri: uri.to_owned(),
            kind: knot_protocol::TreeResourceKind::File,
        }),
        pills: Vec::new(),
        graph: None,
        cells: Vec::new(),
        decoration: None,
        decoration_color: Default::default(),
        group_style: Default::default(),
    }
}

/// A window whose test tool lists `notes.txt` and `other.txt` rows that carry
/// their resource, a `bare` row that carries none, and a `folder` row.
fn fixture(cx: &mut TestAppContext) -> (Entity<KnotWindow>, gpui::AnyWindowHandle) {
    let documents = install_globals(cx);
    let (filesystems, provider) = memory_filesystems_with_provider();
    for name in ["notes.txt", "other.txt"] {
        provider
            .seed_file(
                ResourceUri::parse(&format!("mem://product/{name}")).unwrap(),
                b"text",
            )
            .unwrap();
    }
    cx.set_global(ApplicationFileSystems(filesystems));
    let (window, native_window) = empty_product_window(&documents, cx);
    window.update(cx, |window, cx| window.ensure_test_tool(true, cx));
    settle(cx);
    let tree = cx.read(|cx| window.read(cx).test_tool_tree(cx));
    let registration = TreeProviderRegistrationId::new(3);
    cx.update_window(native_window, |_, _, cx| {
        tree.update(cx, |tree, cx| {
            tree.register_provider(
                "test.tool",
                TreeProviderIdentity {
                    owner: ExtensionKey::new(ExtensionId::new(1), ExtensionLifecycleId::new(1)),
                    registration,
                },
                Vec::new(),
                cx,
            )
            .unwrap();
            tree.invalidate(registration, None, cx).unwrap();
            let response = TreeChildrenResponse {
                registration,
                window: crate::app::product::window_id(window.entity_id()),
                view: tree.instance_id(),
                parent_id: None,
                generation: tree.root_generation(),
                result: Ok(vec![
                    row("notes", Some("mem://product/notes.txt")),
                    row("other", Some("mem://product/other.txt")),
                    row("bare", None),
                    TreeItem {
                        resource: Some(knot_protocol::TreeResource {
                            uri: "mem://product/folder".into(),
                            kind: knot_protocol::TreeResourceKind::Folder,
                        }),
                        ..row("folder", None)
                    },
                ]
                .into()),
            };
            assert!(tree.apply_response(response, cx));
        });
    })
    .unwrap();
    settle(cx);
    cx.refresh().unwrap();
    settle(cx);
    cx.refresh().unwrap();
    (window, native_window)
}

fn open_files(window: &Entity<KnotWindow>, cx: &TestAppContext) -> Vec<Vec<String>> {
    cx.read(|cx| {
        let documents = cx.global::<ApplicationDocuments>().0.read(cx);
        let workbench = window.read(cx).workbench.read(cx);
        workbench
            .panes()
            .iter()
            .filter(|pane| workbench.pane_area(pane.id()) == Some(Area::Center))
            .map(|pane| {
                pane.tabs()
                    .iter()
                    .filter_map(|tab| {
                        let uri = documents.get(tab.document_id()?)?.resource_uri()?;
                        Some(OpenRequest::from_uri_for_product(uri.clone()).title())
                    })
                    .collect()
            })
            .collect()
    })
}

/// Drag row `index` of the test tool to `to(visual)` and let go, returning
/// whether a preview showed over the target.
fn drag_row(
    window: &Entity<KnotWindow>,
    native_window: gpui::AnyWindowHandle,
    index: usize,
    to: impl Fn(&mut VisualTestContext) -> Point<Pixels>,
    cx: &mut TestAppContext,
) -> bool {
    let mut visual = VisualTestContext::from_window(native_window, cx);
    visual.update(|window, _| window.refresh());
    settle(&mut visual);
    let selector: &'static str = Box::leak(format!("extension-tree-row-{index}").into_boxed_str());
    let from = visual.debug_bounds(selector).unwrap().center();
    visual.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    visual.simulate_mouse_move(
        from + point(px(12.), px(0.)),
        MouseButton::Left,
        Modifiers::default(),
    );
    let to = to(&mut visual);
    visual.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
    settle(&mut visual);
    let previewed = visual.read(|cx| window.read(cx).tab_drag.borrow().resource_preview.is_some());
    visual.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
    settle(&mut visual);
    previewed
}

#[gpui::test]
fn a_resource_row_dropped_on_a_pane_opens_a_pinned_tab_there(cx: &mut TestAppContext) {
    let (window, native_window) = fixture(cx);
    let previewed = drag_row(
        &window,
        native_window,
        0,
        |visual| visual.debug_bounds("pane-1").unwrap().center(),
        cx,
    );
    assert!(previewed);
    let files = open_files(&window, cx);
    assert_eq!(files.len(), 1);
    assert!(files[0].contains(&"notes.txt".to_owned()));
    cx.read(|cx| {
        let workbench = window.read(cx).workbench.read(cx);
        assert!(
            workbench
                .panes()
                .iter()
                .flat_map(|pane| pane.tabs())
                .all(|tab| !tab.is_preview())
        );
        assert!(window.read(cx).tab_drag.borrow().resource_preview.is_none());
    });
}

#[gpui::test]
fn a_resource_row_dropped_on_a_pane_edge_opens_in_a_new_split(cx: &mut TestAppContext) {
    let (window, native_window) = fixture(cx);
    let previewed = drag_row(
        &window,
        native_window,
        1,
        |visual| {
            let pane = visual.debug_bounds("pane-1").unwrap();
            point(pane.right() - px(5.), pane.center().y)
        },
        cx,
    );
    assert!(previewed);
    let files = open_files(&window, cx);
    assert_eq!(files.len(), 2);
    assert_eq!(files[1], ["other.txt"]);
}

#[gpui::test]
fn several_rows_dropped_on_a_pane_edge_open_their_files_in_one_split(cx: &mut TestAppContext) {
    let (window, native_window) = fixture(cx);
    let mut visual = VisualTestContext::from_window(native_window, cx);
    for index in [0, 3] {
        visual.update(|window, _| window.refresh());
        settle(&mut visual);
        let selector: &'static str =
            Box::leak(format!("extension-tree-row-{index}").into_boxed_str());
        let row = visual.debug_bounds(selector).unwrap().center();
        let modifiers = Modifiers {
            shift: index == 3,
            ..Default::default()
        };
        visual.simulate_click(row, modifiers);
        settle(&mut visual);
    }
    drop(visual);
    let previewed = drag_row(&window, native_window, 1, pane_right_edge, cx);
    assert!(previewed);
    let files = open_files(&window, cx);
    assert_eq!(files.len(), 2);
    assert_eq!(files[1], ["notes.txt", "other.txt"]);
}

#[gpui::test]
fn a_row_without_a_file_offers_no_editor_target(cx: &mut TestAppContext) {
    let (window, native_window) = fixture(cx);
    let before = open_files(&window, cx);
    for index in [2, 3] {
        let previewed = drag_row(&window, native_window, index, pane_center, cx);
        assert!(!previewed);
        assert_eq!(open_files(&window, cx), before);
    }
}

#[gpui::test]
fn a_resource_that_fails_to_open_reports_through_the_open_notice(cx: &mut TestAppContext) {
    let (window, native_window) = fixture(cx);
    let tree = cx.read(|cx| window.read(cx).test_tool_tree(cx));
    // The row names a resource no provider handles.
    cx.update_window(native_window, |_, _, cx| {
        tree.update(cx, |tree, cx| {
            let registration = TreeProviderRegistrationId::new(3);
            tree.invalidate(registration, None, cx).unwrap();
            let response = TreeChildrenResponse {
                registration,
                window: crate::app::product::window_id(window.entity_id()),
                view: tree.instance_id(),
                parent_id: None,
                generation: tree.root_generation(),
                result: Ok(vec![row("gone", Some("nowhere://product/missing.txt"))].into()),
            };
            assert!(tree.apply_response(response, cx));
        });
    })
    .unwrap();
    settle(cx);
    cx.refresh().unwrap();
    let before = open_files(&window, cx);
    drag_row(
        &window,
        native_window,
        0,
        |visual| visual.debug_bounds("pane-1").unwrap().center(),
        cx,
    );
    assert_eq!(open_files(&window, cx), before);
    cx.read(|cx| {
        let notices = cx
            .global::<crate::app::notifications::ApplicationNotifications>()
            .0
            .notices();
        assert!(
            notices
                .iter()
                .any(|notice| notice.title.as_deref() == Some("Open failed"))
        );
    });
}

#[gpui::test]
fn a_resource_row_dropped_in_the_empty_center_opens_there(cx: &mut TestAppContext) {
    let (window, native_window) = fixture(cx);
    cx.update_window(native_window, |_, native_window, cx| {
        window.update(cx, |window, cx| {
            window.workbench.update(cx, |workbench, _| {
                let center = workbench.center_pane().unwrap();
                workbench.focus_pane(center);
            });
            window.close_active_tab(native_window, cx)
        });
    })
    .unwrap();
    settle(cx);
    cx.read(|cx| assert!(window.read(cx).workbench.read(cx).center_pane().is_none()));
    let previewed = drag_row(
        &window,
        native_window,
        0,
        |visual| visual.debug_bounds("empty-center").unwrap().center(),
        cx,
    );
    assert!(previewed);
    assert_eq!(open_files(&window, cx), [["notes.txt"]]);
}

#[gpui::test]
fn a_resource_row_dropped_on_an_empty_center_view_opens_there(cx: &mut TestAppContext) {
    const SOURCE: &str = r#"
import { buffers, workbench } from "knot";
const view = await workbench.registerView({
  id: "drop.start", title: "Start", content: { kind: "layout" },
  placement: { location: "emptyCenter" },
});
const buffer = await buffers.create({ readOnly: true });
await buffer.setText("start\n");
await view.update({ layout: { type: "column", children: [{ type: "editor", buffer }] } });
"#;
    let (window, native_window) = fixture(cx);
    let host = cx.update(install_host);
    let key = knot_protocol::ExtensionKey::new(ExtensionId::new(974), ExtensionLifecycleId::new(1));
    host.update(cx, |host, cx| {
        let execution = host.load_test_source(key, SOURCE).unwrap();
        cx.spawn(async move |_, _| execution.await.unwrap())
            .detach();
    });
    // The window was opened before the host.
    window.update(cx, |window, cx| window.observe_application(cx));
    wait_for_api_condition(cx, |cx| {
        window
            .read(cx)
            .empty_center_layout()
            .is_some_and(|view| !view.read(cx).leaves().is_empty())
    });
    cx.update_window(native_window, |_, native_window, cx| {
        window.update(cx, |window, cx| {
            window.workbench.update(cx, |workbench, _| {
                let center = workbench.center_pane().unwrap();
                workbench.focus_pane(center);
            });
            window.close_active_tab(native_window, cx)
        });
    })
    .unwrap();
    settle(cx);
    let previewed = drag_row(
        &window,
        native_window,
        0,
        |visual| visual.debug_bounds("empty-center").unwrap().center(),
        cx,
    );
    assert!(previewed);
    assert_eq!(open_files(&window, cx), [["notes.txt"]]);
}

/// A window over the local file system, and a folder with `a.txt`, `b.txt`,
/// `c.txt`, and the folder `sub`.
struct FileDrops {
    directory: tempfile::TempDir,
    window: Entity<KnotWindow>,
    native_window: gpui::AnyWindowHandle,
}

impl FileDrops {
    fn new(cx: &mut TestAppContext) -> Self {
        let documents = install_globals(cx);
        let mut filesystems = FileSystemProviderRegistry::default();
        filesystems
            .register(
                "file",
                Arc::new(knot_model::filesystem::LocalFileSystemProvider::unrestricted()),
            )
            .unwrap();
        cx.set_global(ApplicationFileSystems(Arc::new(filesystems)));
        let directory = tempfile::tempdir().unwrap();
        for name in ["a.txt", "b.txt", "c.txt"] {
            std::fs::write(directory.path().join(name), name).unwrap();
        }
        std::fs::create_dir(directory.path().join("sub")).unwrap();
        let (window, native_window) = empty_product_window(&documents, cx);
        settle(cx);
        Self {
            directory,
            window,
            native_window,
        }
    }

    /// The URI of the folder `name`, as a window's root has it.
    fn folder(&self, name: &str) -> ResourceUri {
        let path = self.directory.path().join(name);
        ResourceUri::from_url(url::Url::from_file_path(path).unwrap())
    }

    /// Drag `names` in from another application to `to(visual)`, returning
    /// that position and whether a preview shows.
    fn enter(
        &self,
        names: &[&str],
        to: impl Fn(&mut VisualTestContext) -> Point<Pixels>,
        cx: &mut TestAppContext,
    ) -> (Point<Pixels>, bool) {
        let mut visual = VisualTestContext::from_window(self.native_window, cx);
        visual.update(|window, _| window.refresh());
        settle(&mut visual);
        let position = to(&mut visual);
        let paths = names
            .iter()
            .map(|name| self.directory.path().join(name))
            .collect();
        visual.simulate_event(FileDropEvent::Entered {
            position,
            paths: ExternalPaths(paths),
        });
        settle(&mut visual);
        (position, self.previews(cx))
    }

    fn exit(&self, cx: &mut TestAppContext) {
        let mut visual = VisualTestContext::from_window(self.native_window, cx);
        visual.simulate_event(FileDropEvent::Exited);
        settle(&mut visual);
    }

    fn submit(&self, position: Point<Pixels>, cx: &mut TestAppContext) {
        let mut visual = VisualTestContext::from_window(self.native_window, cx);
        visual.simulate_event(FileDropEvent::Submit { position });
        settle(&mut visual);
    }

    fn previews(&self, cx: &TestAppContext) -> bool {
        cx.read(|cx| {
            let window = self.window.read(cx);
            window.tab_drag.borrow().resource_preview.is_some()
        })
    }

    /// Drop `names` at `to(visual)`, over a preview, and wait until the center
    /// panes show the `expected` files.
    fn drop(
        &self,
        names: &[&str],
        to: impl Fn(&mut VisualTestContext) -> Point<Pixels>,
        expected: &[&[&str]],
        cx: &mut TestAppContext,
    ) {
        let (position, previewed) = self.enter(names, to, cx);
        assert!(previewed);
        self.submit(position, cx);
        assert!(!self.previews(cx));
        crate::test_support::wait_until(cx, |cx| open_files(&self.window, cx) == expected);
    }
}

fn pane_center(visual: &mut VisualTestContext) -> Point<Pixels> {
    visual.debug_bounds("pane-1").unwrap().center()
}

fn pane_right_edge(visual: &mut VisualTestContext) -> Point<Pixels> {
    let pane = visual.debug_bounds("pane-1").unwrap();
    point(pane.right() - px(5.), pane.center().y)
}

#[gpui::test]
fn a_dropped_file_opens_in_the_pane_under_it(cx: &mut TestAppContext) {
    let drops = FileDrops::new(cx);
    drops.drop(&["a.txt"], pane_center, &[&["a.txt"]], cx);
}

#[gpui::test]
fn dropped_files_open_in_order(cx: &mut TestAppContext) {
    let drops = FileDrops::new(cx);
    drops.drop(
        &["a.txt", "b.txt", "c.txt"],
        pane_center,
        &[&["a.txt", "b.txt", "c.txt"]],
        cx,
    );
}

/// The open windows that have `root` as their workspace root.
fn windows_of(root: &ResourceUri, cx: &TestAppContext) -> Vec<Entity<KnotWindow>> {
    cx.read(|cx| {
        windows_by_activation(cx)
            .into_iter()
            .filter(|window| {
                let workspace = window.read(cx).workspace.snapshot();
                workspace.roots().iter().any(|open| open.uri == *root)
            })
            .collect()
    })
}

fn most_recent_window(cx: &TestAppContext) -> Entity<KnotWindow> {
    cx.read(|cx| windows_by_activation(cx).remove(0))
}

#[gpui::test]
fn a_dropped_folder_opens_one_window_and_never_splits(cx: &mut TestAppContext) {
    let drops = FileDrops::new(cx);
    let sub = drops.folder("sub");
    let before = cx.read(|cx| windows_by_activation(cx).len());
    let panes = open_files(&drops.window, cx);
    let (position, _) = drops.enter(&["sub"], pane_right_edge, cx);
    drops.submit(position, cx);
    crate::test_support::wait_until(cx, |cx| windows_of(&sub, cx).len() == 1);
    settle(cx);
    assert_eq!(cx.read(|cx| windows_by_activation(cx).len()), before + 1);
    assert!(most_recent_window(cx) == windows_of(&sub, cx)[0]);
    assert!(windows_of(&sub, cx)[0] != drops.window);
    assert_eq!(open_files(&drops.window, cx), panes);
}

#[gpui::test]
fn a_dropped_folder_that_is_open_focuses_its_window(cx: &mut TestAppContext) {
    let drops = FileDrops::new(cx);
    let sub = drops.folder("sub");
    let other = cx.update(|cx| super::super::launch::open_product_window_with(None, None, cx));
    other.update(cx, |window, cx| {
        window.replace_workspace_roots(vec![sub], cx);
    });
    drops
        .window
        .update(cx, |window, cx| window.activate_window(cx));
    settle(cx);
    assert!(most_recent_window(cx) == drops.window);
    let before = cx.read(|cx| windows_by_activation(cx).len());
    let (position, _) = drops.enter(&["sub"], pane_center, cx);
    drops.submit(position, cx);
    crate::test_support::wait_until(cx, |cx| most_recent_window(cx) == other);
    assert_eq!(cx.read(|cx| windows_by_activation(cx).len()), before);
}

#[gpui::test]
fn a_mixed_drop_opens_files_at_the_target_and_focuses_the_folder(cx: &mut TestAppContext) {
    let drops = FileDrops::new(cx);
    let sub = drops.folder("sub");
    drops.drop(
        &["a.txt", "sub", "b.txt"],
        pane_right_edge,
        &[&[], &["a.txt", "b.txt"]],
        cx,
    );
    settle(cx);
    let opened = windows_of(&sub, cx);
    assert_eq!(opened.len(), 1);
    assert!(most_recent_window(cx) == opened[0]);
    assert!(opened[0] != drops.window);
}

#[gpui::test]
fn files_dropped_on_an_edge_split_once(cx: &mut TestAppContext) {
    let drops = FileDrops::new(cx);
    drops.drop(
        &["a.txt", "b.txt"],
        pane_right_edge,
        &[&[], &["a.txt", "b.txt"]],
        cx,
    );
}

#[gpui::test]
fn a_file_open_in_another_pane_opens_again_where_it_was_dropped(cx: &mut TestAppContext) {
    let drops = FileDrops::new(cx);
    drops.drop(&["a.txt", "b.txt"], pane_center, &[&["a.txt", "b.txt"]], cx);
    drops.drop(
        &["a.txt", "c.txt"],
        pane_right_edge,
        &[&["a.txt", "b.txt"], &["a.txt", "c.txt"]],
        cx,
    );
}

#[gpui::test]
fn a_file_open_in_the_pane_it_is_dropped_on_keeps_its_tab(cx: &mut TestAppContext) {
    let drops = FileDrops::new(cx);
    drops.drop(&["a.txt", "b.txt"], pane_center, &[&["a.txt", "b.txt"]], cx);
    let active = |cx: &mut TestAppContext| {
        cx.read(|cx| {
            let workbench = drops.window.read(cx).workbench.read(cx);
            let pane = workbench.center_pane().unwrap();
            workbench.pane(pane).unwrap().active_tab_id()
        })
    };
    let shown = active(cx);
    drops.drop(&["a.txt"], pane_center, &[&["a.txt", "b.txt"]], cx);
    crate::test_support::wait_until(cx, |cx| active(cx) != shown);
}

#[gpui::test]
fn files_dropped_in_the_empty_center_open_there(cx: &mut TestAppContext) {
    let drops = FileDrops::new(cx);
    cx.update_window(drops.native_window, |_, native_window, cx| {
        drops
            .window
            .update(cx, |window, cx| window.close_active_tab(native_window, cx))
    })
    .unwrap();
    settle(cx);
    drops.drop(
        &["a.txt", "b.txt"],
        |visual| visual.debug_bounds("empty-center").unwrap().center(),
        &[&["a.txt", "b.txt"]],
        cx,
    );
}

#[gpui::test]
fn a_file_of_another_windows_project_opens_where_it_was_dropped(cx: &mut TestAppContext) {
    let drops = FileDrops::new(cx);
    let other = cx.update(|cx| super::super::launch::open_product_window_with(None, None, cx));
    let root = ResourceUri::from_url(url::Url::from_file_path(drops.directory.path()).unwrap());
    other.update(cx, |window, cx| {
        window.replace_workspace_roots(vec![root], cx);
    });
    settle(cx);
    drops.drop(&["a.txt"], pane_center, &[&["a.txt"]], cx);
    assert!(open_files(&other, cx).concat().is_empty());
}

#[gpui::test]
fn a_file_drag_that_leaves_the_window_clears_the_preview(cx: &mut TestAppContext) {
    let drops = FileDrops::new(cx);
    let (_, previewed) = drops.enter(&["a.txt"], pane_center, cx);
    assert!(previewed);
    drops.exit(cx);
    assert!(!drops.previews(cx));
}

#[gpui::test]
fn dropped_files_have_no_target_while_the_palette_is_open(cx: &mut TestAppContext) {
    let drops = FileDrops::new(cx);
    drops
        .window
        .update(cx, |window, cx| window.open_command_palette(cx));
    settle(cx);
    let (position, previewed) = drops.enter(&["a.txt"], pane_center, cx);
    assert!(!previewed);
    drops.submit(position, cx);
    assert!(open_files(&drops.window, cx).concat().is_empty());
}

#[gpui::test]
fn files_target_the_tab_bar_of_a_terminal_but_not_its_body(cx: &mut TestAppContext) {
    let drops = FileDrops::new(cx);
    open_center_terminal(&drops.window, drops.native_window, cx);
    let (_, previewed) = drops.enter(&["a.txt"], pane_center, cx);
    assert!(!previewed);
    drops.exit(cx);
    let panes = open_files(&drops.window, cx);
    let (position, _) = drops.enter(&["a.txt"], pane_center, cx);
    drops.submit(position, cx);
    settle(cx);
    assert_eq!(open_files(&drops.window, cx), panes);
    drops.drop(
        &["a.txt"],
        |visual| {
            let pane = visual.debug_bounds("pane-1").unwrap();
            point(pane.center().x, pane.top() + px(8.))
        },
        &[&["a.txt"]],
        cx,
    );
}
