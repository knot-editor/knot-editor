//! Automatic saves after the idle delay.
use super::*;
use crate::app::documents::DocumentDirty;
use crate::app::settings::{
    ApplicationSettings, FILES_AUTO_SAVE_AFTER_DELAY, FILES_WATCH_DOCUMENTS, SettingsScope,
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
