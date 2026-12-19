//! Watching persisted documents' files, and reloading clean documents whose
//! file changed outside Knot.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use futures::StreamExt as _;
use gpui::{App, Entity, Global, Task};
use knot_model::{
    filesystem::{ResourceKind, ResourceVersion},
    open::{OpenResource, load_file_if_changed, load_resource_kind},
    reload::{FileCheck, check_file},
    resource::ResourceUri,
    watch::WatchSubscription,
};

use super::ApplicationFileSystems;
use crate::app::commands::keymaps::COMPARE_WITH_SAVED_COMMAND;
use crate::app::extensions::host::handlers::{AccessError, OpenError};
use crate::app::{
    application_observation,
    documents::{ApplicationDocuments, DocumentDirty as _, DocumentState},
    model::Buffer,
    settings::{self, ApplicationSettings},
};
use knot_model::workbench::DocumentId;

struct DocumentWatch {
    uri: ResourceUri,
    _subscription: WatchSubscription,
    _task: Task<()>,
}

/// The watches on persisted documents' parent directories, one per document.
#[derive(Default)]
struct DocumentWatches {
    watches: HashMap<DocumentId, DocumentWatch>,
    enabled: bool,
}

impl Global for DocumentWatches {}

/// The documents a save is writing, with how many saves write each. A read
/// of such a document's file may see the save's own write before the save
/// records its version, so rechecks leave the document alone until then.
#[derive(Clone, Default)]
struct DocumentWrites(Rc<RefCell<HashMap<DocumentId, usize>>>);

impl Global for DocumentWrites {}

/// Holds a document as being written by a save until dropped, after the save
/// recorded what it wrote.
pub(super) struct WriteGuard {
    writes: DocumentWrites,
    id: DocumentId,
}

impl Drop for WriteGuard {
    fn drop(&mut self) {
        let mut writes = self.writes.0.borrow_mut();
        if let Some(count) = writes.get_mut(&self.id) {
            *count -= 1;
            if *count == 0 {
                writes.remove(&self.id);
            }
        }
    }
}

/// Mark a document as being written by a save until the guard drops.
pub(super) fn begin_write(id: DocumentId, cx: &mut App) -> WriteGuard {
    let writes = cx.default_global::<DocumentWrites>().clone();
    *writes.0.borrow_mut().entry(id).or_default() += 1;
    WriteGuard { writes, id }
}

fn being_written(id: DocumentId, cx: &App) -> bool {
    cx.try_global::<DocumentWrites>()
        .is_some_and(|writes| writes.0.borrow().contains_key(&id))
}

/// Follow the application's documents and `files.watchDocuments`. Idempotent.
pub(super) fn install(cx: &mut App) {
    if cx.has_global::<DocumentWatches>() {
        return;
    }
    cx.set_global(DocumentWatches::default());
    let signal = application_observation::signal(cx);
    cx.observe(&signal, |_, cx| sync(cx)).detach();
    cx.observe_global::<ApplicationSettings>(|cx| {
        let enabled = settings::boolean(settings::FILES_WATCH_DOCUMENTS, cx);
        let was_enabled =
            std::mem::replace(&mut cx.global_mut::<DocumentWatches>().enabled, enabled);
        sync(cx);
        if enabled && !was_enabled {
            recheck_all(cx);
        }
    })
    .detach();
    cx.global_mut::<DocumentWatches>().enabled =
        settings::boolean(settings::FILES_WATCH_DOCUMENTS, cx);
    sync(cx);
}

/// The resource of each document associated with one, to be watched.
fn persisted_documents(cx: &App) -> Vec<(DocumentId, ResourceUri)> {
    let Some(documents) = cx.try_global::<ApplicationDocuments>() else {
        return Vec::new();
    };
    documents
        .0
        .read(cx)
        .documents()
        .filter_map(|document| match document.state() {
            DocumentState::Persisted { uri, .. } | DocumentState::Destination { uri } => {
                Some((document.id(), uri.clone()))
            }
            DocumentState::Untitled { .. } => None,
        })
        .collect()
}

