//! Save cleanup: trailing whitespace and the final newline.
use super::*;
use crate::app::documents::DocumentDirty;
use crate::app::settings::{
    ApplicationSettings, FILES_INSERT_FINAL_NEWLINE, FILES_TRIM_TRAILING_WHITESPACE, SettingsScope,
};

// The caret starts on the first line, which has nothing to trim.
const DIRTY: &str = "x\na  \nb\t\nc";
const CLEAN: &str = "x\na\nb\nc\n";

struct Saved {
    document: crate::app::documents::DocumentId,
    model: Entity<Buffer>,
    window: Entity<KnotWindow>,
    native_window: gpui::AnyWindowHandle,
    provider: Arc<MemoryFileSystemProvider>,
    uri: ResourceUri,
}

fn saved_document(cx: &mut TestAppContext, model: BufferModel) -> Saved {
    let documents = install_globals(cx);
    cx.set_global(ApplicationSettings::default());
    set(
        FILES_TRIM_TRAILING_WHITESPACE.key(),
        "all".into(),
        SettingsScope::default(),
        cx,
    );
    let (filesystems, provider) = memory_filesystems_with_provider();
    cx.set_global(ApplicationFileSystems(filesystems));
    let uri = ResourceUri::parse("mem://product/created.txt").unwrap();
    let model = cx.new(|_| Buffer::new(model));
    let document = documents.update(cx, |documents, cx| {
        documents.create_destination("created.txt", model.clone(), uri.clone(), cx)
    });
    let (window, native_window) = product_window(document, model.clone(), cx);
    Saved {
        document,
        model,
        native_window,
        window,
        provider,
        uri,
    }
}

fn save(saved: &Saved, cx: &mut TestAppContext) {
    let execution = dispatch_product_command(&saved.window, saved.native_window, SAVE_COMMAND, cx);
    assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
}

fn written(saved: &Saved) -> Vec<u8> {
    pollster::block_on(saved.provider.read(saved.uri.clone()))
        .unwrap()
        .bytes
}

fn set(key: &str, value: serde_json::Value, scope: SettingsScope, cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.global_mut::<ApplicationSettings>()
            .0
            .set(key, value, scope)
            .unwrap()
    });
}

#[gpui::test]
fn save_writes_the_cleaned_text_and_undo_restores_it_as_unsaved(cx: &mut TestAppContext) {
    let saved = saved_document(cx, BufferModel::from_text(DIRTY));
    save(&saved, cx);
    assert_eq!(written(&saved), CLEAN.as_bytes());
    assert_eq!(cx.read(|cx| saved.model.read(cx).text()), CLEAN);
    let is_dirty = |cx: &mut TestAppContext| {
        cx.read(|cx| {
            let documents = cx.global::<ApplicationDocuments>().0.read(cx);
            documents.get(saved.document).unwrap().is_dirty(cx)
        })
    };
    assert!(!is_dirty(cx));

    cx.update_window(saved.native_window, |_, _, cx| {
        let workbench = saved.window.read(cx).workbench.read(cx);
        let pane = workbench.focused_pane().unwrap();
        let editor = workbench
            .editor(pane.active_tab())
            .unwrap()
            .read(cx)
            .editor()
            .clone();
        editor.update(cx, |editor, cx| {
            editor.execute_editing_command("editor.undo", cx)
        });
    })
    .unwrap();
    assert_eq!(cx.read(|cx| saved.model.read(cx).text()), DIRTY);
    assert!(is_dirty(cx));
}

#[gpui::test]
fn a_language_or_document_setting_can_opt_out(cx: &mut TestAppContext) {
    let saved = saved_document(cx, BufferModel::from_text(DIRTY));
    let language = cx.read(|cx| crate::app::languages::effective_language(saved.model.read(cx)));
    let scope = SettingsScope {
        language: Some(language),
        ..Default::default()
    };
    set(
        FILES_TRIM_TRAILING_WHITESPACE.key(),
        "off".into(),
        scope.clone(),
        cx,
    );
    set(FILES_INSERT_FINAL_NEWLINE.key(), false.into(), scope, cx);
    save(&saved, cx);
    assert_eq!(written(&saved), DIRTY.as_bytes());

    // A document's own value beats the language's.
    let document = cx.read(|cx| saved.model.read(cx).document()).unwrap();
    set(
        FILES_INSERT_FINAL_NEWLINE.key(),
        true.into(),
        SettingsScope {
            document: Some(document.to_string()),
            ..Default::default()
        },
        cx,
    );
    save(&saved, cx);
    assert_eq!(written(&saved), b"x\na  \nb\t\nc\n");
}

