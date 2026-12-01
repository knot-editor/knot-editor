//! The queries pickers reopen with, under `picker.restoreQuery`.
//!
//! The model's [`PickerQueries`] is one record in the application state
//! database, so the queries survive restarts. Without the global, nothing
//! is remembered.

use std::time::Duration;

use gpui::{App, Global};

use knot_model::picker_queries::PickerQueries;

use super::{
    record_store::{RecordStore, StateDatabase},
    settings,
};

const VERSION: u32 = 1;
const WRITE_DEBOUNCE: Duration = Duration::from_millis(500);

pub(crate) struct ApplicationPickerQueries {
    queries: PickerQueries,
    record: RecordStore<PickerQueries>,
}

impl Global for ApplicationPickerQueries {}

impl ApplicationPickerQueries {
    pub(crate) fn open(database: &StateDatabase) -> Self {
        let record = database.record("picker_queries", VERSION, WRITE_DEBOUNCE);
        Self {
            queries: record.current().unwrap_or_default(),
            record,
        }
    }
}

/// The query the picker titled `picker` reopens with in `workspace`; `None`
/// when the setting is off or nothing is remembered.
pub(crate) fn recall(workspace: &str, picker: &str, cx: &App) -> Option<String> {
    if !settings::boolean(settings::PICKER_RESTORE_QUERY, cx) {
        return None;
    }
    cx.try_global::<ApplicationPickerQueries>()?
        .queries
        .get(workspace, picker)
        .map(str::to_owned)
}

/// Remember the query a picker held when it settled.
pub(crate) fn remember(workspace: &str, picker: &str, query: &str, cx: &mut App) {
    if !settings::boolean(settings::PICKER_RESTORE_QUERY, cx)
        || !cx.has_global::<ApplicationPickerQueries>()
    {
        return;
    }
    let state = cx.global_mut::<ApplicationPickerQueries>();
    if state.queries.set(workspace, picker, query) {
        state.record.publish(state.queries.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui::test]
    async fn queries_survive_reopen(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.sqlite3");
        let database = StateDatabase::open(path.clone(), cx.background_executor.clone());
        cx.update(|cx| {
            cx.set_global(ApplicationPickerQueries::open(&database));
            assert_eq!(recall("w", "Go to File", cx), None);
            remember("w", "Go to File", "main", cx);
            assert_eq!(recall("w", "Go to File", cx).as_deref(), Some("main"));
            assert_eq!(recall("other", "Go to File", cx), None);
        });
        database.flush().await.unwrap();
        drop(database);

        let reopened = StateDatabase::open(path, cx.background_executor.clone());
        cx.update(|cx| {
            cx.set_global(ApplicationPickerQueries::open(&reopened));
            assert_eq!(recall("w", "Go to File", cx).as_deref(), Some("main"));
        });
    }
}
