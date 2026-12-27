//! Watching persisted documents and reloading clean ones from changed files.
use super::editor_api::active_editor;
use super::*;
use crate::app::documents::{DocumentDirty, ExternalChange};
use crate::app::product::document_watch;
use crate::app::settings::{FILES_WATCH_DOCUMENTS, set_boolean};
use crate::test_support::settle;
use crate::test_support::wait_until;

const TEXT: &str = "one\ntwo\n    three\n    four\nfive\n";

struct Fixture {
    provider: Arc<MemoryFileSystemProvider>,
    uri: ResourceUri,
    model: Entity<Buffer>,
    document: super::super::DocumentId,
    documents: Entity<DocumentCollection>,
    window: Entity<KnotWindow>,
    native_window: gpui::AnyWindowHandle,
}

async fn fixture(cx: &mut TestAppContext) -> Fixture {
    fixture_with(cx, false).await
}

/// Like [`fixture`]; with `held_watches`, provider watches wait for
/// `start_watches` before they run.
async fn fixture_with(cx: &mut TestAppContext, held_watches: bool) -> Fixture {
    let documents = install_globals(cx);
    cx.set_global(save_without_cleanup());
    let (filesystems, provider) = memory_filesystems_with_provider();
    if held_watches {
        provider.defer_watch_starts();
    }
    cx.set_global(ApplicationFileSystems(filesystems));
    let uri = ResourceUri::parse("mem://product/notes.txt").unwrap();
    provider.seed_file(uri.clone(), TEXT).unwrap();
    let opened = provider.read(uri.clone()).await.unwrap();
    let model = cx.new(|_| Buffer::new(BufferModel::from_text(TEXT)));
    let document = documents.update(cx, |documents, cx| {
        documents.create_persisted(
            "notes.txt",
            model.clone(),
            uri.clone(),
            0,
            opened.version,
            cx,
        )
    });
    let (window, native_window) = product_window(document, model.clone(), cx);
    cx.update_window(native_window, |_, native_window, _| {
        native_window.activate_window()
    })
    .unwrap();
    settle(cx);
    Fixture {
        provider,
        uri,
        model,
        document,
        documents,
        native_window,
        window,
    }
}

impl Fixture {
    fn text(&self, cx: &mut TestAppContext) -> String {
        self.model.read_with(cx, |model, _| model.text())
    }

    fn dirty(&self, cx: &mut TestAppContext) -> bool {
        cx.read(|cx| {
            self.documents
                .read(cx)
                .get(self.document)
                .unwrap()
                .is_dirty(cx)
        })
    }

    fn version(&self, cx: &mut TestAppContext) -> ResourceVersion {
        cx.read(|cx| {
            self.documents
                .read(cx)
                .get(self.document)
                .unwrap()
                .state()
                .persisted_version()
                .unwrap()
                .clone()
        })
    }
}

#[gpui::test]
async fn external_write_reloads_a_clean_document_in_place_as_one_undo_step(
    cx: &mut TestAppContext,
) {
    let f = fixture(cx).await;
    assert_eq!(f.provider.watch_count(), 1);
    let editor = active_editor(&f.window, cx);
    let caret = TEXT.find("five").unwrap();
    editor.update(cx, |editor, cx| {
        editor.set_selection(caret, caret, crate::app::editor::Reveal::Nearest, cx);
        assert!(editor.fold(2..4, cx));
    });
    let folded = cx.read(|cx| editor.read(cx).fold_regions(cx));
    assert_eq!(folded.len(), 1);
    let recorded = f.version(cx);

    let changed = "zero\none\ntwo\n    three\n    four\nfive\n";
    f.provider.seed_file(f.uri.clone(), changed).unwrap();
    wait_for_api_condition(cx, |cx| f.model.read(cx).text() == changed);

    assert!(!f.dirty(cx));
    assert_ne!(f.version(cx), recorded);
    cx.read(|cx| {
        assert_eq!(editor.read(cx).selection(cx), (caret + 5, caret + 5));
        let shifted = folded[0].start + 1..folded[0].end + 1;
        assert_eq!(&*editor.read(cx).fold_regions(cx), &[shifted]);
    });
    f.model.update(cx, |model, _| model.undo().unwrap());
    assert_eq!(f.text(cx), TEXT);
    assert!(f.dirty(cx));
}