/// Make the watches match the persisted documents: one on each document's
/// parent directory, none when the setting is off.
fn sync(cx: &mut App) {
    let wanted = if settings::boolean(settings::FILES_WATCH_DOCUMENTS, cx) {
        persisted_documents(cx)
    } else {
        Vec::new()
    };
    let Some(providers) = cx
        .try_global::<ApplicationFileSystems>()
        .map(|g| g.0.clone())
    else {
        return;
    };
    let registry = cx
        .default_global::<crate::app::file_watch::ApplicationFileWatches>()
        .0
        .clone();
    cx.global_mut::<DocumentWatches>()
        .watches
        .retain(|id, watch| {
            wanted
                .iter()
                .any(|(wanted_id, uri)| wanted_id == id && *uri == watch.uri)
        });
    for (id, uri) in wanted {
        if cx.global::<DocumentWatches>().watches.contains_key(&id) {
            continue;
        }
        let Some(parent) = uri.parent() else {
            continue;
        };
        let (sender, mut batches) = futures::channel::mpsc::unbounded();
        let Ok(mut subscription) = registry.watch(
            &providers,
            parent.clone(),
            false,
            std::sync::Arc::new(move |batch| {
                let _ = sender.unbounded_send(batch);
            }),
        ) else {
            continue;
        };
        let file = uri.clone();
        let live = subscription.live();
        let task = cx.spawn(async move |cx| {
            // The file may have changed between its read and the watch
            // starting.
            live.await;
            cx.update(|cx| recheck(id, cx));
            while let Some(batch) = batches.next().await {
                if batch
                    .iter()
                    .any(|changed| *changed == file || *changed == parent)
                {
                    cx.update(|cx| recheck(id, cx));
                }
            }
        });
        cx.global_mut::<DocumentWatches>().watches.insert(
            id,
            DocumentWatch {
                uri,
                _subscription: subscription,
                _task: task,
            },
        );
    }
}

/// Recheck every persisted document, as when the application becomes active.
pub(super) fn recheck_all(cx: &mut App) {
    if !settings::boolean(settings::FILES_WATCH_DOCUMENTS, cx) {
        return;
    }
    for (id, _) in persisted_documents(cx) {
        recheck(id, cx);
    }
}

/// What a recheck captured before it read the file, to revalidate after.
struct Snapshot {
    model: Entity<Buffer>,
    uri: ResourceUri,
    /// The recorded version; `None` for a document with no file yet.
    recorded: Option<ResourceVersion>,
    revision: u64,
    dirty: bool,
}

/// Read a document's file and reload, mark, or record what changed.
fn recheck(id: DocumentId, cx: &mut App) {
    if being_written(id, cx) {
        return;
    }
    let Some(snapshot) = snapshot(id, cx) else {
        return;
    };
    let Some(providers) = cx
        .try_global::<ApplicationFileSystems>()
        .map(|g| g.0.clone())
    else {
        return;
    };
    let uri = snapshot.uri.clone();
    cx.spawn(async move |cx| {
        // A file still at the recorded version is unchanged without reading it.
        let loaded = load_file_if_changed(providers, uri, snapshot.recorded.as_ref()).await;
        cx.update(|cx| match loaded {
            Ok(Some(OpenResource::File { text, version, .. })) => {
                apply(id, &snapshot, &text, version, cx)
            }
            Ok(Some(OpenResource::Missing(_))) => deleted(id, &snapshot, cx),
            _ => {}
        });
    })
    .detach();
}

fn snapshot(id: DocumentId, cx: &App) -> Option<Snapshot> {
    let documents = cx.try_global::<ApplicationDocuments>()?.0.read(cx);
    let document = documents.get(id)?;
    let (uri, recorded) = match document.state() {
        DocumentState::Persisted { uri, version, .. } => (uri, Some(version.clone())),
        DocumentState::Destination { uri } => (uri, None),
        DocumentState::Untitled { .. } => return None,
    };
    Some(Snapshot {
        model: document.model().clone(),
        uri: uri.clone(),
        recorded,
        revision: document.model().read(cx).revision(),
        dirty: document.is_dirty(cx),
    })
}

/// Whether the document is still the one the snapshot read about.
fn unchanged_since(id: DocumentId, snapshot: &Snapshot, cx: &App) -> bool {
    cx.global::<ApplicationDocuments>()
        .0
        .read(cx)
        .get(id)
        .is_some_and(|document| {
            document.model() == &snapshot.model
                && document.state().persisted_version() == snapshot.recorded.as_ref()
        })
}

