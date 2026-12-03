//! Automatic saves after the idle delay.
use super::*;
use crate::app::documents::DocumentDirty;
use crate::app::product::Focus;
use crate::app::settings::{
    ApplicationSettings, FILES_AUTO_SAVE_AFTER_DELAY, FILES_AUTO_SAVE_ON_FOCUS_CHANGE,
    FILES_AUTO_SAVE_ON_WINDOW_CHANGE, FILES_WATCH_DOCUMENTS, SettingsScope,
};
use crate::test_support::advance;
use std::time::Duration;

const DELAY: u64 = 15_000;

struct Fixture {
    documents: Entity<DocumentCollection>,
    document: super::super::DocumentId,
    model: Entity<Buffer>,
    provider: Arc<MemoryFileSystemProvider>,
    uri: ResourceUri,
}

fn fixture(cx: &mut TestAppContext, model: BufferModel) -> Fixture {
    let documents = install_globals(cx);
    cx.set_global(ApplicationSettings::default());
    let (filesystems, provider) = memory_filesystems_with_provider();
    cx.set_global(ApplicationFileSystems(filesystems));
    let uri = ResourceUri::parse("mem://product/notes.txt").unwrap();
    provider.seed_file(uri.clone(), "one\n").unwrap();
    let opened = pollster::block_on(provider.read(uri.clone())).unwrap();
    let model = cx.new(|_| Buffer::new(model));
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
    Fixture {
        documents,
        document,
        model,
        provider,
        uri,
    }
}

impl Fixture {
    fn edit(&self, text: &str, cx: &mut TestAppContext) {
        self.model.update(cx, |model, cx| {
            let end = model.text().len();
            model.replace(end..end, text).unwrap();
            cx.notify();
        });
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

    fn file(&self) -> String {
        let bytes = pollster::block_on(self.provider.read(self.uri.clone()))
            .unwrap()
            .bytes;
        String::from_utf8(bytes).unwrap()
    }
}

fn set(key: &str, value: serde_json::Value, cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.global_mut::<ApplicationSettings>()
            .0
            .set(key, value, SettingsScope::default())
            .unwrap()
    });
}

#[gpui::test]
fn an_idle_dirty_document_saves_after_the_delay_without_cleanup(cx: &mut TestAppContext) {
    let f = fixture(cx, BufferModel::from_text("one\n"));
    f.edit("two  ", cx);
    advance(cx, Duration::from_millis(DELAY - 1));
    assert!(f.dirty(cx));
    advance(cx, Duration::from_millis(1));
    assert!(!f.dirty(cx));
    assert_eq!(f.file(), "one\ntwo  ");
}

#[gpui::test]
fn an_edit_restarts_the_delay(cx: &mut TestAppContext) {
    let f = fixture(cx, BufferModel::from_text("one\n"));
    f.edit("a", cx);
    advance(cx, Duration::from_millis(DELAY - 1));
    f.edit("b", cx);
    advance(cx, Duration::from_millis(DELAY - 1));
    assert!(f.dirty(cx));
    advance(cx, Duration::from_millis(1));
    assert!(!f.dirty(cx));
    assert_eq!(f.file(), "one\nab");
}

#[gpui::test]
fn a_zero_delay_disables_the_trigger(cx: &mut TestAppContext) {
    let f = fixture(cx, BufferModel::from_text("one\n"));
    set(FILES_AUTO_SAVE_AFTER_DELAY, 0.into(), cx);
    f.edit("a", cx);
    advance(cx, Duration::from_millis(DELAY * 4));
    assert!(f.dirty(cx));
    assert_eq!(f.file(), "one\n");
}

#[gpui::test]
fn a_read_only_document_stays_dirty(cx: &mut TestAppContext) {
    let f = fixture(cx, BufferModel::from_read_only_text("one\n"));
    f.model.update(cx, |model, cx| {
        assert!(model.replace_generated_text("changed\n"));
        cx.notify();
    });
    advance(cx, Duration::from_millis(DELAY));
    assert_eq!(f.file(), "one\n");
}

#[gpui::test]
fn an_untitled_document_is_left_alone(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    cx.set_global(ApplicationSettings::default());
    let (filesystems, _provider) = memory_filesystems_with_provider();
    cx.set_global(ApplicationFileSystems(filesystems));
    let model = cx.new(|_| Buffer::new(BufferModel::from_text("")));
    let document = documents.update(cx, |documents, cx| {
        documents.create_untitled("Untitled", model.clone(), cx)
    });
    model.update(cx, |model, cx| {
        model.replace(0..0, "text").unwrap();
        cx.notify();
    });
    advance(cx, Duration::from_millis(DELAY));
    assert!(cx.read(|cx| documents.read(cx).get(document).unwrap().is_dirty(cx)));
    assert!(notices(cx).is_empty());
}