#[gpui::test]
async fn knots_own_save_triggers_nothing(cx: &mut TestAppContext) {
    let f = fixture(cx).await;
    f.model
        .update(cx, |model, _| model.replace(0..0, "local ").unwrap());
    let execution = dispatch_product_command(&f.window, f.native_window, SAVE_COMMAND, cx);
    assert_eq!(
        execution.completion.await.unwrap(),
        CommandOutcome::Completed
    );
    let revision = f.model.read_with(cx, |model, _| model.revision());

    settle(cx);

    assert_eq!(f.model.read_with(cx, |model, _| model.revision()), revision);
    assert_eq!(f.text(cx), format!("local {TEXT}"));
    assert!(!f.dirty(cx));
}

#[gpui::test]
async fn a_same_content_write_only_records_the_version(cx: &mut TestAppContext) {
    let f = fixture(cx).await;
    let revision = f.model.read_with(cx, |model, _| model.revision());
    let recorded = f.version(cx);

    f.provider.seed_file(f.uri.clone(), TEXT).unwrap();
    wait_for_api_condition(cx, |cx| {
        f.documents
            .read(cx)
            .get(f.document)
            .unwrap()
            .state()
            .persisted_version()
            != Some(&recorded)
    });

    assert_eq!(f.model.read_with(cx, |model, _| model.revision()), revision);
    assert!(!f.dirty(cx));
}

#[gpui::test]
async fn activation_recheck_reloads_a_document_whose_event_was_missed(cx: &mut TestAppContext) {
    let f = fixture(cx).await;
    f.provider.seed_file(f.uri.clone(), "changed\n").unwrap();

    cx.update(document_watch::recheck_all);
    settle(cx);

    assert_eq!(f.text(cx), "changed\n");
    assert!(!f.dirty(cx));
}

#[gpui::test]
async fn a_change_while_the_watch_starts_reloads_once_it_runs(cx: &mut TestAppContext) {
    let f = fixture_with(cx, true).await;
    assert_eq!(f.provider.watch_count(), 1);
    f.provider.seed_file(f.uri.clone(), "changed\n").unwrap();
    settle(cx);
    assert_eq!(f.text(cx), TEXT);

    f.provider.start_watches();
    wait_for_api_condition(cx, |cx| f.model.read(cx).text() == "changed\n");
    assert!(!f.dirty(cx));
}

#[gpui::test]
async fn an_edit_racing_the_read_wins(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    let root = ResourceUri::parse("mem://product/").unwrap();
    let provider = Arc::new(MemoryFileSystemProvider::new(root).unwrap());
    let uri = ResourceUri::parse("mem://product/notes.txt").unwrap();
    provider.seed_file(uri.clone(), TEXT).unwrap();
    let opened = provider.read(uri.clone()).await.unwrap();
    provider.seed_file(uri.clone(), "external\n").unwrap();
    let (read_release, gated_read) = tokio::sync::oneshot::channel();
    let mut filesystems = FileSystemProviderRegistry::default();
    filesystems
        .register(
            "mem",
            Arc::new(GatedFileSystemProvider {
                inner: provider,
                read_release: Mutex::new(Some(gated_read)),
                replace_release: Mutex::new(None),
                written_release: Mutex::new(None),
            }),
        )
        .unwrap();
    cx.set_global(ApplicationFileSystems(Arc::new(filesystems)));
    let model = cx.new(|_| Buffer::new(BufferModel::from_text(TEXT)));
    let document = documents.update(cx, |documents, cx| {
        documents.create_persisted("notes.txt", model.clone(), uri, 0, opened.version, cx)
    });
    let _window = headless_window(document, model.clone(), cx);

    cx.update(document_watch::recheck_all);
    settle(cx);
    model.update(cx, |model, _| model.replace(0..0, "newer ").unwrap());
    read_release.send(()).unwrap();
    settle(cx);

    assert_eq!(
        model.read_with(cx, |model, _| model.text()),
        format!("newer {TEXT}")
    );
}

