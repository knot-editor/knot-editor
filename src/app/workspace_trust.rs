//! The application's folder trust decisions: one versioned record in the
//! application state database, so a decision survives restarts, and the
//! prompts outstanding for undecided folders.

use std::collections::HashMap;
use std::time::Duration;

use futures::future::{LocalBoxFuture, Shared};

use gpui::{App, Global};
use knot_model::resource::ResourceUri;
use knot_model::workspace_trust::{TrustDecision, WorkspaceTrust};

use crate::app::record_store::{RecordStore, StateDatabase};

const VERSION: u32 = 1;
const WRITE_DEBOUNCE: Duration = Duration::from_millis(300);

/// The decision a trust prompt ends with; none when it was dismissed with
/// its window.
pub(crate) type PendingTrust = Shared<LocalBoxFuture<'static, Option<TrustDecision>>>;

/// The decisions, the record they persist to when the application has a
/// state database, and the outstanding prompt of each undecided folder.
#[derive(Default)]
pub(crate) struct ApplicationWorkspaceTrust {
    trust: WorkspaceTrust,
    record: Option<RecordStore<WorkspaceTrust>>,
    pending: HashMap<String, PendingTrust>,
}

impl Global for ApplicationWorkspaceTrust {}

impl ApplicationWorkspaceTrust {
    /// Load the persisted decisions; a missing or unreadable record means no
    /// decisions.
    pub(crate) fn open(database: &StateDatabase) -> Self {
        let record = database.record("workspace_trust", VERSION, WRITE_DEBOUNCE);
        Self {
            trust: record.current().unwrap_or_default(),
            record: Some(record),
            pending: HashMap::new(),
        }
    }
}

/// The prompt outstanding for `folder`, if one is.
pub(crate) fn pending(folder: &ResourceUri, cx: &App) -> Option<PendingTrust> {
    cx.try_global::<ApplicationWorkspaceTrust>()?
        .pending
        .get(&knot_model::workspace_trust::folder_key(folder))
        .cloned()
}

/// Make `prompt` the outstanding prompt for `folder`.
pub(crate) fn set_pending(folder: &ResourceUri, prompt: PendingTrust, cx: &mut App) {
    cx.default_global::<ApplicationWorkspaceTrust>()
        .pending
        .insert(knot_model::workspace_trust::folder_key(folder), prompt);
}

/// End the outstanding prompt for `folder`.
pub(crate) fn clear_pending(folder: &ResourceUri, cx: &mut App) {
    cx.default_global::<ApplicationWorkspaceTrust>()
        .pending
        .remove(&knot_model::workspace_trust::folder_key(folder));
}

/// The stored decisions, in folder URI order.
pub(crate) fn decisions(cx: &App) -> Vec<(ResourceUri, TrustDecision)> {
    cx.try_global::<ApplicationWorkspaceTrust>()
        .map(|state| {
            state
                .trust
                .decisions()
                .filter_map(|(folder, decision)| Some((ResourceUri::parse(folder).ok()?, decision)))
                .collect()
        })
        .unwrap_or_default()
}

/// Every stored decision.
pub(crate) fn trust(cx: &App) -> WorkspaceTrust {
    cx.try_global::<ApplicationWorkspaceTrust>()
        .map(|state| state.trust.clone())
        .unwrap_or_default()
}

pub(crate) fn decision_for(folder: &ResourceUri, cx: &App) -> Option<TrustDecision> {
    cx.try_global::<ApplicationWorkspaceTrust>()?
        .trust
        .decision_for(folder)
}

pub(crate) fn is_trusted(folder: &ResourceUri, cx: &App) -> bool {
    decision_for(folder, cx) == Some(TrustDecision::Trusted)
}

/// Record `decision` on `folder`, schedule its write, and report the change.
pub(crate) fn decide(folder: &ResourceUri, decision: TrustDecision, cx: &mut App) {
    update(cx, |trust| {
        trust.decide(folder, decision);
        true
    });
}

/// Drop the decision stored on `folder`; whether there was one.
pub(crate) fn forget(folder: &ResourceUri, cx: &mut App) -> bool {
    update(cx, |trust| trust.forget(folder))
}

fn update(cx: &mut App, change: impl FnOnce(&mut WorkspaceTrust) -> bool) -> bool {
    let state = cx.default_global::<ApplicationWorkspaceTrust>();
    let changed = change(&mut state.trust);
    if changed {
        if let Some(record) = &state.record {
            record.publish(state.trust.clone());
        }
        crate::app::extensions::host::trust_changed(cx);
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn uri(text: &str) -> ResourceUri {
        ResourceUri::parse(text).unwrap()
    }

    #[gpui::test]
    async fn decisions_survive_reopen(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.sqlite3");
        let database = StateDatabase::open(path.clone(), cx.background_executor.clone());
        cx.update(|cx| {
            cx.set_global(ApplicationWorkspaceTrust::open(&database));
            assert_eq!(decision_for(&uri("file:///a/b"), cx), None);
            decide(&uri("file:///a"), TrustDecision::Trusted, cx);
            decide(&uri("file:///a/b"), TrustDecision::Denied, cx);
            decide(&uri("file:///c"), TrustDecision::Trusted, cx);
            assert!(forget(&uri("file:///c"), cx));
            assert!(!forget(&uri("file:///c"), cx));
            assert!(is_trusted(&uri("file:///a/x"), cx));
            assert!(!is_trusted(&uri("file:///a/b/x"), cx));
        });
        database.flush().await.unwrap();
        drop(database);

        let reopened = StateDatabase::open(path, cx.background_executor.clone());
        let state = ApplicationWorkspaceTrust::open(&reopened);
        assert_eq!(
            state.trust.decision_for(&uri("file:///a/x")),
            Some(TrustDecision::Trusted)
        );
        assert_eq!(
            state.trust.decision_for(&uri("file:///a/b")),
            Some(TrustDecision::Denied)
        );
        assert_eq!(state.trust.decision_for(&uri("file:///c")), None);
    }
}