#[gpui::test]
fn a_document_changed_on_disk_stays_dirty(cx: &mut TestAppContext) {
    let f = fixture(cx, BufferModel::from_text("one\n"));
    set(FILES_WATCH_DOCUMENTS, false.into(), cx);
    f.documents.update(cx, |documents, _| {
        assert!(documents.mark_deleted(f.document));
    });
    f.edit("a", cx);
    advance(cx, Duration::from_millis(DELAY));
    assert!(f.dirty(cx));
    assert!(notices(cx).is_empty());
}

#[gpui::test]
fn a_failed_write_leaves_the_document_dirty_without_a_notice(cx: &mut TestAppContext) {
    let f = fixture(cx, BufferModel::from_text("one\n"));
    set(FILES_WATCH_DOCUMENTS, false.into(), cx);
    f.provider.seed_file(f.uri.clone(), "elsewhere\n").unwrap();
    f.edit("a", cx);
    advance(cx, Duration::from_millis(DELAY));
    assert!(f.dirty(cx));
    assert_eq!(f.file(), "elsewhere\n");
    assert!(notices(cx).is_empty());
}

/// A second persisted document, opened as a tab beside the fixture's in a
/// headless window, which shows the fixture's document first.
struct Pair {
    f: Fixture,
    window: Entity<KnotWindow>,
    other: Fixture,
}

fn pair(cx: &mut TestAppContext) -> Pair {
    let f = fixture(cx, BufferModel::from_text("one\n"));
    set(FILES_AUTO_SAVE_AFTER_DELAY, 0.into(), cx);
    let uri = ResourceUri::parse("mem://product/other.txt").unwrap();
    f.provider.seed_file(uri.clone(), "two\n").unwrap();
    let opened = pollster::block_on(f.provider.read(uri.clone())).unwrap();
    let model = cx.new(|_| Buffer::new(BufferModel::from_text("two\n")));
    let document = f.documents.update(cx, |documents, cx| {
        documents.create_persisted(
            "other.txt",
            model.clone(),
            uri.clone(),
            0,
            opened.version,
            cx,
        )
    });
    let window =
        crate::app::product::driver::setup::headless_window(f.document, f.model.clone(), cx);
    let other = Fixture {
        documents: f.documents.clone(),
        document,
        model,
        provider: f.provider.clone(),
        uri,
    };
    Pair { f, window, other }
}

impl Pair {
    /// Show the other document in a new tab of the focused pane.
    fn open_other(&self, cx: &mut TestAppContext) {
        self.window.update(cx, |window, cx| {
            window.workbench.update(cx, |workbench, cx| {
                let pane = workbench.focused_pane_id().unwrap();
                workbench
                    .open_tab_for_document(pane, self.other.document, self.other.model.clone(), cx)
                    .unwrap();
            });
            cx.notify();
        });
        crate::test_support::settle(cx);
    }

    fn activate_first(&self, cx: &mut TestAppContext) {
        self.window.update(cx, |window, cx| {
            window.workbench.update(cx, |workbench, _| {
                let pane = workbench.focused_pane().unwrap();
                let (pane, tab) = (pane.id(), pane.tabs()[0].id());
                workbench.activate_tab(pane, tab);
            });
            cx.notify();
        });
        crate::test_support::settle(cx);
    }
}

#[gpui::test]
fn leaving_an_editor_for_another_tab_saves_its_document(cx: &mut TestAppContext) {
    let p = pair(cx);
    p.f.edit("a", cx);
    assert!(p.f.dirty(cx));
    p.open_other(cx);
    assert!(!p.f.dirty(cx));
    assert_eq!(p.f.file(), "one\na");
    p.other.edit("b", cx);
    p.activate_first(cx);
    assert_eq!(p.other.file(), "two\nb");
}

#[gpui::test]
fn the_focus_setting_off_keeps_the_document_dirty(cx: &mut TestAppContext) {
    let p = pair(cx);
    set(FILES_AUTO_SAVE_ON_FOCUS_CHANGE, false.into(), cx);
    p.f.edit("a", cx);
    p.open_other(cx);
    assert!(p.f.dirty(cx));
}

