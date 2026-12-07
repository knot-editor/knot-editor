//! Window-owned workspace operations through the public host.

use crate::test_support::settle;

use super::operations::{empty_product_window, install_operation_fixture};
use super::*;
use crate::app::extensions;

#[gpui::test]
fn public_workspace_operations_validate_before_commit_and_preserve_documents(
    cx: &mut TestAppContext,
) {
    let documents = install_globals(cx);
    let (filesystems, _) = memory_filesystems_with_provider();
    cx.set_global(ApplicationFileSystems(filesystems));
    let host = cx.update(extensions::host::install);
    let key = install_operation_fixture(
        &host,
        r#"
import { commands, documents, windows, workspaces } from "knot";
async function rejects(action, code) {
  try { await action(); } catch (error) { if (error.code === code) return; throw error; }
  throw new Error(`expected ${code}`);
}
await rejects(() => workspaces.openFolder("mem://product/src"), "ContextUnavailable");
await rejects(() => workspaces.replaceRoots([]), "ContextUnavailable");
await commands.register("workspaces.validate", async ({ target: command }) => {
  const wins = await windows.list(), target = wins[1].target;
  const ids = (await documents.list()).map(document => document.id).join();
  const first = await workspaces.openFolder("mem://product/src", { target });
  if (first.window !== target || first.generation !== 1 || first.roots.length !== 1 || first.roots[0].uri !== "mem://product/src") throw new Error("folder result");
  for (const value of [first, first.roots, first.roots[0]]) if (!Object.isFrozen(value)) throw new Error("mutable workspace");
  const retained = await workspaces.replaceRoots(["mem://product/./src"], { target });
  if (retained.roots[0].id !== first.roots[0].id || retained.generation !== 2) throw new Error("retained root identity");
  await rejects(() => workspaces.openFolder("mem://product/notes.txt", { target }), "ResourceWrongKind");
  await rejects(() => workspaces.openFolder("mem://product/invalid.txt", { target }), "ResourceWrongKind");
  await rejects(() => workspaces.openFolder("mem://product/missing", { target }), "ResourceNotFound");
  await rejects(() => workspaces.replaceRoots(["mem://product/missing"], { target }), "ResourceNotFound");
  await rejects(() => workspaces.replaceRoots(["not a URI"], { target }), "InvalidUri");
  await rejects(() => workspaces.openFolder("other://product/src", { target }), "ProviderFailure");
  for (const invalid of [{}, command, wins[0].panes[0].target, wins[0].panes[0].selected]) await rejects(() => workspaces.replaceRoots([], { target: invalid }), "InvalidTarget");
  if (JSON.stringify(await workspaces.get(target)) !== JSON.stringify(retained)) throw new Error("failed validation changed roots");
  const cleared = await workspaces.replaceRoots([], { target });
  if (cleared.generation !== 3 || cleared.roots.length !== 0) throw new Error("clear");
  const restored = await workspaces.openFolder("mem://product/src", { target });
  if (restored.generation !== 4 || restored.roots[0].id === first.roots[0].id) throw new Error("reinstall");
  const both = await workspaces.replaceRoots(["mem://product/", "mem://product/src", "mem://product/./src"], { target });
  if (both.generation !== 5 || both.roots.length !== 2 || both.roots[1].id !== restored.roots[0].id) throw new Error("ordered, deduplicated roots");
  if ((await workspaces.get(wins[0].target)).roots.length !== 0) throw new Error("wrong window mutated");
  const implicit = await workspaces.openFolder("mem://product/src");
  if (implicit.window !== wins[0].target) throw new Error("originating command window lost");
  if ((await documents.list()).map(document => document.id).join() !== ids) throw new Error("root change closed documents");
});
"#,
        "workspaces.validate",
        cx,
    );
    let (first, window) = empty_product_window(&documents, cx);
    let (second, _) = empty_product_window(&documents, cx);
    assert_eq!(
        wait_for_command(
            dispatch_product_command(&first, window, "workspaces.validate", cx),
            cx
        ),
        CommandOutcome::Completed
    );
    cx.read(|cx| {
        assert_eq!(first.read(cx).workspace.snapshot().generation(), 1);
        assert_eq!(second.read(cx).workspace.snapshot().generation(), 5);
        assert_eq!(documents.read(cx).documents().count(), 2);
    });
    host.update(cx, |host, cx| host.unload(key, cx).unwrap());
}

