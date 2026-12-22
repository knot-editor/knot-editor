//! Automatic saves: the per-document idle delay and the save itself.
//!
//! An automatic save writes the buffer as it is, with no cleanup, prompts, or
//! notices. It skips documents that have no file, are read-only, or changed on
//! disk, and a failed write goes to the log only, so the document stays dirty
//! for the next trigger to retry.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

use gpui::{App, Global};

use super::documents::{ApplicationDocuments, DocumentDirty};
use super::settings::{self, SettingsScope};

#[derive(Default)]
struct State {
    /// The latest delay timer of each document; an older timer does nothing.
    timers: HashMap<uuid::Uuid, u64>,
    next_timer: u64,
    in_flight: HashSet<uuid::Uuid>,
}

#[derive(Clone, Default)]
struct ApplicationAutosave(Rc<RefCell<State>>);

impl Global for ApplicationAutosave {}

/// Drop what a removed document holds.
pub(crate) fn forget_document(identity: uuid::Uuid, cx: &mut App) {
    let state = cx.default_global::<ApplicationAutosave>().0.clone();
    let mut state = state.borrow_mut();
    state.timers.remove(&identity);
    state.in_flight.remove(&identity);
}

/// Restart the idle delay of a document on each of its commits.
pub(crate) fn document_committed(identity: uuid::Uuid, cx: &mut App) {
    let state = cx.default_global::<ApplicationAutosave>().0.clone();
    let Some(delay) = after_delay(identity, cx) else {
        state.borrow_mut().timers.remove(&identity);
        return;
    };
    let token = {
        let mut state = state.borrow_mut();
        state.next_timer += 1;
        let token = state.next_timer;
        state.timers.insert(identity, token);
        token
    };
    cx.spawn(async move |cx| {
        cx.background_executor().timer(delay).await;
        cx.update(|cx| {
            let current = cx
                .global::<ApplicationAutosave>()
                .0
                .borrow()
                .timers
                .get(&identity)
                == Some(&token);
            if current {
                save_automatically(identity, cx);
            }
        });
    })
    .detach();
}

/// The settings scope of a document.
fn document_scope(identity: uuid::Uuid, cx: &App) -> Option<SettingsScope> {
    let documents = cx.try_global::<ApplicationDocuments>()?.0.clone();
    let documents = documents.read(cx);
    let document = documents.document_by_identity(identity)?;
    Some(SettingsScope {
        language: Some(super::languages::effective_language(
            document.model().read(cx),
        )),
        view: None,
        document: Some(identity.to_string()),
        path: settings::document_path(identity, cx),
        resource: document.resource_uri().cloned(),
    })
}

/// The idle delay that applies to a document; `None` when it is off.
fn after_delay(identity: uuid::Uuid, cx: &App) -> Option<Duration> {
    let scope = document_scope(identity, cx)?;
    let millis = settings::files_auto_save_after_delay(&scope, cx);
    (millis > 0).then(|| Duration::from_millis(millis as u64))
}

/// Save a document whose editor lost Knot-side focus, if its setting is on.
pub(crate) fn focus_lost(identity: uuid::Uuid, cx: &mut App) {
    let on = document_scope(identity, cx)
        .is_some_and(|scope| settings::files_auto_save_on_focus_change(&scope, cx));
    if on {
        save_automatically(identity, cx);
    }
}

/// Save every unsaved document whose setting is on, as a window stops being
/// active.
pub(crate) fn window_deactivated(cx: &mut App) {
    let Some(documents) = cx.try_global::<ApplicationDocuments>().map(|g| g.0.clone()) else {
        return;
    };
    let dirty: Vec<uuid::Uuid> = documents
        .read(cx)
        .documents()
        .filter(|document| document.is_dirty(cx))
        .map(|document| document.identity())
        .collect();
    for identity in dirty {
        let on = document_scope(identity, cx)
            .is_some_and(|scope| settings::files_auto_save_on_window_change(&scope, cx));
        if on {
            save_automatically(identity, cx);
        }
    }
}

/// Save a document as it is, unless it is clean, skipped, or already being
/// saved automatically. Failures are logged.
pub(crate) fn save_automatically(identity: uuid::Uuid, cx: &mut App) {
    let state = cx.default_global::<ApplicationAutosave>().0.clone();
    {
        let Some(documents) = cx.try_global::<ApplicationDocuments>().map(|g| g.0.clone()) else {
            return;
        };
        let documents = documents.read(cx);
        let Some(document) = documents.document_by_identity(identity) else {
            return;
        };
        let editable = document.model().read(cx).is_editable();
        if document.skips_automatic_save(editable)
            || !document.is_dirty(cx)
            || state.borrow().in_flight.contains(&identity)
        {
            return;
        }
    }
    state.borrow_mut().in_flight.insert(identity);
    let finished = state.clone();
    let id = identity.to_string();
    let result = super::product::operations::save_document(
        &id,
        None,
        move |result, _| {
            finished.borrow_mut().in_flight.remove(&identity);
            if let Err(error) = result {
                tracing::warn!(target: "knot::autosave", "automatic save failed: {error:?}");
            }
        },
        cx,
    );
    if let Err(error) = result {
        state.borrow_mut().in_flight.remove(&identity);
        tracing::warn!(target: "knot::autosave", "automatic save failed: {error:?}");
    }
}