#[gpui::test]
async fn a_read_during_an_automatic_save_does_not_mark_the_saves_own_write(
    cx: &mut TestAppContext,
) {
    let documents = install_globals(cx);
    let root = ResourceUri::parse("mem://product/").unwrap();
    let provider = Arc::new(MemoryFileSystemProvider::new(root).unwrap());
    let uri = ResourceUri::parse("mem://product/notes.txt").unwrap();
    provider.seed_file(uri.clone(), TEXT).unwrap();
    let opened = provider.read(uri.clone()).await.unwrap();
    let (written_release, gated_written) = tokio::sync::oneshot::channel();
    let mut filesystems = FileSystemProviderRegistry::default();
    filesystems
        .register(
            "mem",
            Arc::new(GatedFileSystemProvider {
                inner: provider,
                read_release: Mutex::new(None),
                replace_release: Mutex::new(None),
                written_release: Mutex::new(Some(gated_written)),
            }),
        )
        .unwrap();
    cx.set_global(ApplicationFileSystems(Arc::new(filesystems)));
    let model = cx.new(|_| Buffer::new(BufferModel::from_text(TEXT)));
    let document = documents.update(cx, |documents, cx| {
        documents.create_persisted("notes.txt", model.clone(), uri, 0, opened.version, cx)
    });
    let _window = headless_window(document, model.clone(), cx);
    let identity = cx.read(|cx| documents.read(cx).get(document).unwrap().identity());
    model.update(cx, |model, _| model.replace(0..0, "saved ").unwrap());

    cx.update(|cx| crate::app::autosave::save_automatically(identity, cx));
    settle(cx);
    // Typing goes on while the file holds the save's write.
    model.update(cx, |model, _| model.replace(0..0, "typing ").unwrap());
    cx.update(document_watch::recheck_all);
    settle(cx);
    let external = |cx: &mut TestAppContext| {
        cx.read(|cx| {
            documents
                .read(cx)
                .get(document)
                .unwrap()
                .external_change()
                .cloned()
        })
    };
    assert_eq!(external(cx), None);
    written_release.send(()).unwrap();
    settle(cx);

    assert_eq!(external(cx), None);
    assert!(cx.read(|cx| documents.read(cx).get(document).unwrap().is_dirty(cx)));
    assert_eq!(
        model.read_with(cx, |model, _| model.text()),
        format!("typing saved {TEXT}")
    );
}

#[gpui::test]
async fn turning_watch_documents_off_releases_watches_and_on_rechecks(cx: &mut TestAppContext) {
    let f = fixture(cx).await;
    assert_eq!(f.provider.watch_count(), 1);

    cx.update(|cx| set_boolean(FILES_WATCH_DOCUMENTS, false, cx));
    settle(cx);
    assert_eq!(f.provider.watch_count(), 0);
    f.provider.seed_file(f.uri.clone(), "changed\n").unwrap();
    cx.update(document_watch::recheck_all);
    settle(cx);
    assert_eq!(f.text(cx), TEXT);

    cx.update(|cx| set_boolean(FILES_WATCH_DOCUMENTS, true, cx));
    settle(cx);
    assert_eq!(f.provider.watch_count(), 1);
    assert_eq!(f.text(cx), "changed\n");
}

fn edit_locally(f: &Fixture, cx: &mut TestAppContext) {
    f.model
        .update(cx, |model, _| model.replace(0..0, "local ").unwrap());
}

fn external_change(f: &Fixture, cx: &mut TestAppContext) -> Option<ExternalChange> {
    cx.read(|cx| {
        f.documents
            .read(cx)
            .get(f.document)
            .unwrap()
            .external_change()
            .cloned()
    })
}

fn wait_for_prompt(cx: &mut TestAppContext) {
    wait_until(cx, |cx| cx.has_pending_prompt());
}

#[gpui::test]
async fn a_dirty_document_is_marked_and_asks_once_and_keep_leaves_the_text(
    cx: &mut TestAppContext,
) {
    let f = fixture(cx).await;
    edit_locally(&f, cx);

    f.provider.seed_file(f.uri.clone(), "external\n").unwrap();
    wait_for_prompt(cx);
    assert!(matches!(
        external_change(&f, cx),
        Some(ExternalChange::Changed { .. })
    ));
    cx.simulate_prompt_answer("Keep");
    settle(cx);
    assert_eq!(f.text(cx), format!("local {TEXT}"));

    // The kept version is not asked about again, and the next save reaches
    // the conflict prompt.
    cx.update(document_watch::recheck_all);
    settle(cx);
    assert!(!cx.has_pending_prompt());
    let execution = dispatch_product_command(&f.window, f.native_window, SAVE_COMMAND, cx);
    wait_for_prompt(cx);
    cx.simulate_prompt_answer("Cancel");
    assert_eq!(
        execution.completion.await.unwrap(),
        CommandOutcome::Cancelled
    );
}

