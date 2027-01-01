//! Drops on the rows of an extension tree reach the view's `drop` and
//! `dropFiles` commands with their arguments.
use super::*;
use crate::test_support::settle;
use gpui::{ExternalPaths, FileDropEvent};
use knot_protocol::ExtensionKey;

const SOURCE: &str = r#"
import { commands, workbench } from "knot";
await workbench.registerView({
  id: "example.drag",
  title: "Drag",
  drop: "test.drop",
  dropFiles: "test.dropFiles",
  content: { kind: "tree", provider: {
    getChildren(parentId) {
      return parentId === null ? [
        { id: "folder", label: "Folder", collapsibleState: "collapsed",
          dropTarget: true, arguments: { path: "folder" } },
        { id: "file", label: "File", collapsibleState: "none",
          draggable: true, arguments: { path: "file" } },
      ] : [];
    },
  } },
});
for (const name of ["test.drop", "test.dropFiles"]) {
  await commands.register(name, async (drop) => {
    await workbench.writeClipboardText(JSON.stringify(drop.arguments));
  });
}
"#;

fn load_source(
    host: &Entity<crate::app::extensions::host::ProductExtensionHost>,
    cx: &mut TestAppContext,
) {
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
}

/// A window showing the tree of [`SOURCE`], laid out and focused.
fn tree_window(cx: &mut TestAppContext) -> gpui::AnyWindowHandle {
    let (native_window, tree) = unfocused_tree_window(cx);
    cx.update_window(native_window, |_, native_window, cx| {
        let handle = tree.read(cx).focus_handle(cx);
        handle.focus(native_window, cx);
        focus_view(&handle, native_window, cx);
    })
    .unwrap();
    settle(cx);
    cx.refresh().unwrap();
    native_window
}

/// A window showing the tree of [`SOURCE`] beside its focused document.
fn unfocused_tree_window(
    cx: &mut TestAppContext,
) -> (
    gpui::AnyWindowHandle,
    Entity<crate::app::tree_view::TreeView>,
) {
    let documents = install_globals(cx);
    cx.update(super::super::bind_product_keys);
    let host = cx.update(super::super::super::extensions::host::install);
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    let (window, native_window) = product_window(document, model, cx);
    load_source(&host, cx);
    let tree = wait_for_contributed_view(&window, "example.drag", cx);
    wait_for_api_condition(cx, |cx| tree.read(cx).root_labels().len() == 2);
    settle(cx);
    cx.refresh().unwrap();
    (native_window, tree)
}

fn center(
    native_window: gpui::AnyWindowHandle,
    index: usize,
    cx: &mut TestAppContext,
) -> gpui::Point<gpui::Pixels> {
    VisualTestContext::from_window(native_window, cx)
        .debug_bounds(Box::leak(
            format!("extension-tree-row-{index}").into_boxed_str(),
        ))
        .expect("the row is laid out")
        .center()
}

fn wait_for_clipboard(expected: &str, cx: &mut TestAppContext) {
    wait_for_api_condition(cx, |cx| {
        cx.read_from_clipboard()
            .is_some_and(|item| item.text().as_deref() == Some(expected))
    });
}

#[gpui::test]
fn a_drop_reaches_the_view_command_with_both_rows_and_the_copy_flag(cx: &mut TestAppContext) {
    let native_window = tree_window(cx);
    let from = center(native_window, 1, cx);
    let to = center(native_window, 0, cx);
    let option = Modifiers {
        alt: true,
        ..Default::default()
    };
    let mut visual = VisualTestContext::from_window(native_window, cx);
    visual.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    visual.simulate_mouse_move(from + point(px(12.), px(0.)), MouseButton::Left, option);
    visual.refresh().unwrap();
    visual.simulate_mouse_move(to, MouseButton::Left, option);
    visual.refresh().unwrap();
    visual.simulate_mouse_up(to, MouseButton::Left, option);
    drop(visual);

    wait_for_clipboard(
        r#"{"copy":true,"source":{"arguments":{"path":"file"},"id":"file"},"target":{"arguments":{"path":"folder"},"id":"folder"}}"#,
        cx,
    );
}

#[gpui::test]
fn dropped_files_reach_the_view_command_with_their_uris_and_the_row(cx: &mut TestAppContext) {
    let native_window = tree_window(cx);
    drop_files(native_window, cx);
}

/// The command runs on the tree only while it has focus, which the drop gives
/// it.
#[gpui::test]
fn files_dropped_on_a_tree_without_focus_reach_its_command(cx: &mut TestAppContext) {
    let (native_window, _) = unfocused_tree_window(cx);
    drop_files(native_window, cx);
}

/// Drop files on the folder row, and expect its command to get them.
fn drop_files(native_window: gpui::AnyWindowHandle, cx: &mut TestAppContext) {
    let position = center(native_window, 0, cx);
    let mut visual = VisualTestContext::from_window(native_window, cx);
    visual.simulate_event(FileDropEvent::Entered {
        position,
        paths: ExternalPaths(["/tmp/a b.txt".into(), "/tmp/c".into()].into()),
    });
    visual.refresh().unwrap();
    visual.simulate_event(FileDropEvent::Submit { position });
    drop(visual);

    wait_for_clipboard(
        r#"{"files":["file:///tmp/a%20b.txt","file:///tmp/c"],"target":{"arguments":{"path":"folder"},"id":"folder"}}"#,
        cx,
    );
}