struct GatedStatProvider {
    inner: Arc<MemoryFileSystemProvider>,
    release: Mutex<Option<tokio::sync::oneshot::Receiver<()>>>,
}

impl FileSystemProvider for GatedStatProvider {
    fn normalize(&self, uri: ResourceUri) -> ProviderFuture<'_, ResourceUri> {
        self.inner.normalize(uri)
    }
    fn enumerate(&self, uri: ResourceUri) -> ProviderFuture<'_, Vec<ResourceEntry>> {
        self.inner.enumerate(uri)
    }
    fn read(&self, uri: ResourceUri) -> ProviderFuture<'_, ResourceFile> {
        self.inner.read(uri)
    }
    fn create(&self, uri: ResourceUri, bytes: Vec<u8>) -> ProviderFuture<'_, ResourceVersion> {
        self.inner.create(uri, bytes)
    }
    fn replace(
        &self,
        uri: ResourceUri,
        expected: ResourceVersion,
        bytes: Vec<u8>,
    ) -> ProviderFuture<'_, ResourceVersion> {
        self.inner.replace(uri, expected, bytes)
    }
    fn stat(&self, uri: ResourceUri) -> ProviderFuture<'_, ResourceStat> {
        let release = self.release.lock().unwrap().take();
        Box::pin(async move {
            if let Some(release) = release {
                let _ = release.await;
            }
            self.inner.stat(uri).await
        })
    }

    fn create_directory(&self, uri: ResourceUri) -> ProviderFuture<'_, ()> {
        self.inner.create_directory(uri)
    }

    fn rename(&self, from: ResourceUri, to: ResourceUri) -> ProviderFuture<'_, ()> {
        self.inner.rename(from, to)
    }

    fn copy(&self, from: ResourceUri, to: ResourceUri) -> ProviderFuture<'_, ()> {
        self.inner.copy(from, to)
    }

    fn delete(&self, uri: ResourceUri, permanent: bool) -> ProviderFuture<'_, ()> {
        self.inner.delete(uri, permanent)
    }
}