#[gpui::test]
fn an_overlay_is_not_a_focus_change(cx: &mut TestAppContext) {
    let p = pair(cx);
    p.f.edit("a", cx);
    p.window
        .update(cx, |window, cx| window.set_focus(Focus::Palette, cx));
    assert!(p.f.dirty(cx));
    p.window
        .update(cx, |window, cx| window.set_focus(Focus::Workbench, cx));
    assert!(p.f.dirty(cx));
}

#[gpui::test]
async fn leaving_an_editor_for_a_terminal_saves_its_document(cx: &mut TestAppContext) {
    let f = fixture(cx, BufferModel::from_text("one\n"));
    set(FILES_AUTO_SAVE_AFTER_DELAY, 0.into(), cx);
    let (window, native_window) =
        crate::app::product::driver::setup::product_window(f.document, f.model.clone(), cx);
    f.edit("a", cx);
    let command =
        dispatch_product_command(&window, native_window, NEW_TERMINAL_IN_CENTER_COMMAND, cx);
    assert_eq!(command.completion.await.unwrap(), CommandOutcome::Completed);
    crate::test_support::settle(cx);
    assert!(!f.dirty(cx));
    assert_eq!(f.file(), "one\na");
}

#[gpui::test]
fn a_window_deactivating_saves_every_dirty_document(cx: &mut TestAppContext) {
    let f = fixture(cx, BufferModel::from_text("one\n"));
    set(FILES_AUTO_SAVE_AFTER_DELAY, 0.into(), cx);
    let (window, native_window) =
        crate::app::product::driver::setup::product_window(f.document, f.model.clone(), cx);
    let _ = window;
    let mut visual = VisualTestContext::from_window(native_window, cx);
    visual.update(|window, _| window.activate_window());
    f.edit("a", &mut *cx);
    assert!(f.dirty(cx));
    visual.deactivate_window();
    assert!(!f.dirty(cx));
    assert_eq!(f.file(), "one\na");
}

#[gpui::test]
fn a_recovered_document_waits_for_an_explicit_save(cx: &mut TestAppContext) {
    let f = fixture(cx, BufferModel::from_text("one\n"));
    let uri = ResourceUri::parse("mem://product/recovered.txt").unwrap();
    f.provider.seed_file(uri.clone(), "one\n").unwrap();
    let opened = pollster::block_on(f.provider.read(uri.clone())).unwrap();
    let model =
        cx.new(|_| Buffer::new(BufferModel::from_recovered_text("one\n", "one\nrecovered")));
    let document = f.documents.update(cx, |documents, cx| {
        documents
            .create_recovered(
                "recovered.txt",
                model.clone(),
                DocumentState::Persisted {
                    uri: uri.clone(),
                    persisted_revision: 0,
                    version: opened.version,
                },
                None,
                cx,
            )
            .unwrap()
    });
    let recovered = Fixture {
        documents: f.documents.clone(),
        document,
        model,
        provider: f.provider.clone(),
        uri,
    };
    let identity = cx.read(|cx| f.documents.read(cx).get(document).unwrap().identity());
    // Neither a window change, a focus change, nor an idle edit saves it.
    cx.update(crate::app::autosave::window_deactivated);
    cx.update(|cx| crate::app::autosave::focus_lost(identity, cx));
    recovered.edit("!", cx);
    advance(cx, Duration::from_millis(DELAY));
    assert!(recovered.dirty(cx));
    assert_eq!(recovered.file(), "one\n");
    // Once saved explicitly, it saves automatically like any document.
    let id = identity.to_string();
    cx.update(|cx| {
        crate::app::product::operations::save_document(&id, None, |result, _| result.unwrap(), cx)
    })
    .unwrap();
    crate::test_support::settle(cx);
    assert_eq!(recovered.file(), "one\nrecovered!");
    recovered.edit("?", cx);
    advance(cx, Duration::from_millis(DELAY));
    assert!(!recovered.dirty(cx));
    assert_eq!(recovered.file(), "one\nrecovered!?");
}

#[gpui::test]
fn the_window_setting_off_keeps_documents_dirty(cx: &mut TestAppContext) {
    let f = fixture(cx, BufferModel::from_text("one\n"));
    set(FILES_AUTO_SAVE_AFTER_DELAY, 0.into(), cx);
    set(FILES_AUTO_SAVE_ON_WINDOW_CHANGE, false.into(), cx);
    f.edit("a", cx);
    cx.update(crate::app::autosave::window_deactivated);
    assert!(f.dirty(cx));
}