/// The file is gone: the document keeps its text and becomes dirty.
fn deleted(id: DocumentId, snapshot: &Snapshot, cx: &mut App) {
    if snapshot.recorded.is_none() || !unchanged_since(id, snapshot, cx) {
        return;
    }
    let documents = cx.global::<ApplicationDocuments>().0.clone();
    if documents.update(cx, |documents, _| documents.mark_deleted(id)) {
        application_observation::changed(cx);
    }
}

/// Record, reload, or mark what the read found, unless the document moved on
/// or a save started writing it while it was read: edits that race the read
/// win, and a save records its own write.
fn apply(id: DocumentId, snapshot: &Snapshot, text: &str, version: ResourceVersion, cx: &mut App) {
    if being_written(id, cx) || !unchanged_since(id, snapshot, cx) {
        return;
    }
    let documents = cx.global::<ApplicationDocuments>().0.clone();
    let model = &snapshot.model;
    let racing = model.read(cx).revision() != snapshot.revision;
    // A document with unsaved changes, or no file yet, is never reloaded
    // unasked; the user decides once the document is focused.
    let check = match &snapshot.recorded {
        Some(recorded) if !snapshot.dirty => {
            if racing {
                return;
            }
            check_file(recorded, &version, text, &model.read(cx).text())
        }
        Some(recorded) if *recorded == version => return,
        _ => FileCheck::Changed,
    };
    if check == FileCheck::Unchanged {
        return;
    }
    let reload_now = !snapshot.dirty && settings::boolean(settings::FILES_AUTO_RELOAD, cx);
    if check == FileCheck::Changed && !reload_now {
        if documents.update(cx, |documents, _| documents.mark_changed(id, version)) {
            application_observation::changed(cx);
            prompt_windows(cx);
        }
        return;
    }
    let title = documents
        .read(cx)
        .get(id)
        .map(|document| document.title().to_owned())
        .unwrap_or_default();
    documents.update(cx, |documents, cx| {
        let Some(capture) = documents.begin_persistence(id, model) else {
            return;
        };
        let resource = (title, snapshot.uri.clone());
        if check == FileCheck::VersionOnly {
            documents.finish_persistence(
                id,
                model,
                &capture,
                resource,
                (version, snapshot.revision),
                cx,
            );
        } else {
            documents.finish_reload(id, model, &capture, text, resource, version, cx);
        }
    });
}

/// Replace the document's text with its file's, as a line diff that Undo
/// takes back. Edits made while the file is read win. `completion` learns
/// whether the text became the file's.
pub(crate) fn reload(
    id: DocumentId,
    completion: impl FnOnce(Result<(), OpenError>, &mut App) + 'static,
    cx: &mut App,
) {
    let Some(snapshot) = snapshot(id, cx) else {
        completion(Err(OpenError::ResourceNotFound), cx);
        return;
    };
    let Some(providers) = cx
        .try_global::<ApplicationFileSystems>()
        .map(|g| g.0.clone())
    else {
        completion(Err(OpenError::ProviderFailure), cx);
        return;
    };
    let uri = snapshot.uri.clone();
    cx.spawn(async move |cx| {
        let loaded = load_resource_kind(providers, uri, Some(ResourceKind::File)).await;
        cx.update(|cx| {
            let result = match loaded {
                Ok(OpenResource::File { text, version, .. }) => {
                    finish_reload(id, &snapshot, &text, version, cx)
                }
                Ok(_) => Err(OpenError::ResourceWrongKind),
                Err(error) => Err(super::operations::resource_error(error)),
            };
            completion(result, cx);
        });
    })
    .detach();
}

fn finish_reload(
    id: DocumentId,
    snapshot: &Snapshot,
    text: &str,
    version: ResourceVersion,
    cx: &mut App,
) -> Result<(), OpenError> {
    if !unchanged_since(id, snapshot, cx) || snapshot.model.read(cx).revision() != snapshot.revision
    {
        return Err(OpenError::Access(AccessError::Cancelled));
    }
    let documents = cx.global::<ApplicationDocuments>().0.clone();
    let title = documents
        .read(cx)
        .get(id)
        .map(|document| document.title().to_owned())
        .unwrap_or_default();
    let reloaded = documents.update(cx, |documents, cx| {
        let capture = documents.begin_persistence(id, &snapshot.model)?;
        Some(documents.finish_reload(
            id,
            &snapshot.model,
            &capture,
            text,
            (title, snapshot.uri.clone()),
            version,
            cx,
        ))
    });
    if reloaded == Some(true) {
        Ok(())
    } else {
        Err(OpenError::Access(AccessError::Cancelled))
    }
}