#[gpui::test]
fn workspace_validation_retains_window_and_rejects_superseded_or_unloaded_work(
    cx: &mut TestAppContext,
) {
    for scenario in ["focus", "roots", "close", "unload"] {
        let documents = install_globals(cx);
        let (_, inner) = memory_filesystems_with_provider();
        let (release, gate) = tokio::sync::oneshot::channel();
        let provider = Arc::new(GatedStatProvider {
            inner,
            release: Mutex::new(Some(gate)),
        });
        let mut filesystems = FileSystemProviderRegistry::default();
        filesystems.register("mem", provider.clone()).unwrap();
        cx.set_global(ApplicationFileSystems(Arc::new(filesystems)));
        let host = cx.update(extensions::host::install);
        let (first, window) = empty_product_window(&documents, cx);
        let (second, second_window) = empty_product_window(&documents, cx);
        let key = install_operation_fixture(
            &host,
            r#"
import { commands, workspaces, workbench } from "knot";
await commands.register("workspaces.pending", async () => {
  try {
    const result = await workspaces.openFolder("mem://product/src");
    await workbench.writeClipboardText(`opened:${result.roots[0].uri}`);
  } catch (error) {
    if (error.code !== "InvalidTarget") throw error;
    await workbench.writeClipboardText(error.code);
  }
});
"#,
            "workspaces.pending",
            cx,
        );
        let pending = dispatch_product_command(&first, window, "workspaces.pending", cx);
        wait_for_api_condition(cx, |_| provider.release.lock().unwrap().is_none());
        match scenario {
            "focus" => {
                cx.update_window(second_window, |_, native_window, cx| {
                    native_window.activate_window();
                    second.update(cx, |window, cx| window.focus_active_surface(cx));
                })
                .unwrap();
            }
            "roots" => {
                first.update(cx, |window, cx| {
                    window.install_workspace(ResourceUri::parse("mem://product/").unwrap(), cx)
                });
            }
            "close" => {
                assert_eq!(
                    wait_for_command(
                        dispatch_product_command(&first, window, CLOSE_WINDOW_COMMAND, cx),
                        cx
                    ),
                    CommandOutcome::Completed
                );
            }
            "unload" => host.update(cx, |host, cx| host.unload(key, cx).unwrap()),
            _ => unreachable!(),
        }
        release.send(()).unwrap();
        let outcome = wait_for_command(pending, cx);
        assert_eq!(
            outcome,
            match scenario {
                "close" => CommandOutcome::InvalidTarget,
                "unload" => CommandOutcome::Cancelled,
                _ => CommandOutcome::Completed,
            }
        );
        settle(cx);
        let snapshot = cx.read(|cx| first.read(cx).workspace.snapshot());
        match scenario {
            "focus" => {
                assert_eq!(
                    snapshot.first_root().unwrap().to_string(),
                    "mem://product/src"
                );
                assert!(cx.read(|cx| second.read(cx).workspace.snapshot().roots().is_empty()));
            }
            "roots" => {
                assert_eq!(snapshot.first_root().unwrap().to_string(), "mem://product/");
            }
            "close" | "unload" => assert!(snapshot.roots().is_empty()),
            _ => unreachable!(),
        }
        if scenario != "unload" {
            assert_eq!(
                cx.read(|cx| cx.read_from_clipboard().unwrap().text().unwrap()),
                if scenario == "focus" {
                    "opened:mem://product/src"
                } else {
                    "InvalidTarget"
                }
            );
            host.update(cx, |host, cx| host.unload(key, cx).unwrap());
        }
        if scenario != "close" {
            cx.update_window(window, |_, native_window, _| native_window.remove_window())
                .unwrap();
        }
        cx.update_window(second_window, |_, native_window, _| {
            native_window.remove_window()
        })
        .unwrap();
    }
}

#[gpui::test]
fn explicit_workspace_operations_work_in_an_empty_product_workbench(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    let (filesystems, _) = memory_filesystems_with_provider();
    cx.set_global(ApplicationFileSystems(filesystems));
    let opening = cx.update(open_tab_transfer_window);
    let window = cx.foreground_executor().block_test(opening).unwrap();
    let window = cx
        .update_window(*window, |root, _, _| root.downcast::<KnotWindow>().unwrap())
        .unwrap();
    let host = cx.update(extensions::host::install);
    let key = install_operation_fixture(
        &host,
        r#"
import { commands, windows, workspaces } from "knot";
const window = (await windows.list())[0];
if (window.panes.length !== 0) throw new Error("expected empty workbench");
const opened = await workspaces.openFolder("mem://product/src", { target: window.target });
if (opened.generation !== 1 || opened.window !== window.target) throw new Error("empty window roots");
const cleared = await workspaces.replaceRoots([], { target: window.target });
if (cleared.generation !== 2 || cleared.roots.length !== 0) throw new Error("empty window clear");
await commands.register("workspaces.empty-ready", () => {});
"#,
        "workspaces.empty-ready",
        cx,
    );
    cx.read(|cx| {
        assert_eq!(window.read(cx).workspace.snapshot().generation(), 2);
        assert_eq!(documents.read(cx).documents().count(), 0);
    });
    host.update(cx, |host, cx| host.unload(key, cx).unwrap());
}