#[gpui::test]
async fn reload_from_the_prompt_discards_changes_and_undo_restores_them(cx: &mut TestAppContext) {
    let f = fixture(cx).await;
    edit_locally(&f, cx);

    f.provider.seed_file(f.uri.clone(), "external\n").unwrap();
    wait_for_prompt(cx);
    cx.simulate_prompt_answer("Reload");
    wait_for_api_condition(cx, |cx| f.model.read(cx).text() == "external\n");

    assert!(!f.dirty(cx));
    assert_eq!(external_change(&f, cx), None);
    f.model.update(cx, |model, _| model.undo().unwrap());
    assert_eq!(f.text(cx), format!("local {TEXT}"));
}

#[gpui::test]
async fn the_prompt_waits_for_the_document_to_be_focused(cx: &mut TestAppContext) {
    let f = fixture(cx).await;
    disable_focus_autosave(cx);
    edit_locally(&f, cx);
    let other_model = cx.new(|_| Buffer::new(BufferModel::from_text("other")));
    let other = f.documents.update(cx, |documents, cx| {
        documents.create_untitled("Other", other_model.clone(), cx)
    });
    let pane = f.window.read_with(cx, |window, cx| {
        window.workbench.read(cx).focused_pane_id().unwrap()
    });
    let show = |document, model: &Entity<Buffer>, cx: &mut TestAppContext| {
        f.window.update(cx, |window, cx| {
            window.workbench.update(cx, |workbench, cx| {
                workbench
                    .open_tab_for_document(pane, document, model.clone(), cx)
                    .unwrap();
            });
            cx.notify();
        });
        settle(cx);
    };
    show(other, &other_model, cx);

    f.provider.seed_file(f.uri.clone(), "external\n").unwrap();
    wait_until(cx, |cx| external_change(&f, cx).is_some());
    assert!(!cx.has_pending_prompt());

    show(f.document, &f.model, cx);
    assert!(cx.has_pending_prompt());
}

#[gpui::test]
async fn a_deleted_file_keeps_the_document_dirty_and_saving_recreates_it(cx: &mut TestAppContext) {
    let f = fixture(cx).await;
    f.provider.remove(f.uri.clone()).unwrap();
    wait_until(cx, |cx| {
        external_change(&f, cx) == Some(ExternalChange::Deleted)
    });

    assert_eq!(f.text(cx), TEXT);
    assert!(f.dirty(cx));
    let execution = dispatch_product_command(&f.window, f.native_window, SAVE_COMMAND, cx);
    assert_eq!(
        execution.completion.await.unwrap(),
        CommandOutcome::Completed
    );
    assert_eq!(
        f.provider.read(f.uri.clone()).await.unwrap().bytes,
        TEXT.as_bytes()
    );
    assert!(!f.dirty(cx));
    assert_eq!(external_change(&f, cx), None);
}

#[gpui::test]
async fn with_auto_reload_off_a_clean_document_is_marked_and_asks(cx: &mut TestAppContext) {
    let f = fixture(cx).await;
    cx.update(|cx| set_boolean(crate::app::settings::FILES_AUTO_RELOAD, false, cx));

    f.provider.seed_file(f.uri.clone(), "external\n").unwrap();
    wait_for_prompt(cx);

    assert_eq!(f.text(cx), TEXT);
    assert!(matches!(
        external_change(&f, cx),
        Some(ExternalChange::Changed { .. })
    ));
}

#[gpui::test]
async fn a_followed_rename_moves_the_documents_watch_with_it(cx: &mut TestAppContext) {
    let f = fixture(cx).await;
    let moved = ResourceUri::parse("mem://product/docs/renamed.txt").unwrap();
    let (from, to) = knot_model::files::rename(
        cx.read(|cx| cx.global::<ApplicationFileSystems>().0.clone()),
        &f.uri.to_string(),
        &moved.to_string(),
    )
    .await
    .unwrap();
    cx.update(|cx| super::super::operations::follow_rename(&from, &to, cx));
    settle(cx);
    assert_eq!(f.provider.watch_count(), 1);

    let changed = format!("external\n{TEXT}");
    f.provider.seed_file(moved, changed.as_str()).unwrap();
    wait_for_api_condition(cx, |cx| f.model.read(cx).text() == changed);
    assert!(!f.dirty(cx));
}