fn save_with_cleanup_off_at(glob: &str, cx: &mut TestAppContext) -> Vec<u8> {
    let saved = saved_document(cx, BufferModel::from_text(DIRTY));
    let scope = SettingsScope {
        path: Some(glob.into()),
        ..Default::default()
    };
    set(
        FILES_TRIM_TRAILING_WHITESPACE.key(),
        "off".into(),
        scope.clone(),
        cx,
    );
    set(FILES_INSERT_FINAL_NEWLINE.key(), false.into(), scope, cx);
    save(&saved, cx);
    written(&saved)
}

#[gpui::test]
fn save_cleanup_follows_a_path_scoped_setting_over_the_document(cx: &mut TestAppContext) {
    assert_eq!(save_with_cleanup_off_at("/**", cx), DIRTY.as_bytes());
}

#[gpui::test]
fn save_cleanup_ignores_a_path_scoped_setting_elsewhere(cx: &mut TestAppContext) {
    assert_eq!(
        save_with_cleanup_off_at("/elsewhere/**", cx),
        CLEAN.as_bytes()
    );
}

#[gpui::test]
fn save_as_cleans_the_text_too(cx: &mut TestAppContext) {
    let saved = saved_document(cx, BufferModel::from_text(DIRTY));
    let uri = ResourceUri::parse("mem://product/elsewhere.txt").unwrap();
    cx.set_global(ApplicationSaveDialog(Arc::new(FixedSaveDialog(
        SaveDialogOutcome::Selected(uri.clone()),
    ))));
    let execution =
        dispatch_product_command(&saved.window, saved.native_window, SAVE_AS_COMMAND, cx);
    assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
    let bytes = pollster::block_on(saved.provider.read(uri)).unwrap().bytes;
    assert_eq!(bytes, CLEAN.as_bytes());
}

#[gpui::test]
fn a_read_only_document_saves_unchanged(cx: &mut TestAppContext) {
    let saved = saved_document(cx, BufferModel::from_read_only_text(DIRTY));
    save(&saved, cx);
    assert_eq!(written(&saved), DIRTY.as_bytes());
}

fn save_all(saved: &Saved, cx: &mut TestAppContext) {
    let execution = dispatch_product_command(
        &saved.window,
        saved.native_window,
        crate::app::product::commands::SAVE_ALL_COMMAND,
        cx,
    );
    assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
}

#[gpui::test]
fn save_all_cleans_up_through_the_focused_editor_and_keeps_its_cursor_line(
    cx: &mut TestAppContext,
) {
    // The caret starts on the first line.
    let saved = saved_document(cx, BufferModel::from_text("x  \na  \nb"));
    save_all(&saved, cx);
    assert_eq!(written(&saved), b"x  \na\nb\n");
}

#[gpui::test]
fn save_all_cleans_up_a_document_without_an_editor_on_every_line(cx: &mut TestAppContext) {
    let saved = saved_document(cx, BufferModel::from_text("clean\n"));
    let documents = cx.read(|cx| cx.global::<ApplicationDocuments>().0.clone());
    let uri = ResourceUri::parse("mem://product/background.txt").unwrap();
    saved.provider.seed_file(uri.clone(), b"old").unwrap();
    let opened = pollster::block_on(saved.provider.read(uri.clone())).unwrap();
    let model = cx.new(|_| Buffer::new(BufferModel::from_text("x")));
    let id = documents.update(cx, |documents, cx| {
        documents.create_persisted(
            "background.txt",
            model.clone(),
            uri.clone(),
            0,
            opened.version,
            cx,
        )
    });
    model.update(cx, |model, _| model.replace(1..1, "  \na  \nb").unwrap());
    cx.read(|cx| assert!(documents.read(cx).get(id).unwrap().is_dirty(cx)));
    save_all(&saved, cx);
    let bytes = pollster::block_on(saved.provider.read(uri)).unwrap().bytes;
    assert_eq!(bytes, b"x\na\nb\n");
}