#[gpui::test]
fn add_folder_appends_a_root_and_open_leaves_a_window_with_roots_alone(cx: &mut TestAppContext) {
    let first_dir = tempfile::tempdir().unwrap();
    let second_dir = tempfile::tempdir().unwrap();
    let file_uri = |path: &std::path::Path| {
        ResourceUri::parse(url::Url::from_file_path(path).unwrap().as_str()).unwrap()
    };
    let first = file_uri(first_dir.path());
    let documents = install_globals(cx);
    cx.set_global(ApplicationOpenDialog(Arc::new(FixedOpenDialog(
        OpenDialogOutcome::Selected(second_dir.path().to_path_buf()),
    ))));
    let (window, native_window) = empty_product_window(&documents, cx);
    window.update(cx, |window, cx| {
        window.install_workspace(first.clone(), cx);
    });
    let roots = |cx: &TestAppContext| {
        cx.read(|cx| {
            window
                .read(cx)
                .workspace
                .snapshot()
                .roots()
                .iter()
                .map(|root| (root.id, root.uri.clone()))
                .collect::<Vec<_>>()
        })
    };
    let installed = roots(cx);

    let add = super::super::commands::ADD_FOLDER_COMMAND;
    assert_eq!(
        wait_for_command(
            dispatch_product_command(&window, native_window, add, cx),
            cx
        ),
        CommandOutcome::Completed
    );
    wait_for_api_condition(cx, |cx| {
        window.read(cx).workspace.snapshot().roots().len() == 2
    });
    let added = roots(cx);
    assert_eq!(added[0], installed[0]);
    let second = added[1].1.clone();
    assert_eq!(second, file_uri(second_dir.path()));

    // Adding a folder that is already a root changes nothing.
    let generation = cx.read(|cx| window.read(cx).workspace.snapshot().generation());
    window.update(cx, |window, cx| {
        window.add_workspace_root(second.clone(), cx)
    });
    assert_eq!(
        cx.read(|cx| window.read(cx).workspace.snapshot().generation()),
        generation
    );

    // Open leaves a window that has roots alone and opens the folder in a new
    // window.
    window.update(cx, |window, cx| {
        window.add_workspace_root(second.clone(), cx);
    });
    assert_eq!(roots(cx).len(), 2);
    let windows = cx.update(|cx| cx.windows().len());
    assert_eq!(
        wait_for_command(
            dispatch_product_command(&window, native_window, super::super::OPEN_COMMAND, cx),
            cx
        ),
        CommandOutcome::Completed
    );
    wait_for_api_condition(cx, |cx| cx.windows().len() == windows + 1);
    assert_eq!(roots(cx).len(), 2);
}

#[gpui::test]
fn remove_and_make_primary_edit_the_roots_and_keep_retained_identity(cx: &mut TestAppContext) {
    let dirs = [(); 3].map(|_| tempfile::tempdir().unwrap());
    let uris = dirs.each_ref().map(|dir| {
        ResourceUri::parse(url::Url::from_file_path(dir.path()).unwrap().as_str()).unwrap()
    });
    let documents = install_globals(cx);
    let (window, native_window) = empty_product_window(&documents, cx);
    window.update(cx, |window, cx| {
        window.replace_workspace_roots(uris.to_vec(), cx);
    });
    let roots = |cx: &TestAppContext| {
        cx.read(|cx| {
            window
                .read(cx)
                .workspace
                .snapshot()
                .roots()
                .iter()
                .map(|root| (root.id, root.uri.clone()))
                .collect::<Vec<_>>()
        })
    };
    let installed = roots(cx);
    let choose = |command: &'static str, uri: &ResourceUri, cx: &mut TestAppContext| {
        let pending = dispatch_product_command(&window, native_window, command, cx);
        settle(cx);
        window.update(cx, |window, cx| {
            window.finish_transient(
                crate::app::transient::TransientOutcome::Picker(
                    uri.as_url().to_string(),
                    Vec::new(),
                ),
                cx,
            )
        });
        assert_eq!(wait_for_command(pending, cx), CommandOutcome::Completed);
        settle(cx);
    };
    let remove = super::super::commands::REMOVE_FOLDER_COMMAND;
    let make_primary = super::super::commands::MAKE_PRIMARY_FOLDER_COMMAND;

    choose(make_primary, &uris[2], cx);
    let moved = roots(cx);
    assert_eq!(
        moved,
        vec![
            installed[2].clone(),
            installed[0].clone(),
            installed[1].clone()
        ]
    );

    choose(remove, &uris[0], cx);
    assert_eq!(roots(cx), vec![installed[2].clone(), installed[1].clone()]);

    choose(remove, &uris[2], cx);
    assert_eq!(roots(cx), vec![installed[1].clone()]);

    // With one root the commands are unavailable and open no picker.
    let pending = dispatch_product_command(&window, native_window, remove, cx);
    assert_eq!(wait_for_command(pending, cx), CommandOutcome::Unavailable);
    assert!(cx.read(|cx| window.read(cx).transient.is_none()));
    assert_eq!(roots(cx), vec![installed[1].clone()]);
}

