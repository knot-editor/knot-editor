//! The view state remembered per file, under `workbench.restoreViewState`.
//!
//! The model's [`ViewStateMemory`] is one keyed table in the application
//! state database, so states survive restarts. Without the global, nothing
//! is remembered.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gpui::{App, Global};

use knot_model::{editor::EditorViewState, view_state_memory::ViewStateMemory};

use super::record_store::StateDatabase;

const VERSION: u32 = 1;
const WRITE_DEBOUNCE: Duration = Duration::from_millis(500);

pub(crate) struct ApplicationViewStateMemory {
    memory: ViewStateMemory,
    database: StateDatabase,
}

impl Global for ApplicationViewStateMemory {}

impl ApplicationViewStateMemory {
    pub(crate) fn open(database: &StateDatabase) -> Self {
        Self {
            memory: ViewStateMemory::new(database.keyed("view_state", VERSION, WRITE_DEBOUNCE)),
            database: database.clone(),
        }
    }
}

#[allow(dead_code)]
fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as i64)
}

/// The state remembered for the file at `uri`; `None` when nothing is
/// remembered or there is no memory.
#[allow(dead_code)]
pub(crate) fn recall(uri: &str, cx: &App) -> Option<EditorViewState> {
    let state = cx.try_global::<ApplicationViewStateMemory>()?;
    let (recalled, write) = state.memory.recall(uri, now());
    state.database.schedule(write);
    recalled
}

/// Remember the state a file's editor closed with.
#[allow(dead_code)]
pub(crate) fn remember(uri: &str, view: EditorViewState, cx: &App) {
    let Some(state) = cx.try_global::<ApplicationViewStateMemory>() else {
        return;
    };
    state
        .database
        .schedule(state.memory.remember(uri, view, now()));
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