/// Ask each window whose focused document was marked changed on disk.
pub(super) fn prompt_windows(cx: &mut App) {
    let windows: Vec<_> = cx
        .global::<super::ApplicationWindows>()
        .0
        .borrow()
        .iter()
        .map(|open| open.window.clone())
        .collect();
    for window in windows {
        window
            .update(cx, |window, cx| window.prompt_external_change(cx))
            .ok();
    }
}

impl super::KnotWindow {
    /// Offer Reload or Keep for the focused document when its file changed
    /// outside Knot and it has not been asked about that version.
    pub(super) fn prompt_external_change(&mut self, cx: &mut gpui::Context<Self>) {
        use gpui::{AppContext as _, PromptLevel};

        let Some(native_window) = self.native_window else {
            return;
        };
        if !cx
            .update_window(native_window, |_, native_window, _| {
                native_window.is_window_active()
            })
            .unwrap_or(false)
        {
            return;
        }
        let Some(pane) = self.workbench.read(cx).focused_pane() else {
            return;
        };
        let (pane_id, tab_id) = (pane.id(), pane.active_tab_id());
        let crate::app::workbench::TabSurfaceId::Document(id) = pane.active_tab().surface_id()
        else {
            return;
        };
        if !Self::documents(cx).update(cx, |documents, _| documents.take_prompt(id)) {
            return;
        }
        let show_difference = self.show_difference_available(cx);
        let mut buttons = vec![gpui::PromptButton::new("Reload")];
        if show_difference {
            buttons.push(gpui::PromptButton::new(SHOW_DIFFERENCE));
        }
        buttons.push(gpui::PromptButton::cancel("Keep"));
        let target = show_difference
            .then(|| self.capture_tab_target(pane_id, tab_id, cx))
            .flatten();
        let answer = self.prompt(
            PromptLevel::Warning,
            "The file changed outside Knot",
            Some("Reload it, replacing the text in Knot, or keep the text in Knot.".into()),
            buttons,
            cx,
        );
        let task = cx.spawn(async move |this, cx| {
            // Without the difference button, Reload is 0 and Keep is 1.
            let answer = answer.await.unwrap_or(usize::MAX);
            let choice = match (answer, show_difference) {
                (0, _) => Choice::Reload,
                (1, true) => Choice::ShowDifference,
                _ => Choice::Keep,
            };
            match choice {
                Choice::Reload => {
                    cx.update(|cx| reload(id, |_, _| {}, cx));
                }
                Choice::ShowDifference => {
                    this.update(cx, |this, cx| {
                        Self::documents(cx).update(cx, |documents, _| documents.rearm_prompt(id));
                        if let Some(target) = target {
                            this.show_difference(target, cx);
                        }
                    })
                    .ok();
                }
                Choice::Keep => {}
            }
        });
        self.tasks.push(task);
    }

    /// Whether the command that compares a document with its file is
    /// registered.
    pub(super) fn show_difference_available(&self, cx: &gpui::App) -> bool {
        Self::command_dispatcher(cx)
            .read(cx)
            .catalog()
            .borrow()
            .resolve(COMPARE_WITH_SAVED_COMMAND)
            .is_ok()
    }

    /// Open the difference between the target's document and its file.
    pub(super) fn show_difference(
        &mut self,
        target: super::ProductCommandTarget,
        cx: &mut gpui::Context<Self>,
    ) {
        let command = knot_protocol::Command {
            name: COMPARE_WITH_SAVED_COMMAND.into(),
            arguments: knot_protocol::CommandArgumentValue::Null,
        };
        self.dispatch_command(command, target, cx);
    }
}

/// The label of the button that opens the difference in both prompts.
pub(super) const SHOW_DIFFERENCE: &str = "Show Difference";

enum Choice {
    Reload,
    ShowDifference,
    Keep,
}
