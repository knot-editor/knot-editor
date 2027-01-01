//! Controls through which tests drive and observe the window record.

use super::*;

impl ApplicationWindowRecord {
    pub(crate) fn publish_for_test(&self, record: WindowRecord) {
        self.store.publish(record);
    }
}

/// Stop recording as a crash would, without capturing the windows.
pub(crate) fn stop_for_test(cx: &App) {
    if let Some(state) = cx.try_global::<ApplicationWindowRecord>() {
        state.recording.set(Recording::Stopped);
    }
}

pub(crate) fn current(cx: &App) -> Option<WindowRecord> {
    cx.try_global::<ApplicationWindowRecord>()
        .and_then(|state| state.store.current())
}

pub(crate) fn flush(cx: &App) -> Task<Result<(), String>> {
    cx.global::<ApplicationWindowRecord>().store.flush()
}
