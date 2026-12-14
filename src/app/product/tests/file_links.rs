//! File locations written in editors: where they are looked up and how
//! several matches are offered.
use super::*;
use crate::app::terminal::links::FileLocation;
use crate::test_support::settle;
use knot_model::file_links::FileTarget;

fn local_filesystems(cx: &mut TestAppContext) {
    let mut filesystems = knot_model::filesystem::FileSystemProviderRegistry::default();
    filesystems
        .register(
            "file",
            std::sync::Arc::new(knot_model::filesystem::LocalFileSystemProvider::unrestricted()),
        )
        .unwrap();
    cx.set_global(ApplicationFileSystems(std::sync::Arc::new(filesystems)));
}

fn file_uri(path: &std::path::Path) -> ResourceUri {
    ResourceUri::from_url(url::Url::from_file_path(path).unwrap())
}

/// The files `path` names for an editor of `document` in `native_window`.
fn find(
    native_window: gpui::AnyWindowHandle,
    document: Option<&ResourceUri>,
    path: &str,
    cx: &mut TestAppContext,
) -> Vec<ResourceUri> {
    let search = cx
        .read(|cx| KnotWindow::editor_file_search(native_window, document, cx))
        .unwrap();
    futures::executor::block_on(search.find(&FileTarget::Path(path.into())))
}

#[gpui::test]
fn editor_paths_resolve_in_the_documents_folder_then_the_workspace(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let root = temp_directory(&temp);
    for (path, text) in [("docs/a.md", ""), ("notes/a.md", ""), ("notes/b.md", "")] {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    let documents = install_globals(cx);
    local_filesystems(cx);
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    let (window, native_window) = product_window(document, model, cx);
    window.update(cx, |window, cx| {
        window.replace_workspace_roots(
            vec![
                ResourceUri::parse(url::Url::from_directory_path(&root).unwrap().as_str()).unwrap(),
            ],
            cx,
        );
    });
    settle(cx);

    // An untitled document has no folder: only the workspace answers.
    assert_eq!(
        find(native_window, None, "docs/a.md", cx),
        [file_uri(&root.join("docs/a.md"))]
    );
    assert!(find(native_window, None, "b.md", cx).is_empty());

    // A file's folder is tried first, and wins alone.
    let note = file_uri(&root.join("notes/b.md"));
    assert_eq!(
        find(native_window, Some(&note), "b.md", cx),
        [file_uri(&root.join("notes/b.md"))]
    );
    assert_eq!(
        find(native_window, Some(&note), "a.md", cx),
        [file_uri(&root.join("notes/a.md"))]
    );
}

#[gpui::test]
fn an_editor_location_naming_several_files_lists_them_to_choose_from(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    let (filesystems, provider) = memory_filesystems_with_provider();
    for file in ["a/Foo.java", "b/Foo.java"] {
        provider
            .seed_directory(ResourceUri::parse(&format!("mem://product/{}", &file[..1])).unwrap())
            .unwrap();
        provider
            .seed_file(
                ResourceUri::parse(&format!("mem://product/{file}")).unwrap(),
                b"class Foo {}\n",
            )
            .unwrap();
    }
    cx.set_global(ApplicationFileSystems(filesystems));
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    let (window, native_window) = product_window(document, model, cx);
    let locations: Vec<FileLocation> = ["a/Foo.java", "b/Foo.java"]
        .iter()
        .map(|file| FileLocation {
            uri: ResourceUri::parse(&format!("mem://product/{file}")).unwrap(),
            line: Some(1),
            column: Some(7),
        })
        .collect();
    cx.update(|cx| {
        KnotWindow::open_editor_files(native_window, &locations, Default::default(), cx)
    });
    settle(cx);
    let rows = cx.read(|cx| {
        let dropdown = window.read(cx).list_dropdown.as_ref().unwrap();
        let list = dropdown.list.innermost();
        (0..list.visible().len())
            .map(|index| list.entry(index).unwrap().name().to_owned())
            .collect::<Vec<_>>()
    });
    assert_eq!(rows.len(), 2);
    assert!(rows[0].ends_with("a/Foo.java") && rows[1].ends_with("b/Foo.java"));

    // Choosing one opens it at the location.
    cx.update_window(native_window, |_, window, _| window.activate_window())
        .unwrap();
    cx.refresh().unwrap();
    cx.simulate_keystrokes(native_window, "down enter");
    crate::app::product::driver::settle_window(&window, cx);
    cx.read(|cx| {
        let window = window.read(cx);
        let pane = window.workbench.read(cx).focused_pane().unwrap();
        let document = pane.active_tab().document_id().unwrap();
        let uri = cx
            .global::<crate::app::documents::ApplicationDocuments>()
            .0
            .read(cx)
            .get(document)
            .unwrap()
            .resource_uri()
            .unwrap()
            .to_string();
        assert_eq!(uri, "mem://product/b/Foo.java");
        let editor = window.active_center_editor(cx).unwrap().upgrade().unwrap();
        assert_eq!(editor.read(cx).editor().read(cx).caret(), (0, 6));
    });
}
