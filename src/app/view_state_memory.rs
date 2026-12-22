//! The view state remembered per file, under `workbench.restoreViewState`.
//!
//! One keyed table in the application state database, pruned to the most
//! recently used files, so states survive restarts. Without the global,
//! nothing is remembered.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gpui::{App, Entity, Global};

use knot_model::{editor::EditorViewState, state_database::KeyedStore};

use super::{
    documents::ApplicationDocuments,
    editor::EditorView,
    model::Buffer,
    record_store::StateDatabase,
    settings::{self, SettingsScope},
};

const VERSION: u32 = 1;
/// How many files keep a remembered view state.
const CAPACITY: usize = 1000;
const WRITE_DEBOUNCE: Duration = Duration::from_millis(500);

pub(crate) struct ApplicationViewStateMemory {
    store: KeyedStore<EditorViewState>,
    database: StateDatabase,
}

impl Global for ApplicationViewStateMemory {}

impl ApplicationViewStateMemory {
    pub(crate) fn open(database: &StateDatabase) -> Self {
        Self {
            store: database.keyed("view_state", VERSION, WRITE_DEBOUNCE),
            database: database.clone(),
        }
    }
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as i64)
}

/// The state remembered for the file at `uri`; `None` when nothing is
/// remembered or there is no memory.
pub(crate) fn recall(uri: &str, cx: &App) -> Option<EditorViewState> {
    let state = cx.try_global::<ApplicationViewStateMemory>()?;
    let recalled = state.store.get(uri)?;
    state.database.schedule(state.store.touch(uri, now()));
    Some(recalled)
}

/// Remember the state a file's editor closed with.
pub(crate) fn remember(uri: &str, view: EditorViewState, cx: &App) {
    let Some(state) = cx.try_global::<ApplicationViewStateMemory>() else {
        return;
    };
    state
        .database
        .schedule(state.store.put(uri, view, now(), CAPACITY));
}

/// The key of the file `model` holds, when it has one and its
/// `workbench.restoreViewState` is on.
fn file_key(model: &Entity<Buffer>, cx: &App) -> Option<String> {
    let buffer = model.read(cx);
    let identity = buffer.document()?;
    let documents = cx.try_global::<ApplicationDocuments>()?.0.read(cx);
    let uri = documents.document_by_identity(identity)?.resource_uri()?;
    let scope = SettingsScope {
        language: Some(super::languages::effective_language(buffer)),
        view: None,
        document: Some(identity.to_string()),
        path: Some(uri.decoded_path()),
        resource: Some(uri.clone()),
    };
    settings::workbench_restore_view_state(&scope, cx).then(|| uri.to_string())
}

/// Remember the state of an editor of a file as it goes away.
pub(crate) fn record(editor: &Entity<EditorView>, cx: &App) {
    let view = editor.read(cx);
    if let Some(key) = file_key(view.model(), cx) {
        remember(&key, view.editor().read(cx).view_state(cx), cx);
    }
}

/// Put a new editor of a file where the last editor of it left off.
pub(crate) fn apply(editor: &Entity<EditorView>, cx: &mut App) {
    let view = editor.read(cx);
    let Some(state) = file_key(view.model(), cx).and_then(|key| recall(&key, cx)) else {
        return;
    };
    view.editor()
        .clone()
        .update(cx, |editor, cx| editor.restore_view_state(state, cx));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui::test]
    async fn states_survive_reopen(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.sqlite3");
        let database = StateDatabase::open(path.clone(), cx.background_executor.clone());
        let view = EditorViewState {
            caret: 7,
            anchor: 7,
            ..Default::default()
        };
        cx.update(|cx| {
            cx.set_global(ApplicationViewStateMemory::open(&database));
            assert_eq!(recall("file:///a", cx), None);
            remember("file:///a", view.clone(), cx);
            assert_eq!(recall("file:///a", cx), Some(view.clone()));
        });
        database.flush().await.unwrap();
        drop(database);

        let reopened = StateDatabase::open(path, cx.background_executor.clone());
        cx.update(|cx| {
            cx.set_global(ApplicationViewStateMemory::open(&reopened));
            assert_eq!(recall("file:///a", cx), Some(view));
        });
    }
}