const PROBE: &[knot_bundled::BundledSource] = &[knot_bundled::BundledSource {
    manifest: r#"{ "name": "@knot/probe", "apiVersion": 1, "version": "1.0.0", "main": "dist/main.js" }"#,
    data: &[],
    assets: &[],
    sources: &[(
        "dist/main.js",
        r#"import { commands, workbench } from "knot";
await commands.register("diff.compareWithSaved", async () => { await workbench.writeClipboardText("compared"); });"#,
    )],
}];

/// Loads a package that registers `diff.compareWithSaved` and records a call
/// in the clipboard, keeping its resources alive for the test.
fn load_probe(cx: &mut TestAppContext) -> (tempfile::TempDir, tempfile::TempDir) {
    let extensions = tempfile::tempdir().unwrap();
    let storage = tempfile::tempdir().unwrap();
    let host = cx.update(crate::app::extensions::host::install);
    host.update(cx, |host, cx| {
        host.set_test_storage_root(storage.path().to_owned(), cx);
        host.set_bundled_packages(PROBE);
        host.start_installed_extensions(extensions.path().to_owned(), cx);
    });
    wait_for_extension_report(&host, cx);
    (extensions, storage)
}

fn compared(cx: &mut TestAppContext) -> bool {
    cx.read(|cx| {
        cx.read_from_clipboard()
            .and_then(|item| item.text())
            .is_some_and(|text| text == "compared")
    })
}

#[gpui::test]
async fn without_the_command_the_prompt_keeps_reload_and_keep(cx: &mut TestAppContext) {
    let f = fixture(cx).await;
    edit_locally(&f, cx);
    f.provider.seed_file(f.uri.clone(), "external\n").unwrap();
    wait_for_prompt(cx);
    // The prompt offers only Reload and Keep, and answering one that is not
    // shown is an error.
    cx.simulate_prompt_answer("Keep");
    settle(cx);
    assert_eq!(f.text(cx), format!("local {TEXT}"));
    assert!(!compared(cx));
}

#[gpui::test]
async fn show_difference_runs_the_command_and_the_prompt_returns_with_the_tab(
    cx: &mut TestAppContext,
) {
    let f = fixture(cx).await;
    let _probe = load_probe(cx);
    edit_locally(&f, cx);
    f.provider.seed_file(f.uri.clone(), "external\n").unwrap();
    wait_for_prompt(cx);
    cx.simulate_prompt_answer("Show Difference");
    wait_until(cx, compared);
    assert_eq!(f.text(cx), format!("local {TEXT}"));
    assert!(!cx.has_pending_prompt());

    // Focusing the document again asks again.
    f.window
        .update(cx, |window, cx| window.prompt_external_change(cx));
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("Reload");
    wait_for_api_condition(cx, |cx| f.model.read(cx).text() == "external\n");
}

#[gpui::test]
async fn keep_still_keeps_after_show_difference(cx: &mut TestAppContext) {
    let f = fixture(cx).await;
    let _probe = load_probe(cx);
    edit_locally(&f, cx);
    f.provider.seed_file(f.uri.clone(), "external\n").unwrap();
    wait_for_prompt(cx);
    cx.simulate_prompt_answer("Show Difference");
    wait_until(cx, compared);
    f.window
        .update(cx, |window, cx| window.prompt_external_change(cx));
    cx.simulate_prompt_answer("Keep");
    settle(cx);
    assert_eq!(f.text(cx), format!("local {TEXT}"));
    f.window
        .update(cx, |window, cx| window.prompt_external_change(cx));
    assert!(!cx.has_pending_prompt());
}

#[gpui::test]
async fn show_difference_in_a_save_conflict_cancels_the_save(cx: &mut TestAppContext) {
    let f = fixture(cx).await;
    let _probe = load_probe(cx);
    edit_locally(&f, cx);
    cx.update(|cx| set_boolean(FILES_WATCH_DOCUMENTS, false, cx));
    f.provider.seed_file(f.uri.clone(), "external\n").unwrap();
    let execution = dispatch_product_command(&f.window, f.native_window, SAVE_COMMAND, cx);
    wait_for_prompt(cx);
    cx.simulate_prompt_answer("Show Difference");
    assert_eq!(
        execution.completion.await.unwrap(),
        CommandOutcome::Cancelled
    );
    wait_until(cx, compared);
    assert_eq!(f.text(cx), format!("local {TEXT}"));
}