#[gpui::test]
fn folder_commands_need_more_than_one_root_to_be_listed_or_run(cx: &mut TestAppContext) {
    let dirs = [(); 2].map(|_| tempfile::tempdir().unwrap());
    let uris = dirs.each_ref().map(|dir| {
        ResourceUri::parse(url::Url::from_file_path(dir.path()).unwrap().as_str()).unwrap()
    });
    let documents = install_globals(cx);
    let (window, native_window) = empty_product_window(&documents, cx);
    let remove = super::super::commands::REMOVE_FOLDER_COMMAND;
    let make_primary = super::super::commands::MAKE_PRIMARY_FOLDER_COMMAND;
    let palette_names = |cx: &mut TestAppContext| {
        native_window.run(cx, |cx| {
            window.update(cx, |window, cx| window.open_command_palette(cx));
        });
        let labels = cx.update(|cx| {
            let picker = window
                .read(cx)
                .command_palette
                .as_ref()
                .unwrap()
                .picker()
                .clone();
            let picker = picker.read(cx);
            picker
                .visible_entries()
                .into_iter()
                .map(|entry| picker.entry(entry).label.to_string())
                .collect::<Vec<_>>()
        });
        window.update(cx, |window, _| window.command_palette = None);
        labels
    };
    let offered = |labels: &[String]| {
        (
            labels
                .iter()
                .any(|label| label == "Remove Folder from Workspace…"),
            labels.iter().any(|label| label == "Make Primary Folder…"),
        )
    };

    window.update(cx, |window, cx| {
        window.replace_workspace_roots(vec![uris[0].clone()], cx);
    });
    assert_eq!(offered(&palette_names(cx)), (false, false));
    for command in [remove, make_primary] {
        let pending = dispatch_product_command(&window, native_window, command, cx);
        assert_eq!(wait_for_command(pending, cx), CommandOutcome::Unavailable);
    }

    window.update(cx, |window, cx| {
        window.replace_workspace_roots(uris.to_vec(), cx);
    });
    assert_eq!(offered(&palette_names(cx)), (true, true));
}

#[gpui::test]
fn opening_a_window_applies_its_roots_or_closes_it_again(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    let (filesystems, _) = memory_filesystems_with_provider();
    cx.set_global(ApplicationFileSystems(filesystems));
    let (_shell, _window) = empty_product_window(&documents, cx);
    let host = cx.update(extensions::host::install);
    let key = install_operation_fixture(
        &host,
        r#"
import { commands, windows } from "knot";
const blank = await windows.open();
if (blank.workspace.roots.length !== 0) throw new Error("blank window has roots");
const opened = await windows.open({ roots: ["mem://product/src", "mem://product/"] });
const roots = opened.workspace.roots.map((root) => root.uri);
if (roots.join() !== "mem://product/src,mem://product/") throw new Error(`roots ${roots}`);
if ((await windows.list()).length !== 3) throw new Error("expected three windows");
let code = null;
try {
  await windows.open({ roots: ["mem://product/missing"] });
} catch (error) {
  code = error.code;
}
if (code !== "ResourceNotFound") throw new Error(`missing root ${code}`);
if ((await windows.list()).length !== 3) throw new Error("rejected window stayed open");
await commands.register("windows.open-ready", () => {});
"#,
        "windows.open-ready",
        cx,
    );
    host.update(cx, |host, cx| host.unload(key, cx).unwrap());
}
