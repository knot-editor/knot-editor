//! Durable unsaved-document recovery: application-owned protection for dirty documents.
//!
//! Captures copy text on the foreground when a document model notifies and
//! commit off it through the [`knot_model::recovery`] store. The quit path
//! drains a capture still inside its debounce window.
//!
//! Restore rebuilds a document from a snapshot by loading the current resource
//! through its provider as revision 0 and applying the recovered text as one
//! edit with an empty undo history, so dirty state derives from the ordinary
//! content comparison. Restore never writes a resource and never replaces a
//! live document: when the identity or URI is already owned, the recovered text
//! opens as a separate untitled document. Startup silently restores every
//! automatic snapshot that no live document claims; everything else stays in
//! the store for the native listing to restore or discard explicitly. Quit is a
//! hot exit: it commits every dirty document's text instead of asking about it,
//! and asks only when the store cannot protect that text.
//!
//! An unavailable store is reported and never blocks editing.

use crate::app::documents::DocumentDirty;
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    path::PathBuf,
    rc::Rc,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use gpui::{App, AppContext as _, AsyncApp, BackgroundExecutor, Global, Task};
use knot_model::recovery as plain;
pub(crate) use plain::{SnapshotDraft, SnapshotKind, SnapshotState, StoredSnapshot};

use super::{
    documents::{ApplicationDocuments, Document, DocumentId, DocumentState},
    filesystem::{FileSystemProviderRegistry, ResourceKind, ResourceVersion},
    model::{Buffer, BufferModel},
    open::{OpenResource, OpenResourceError, load_resource_kind},
    resource::ResourceUri,
};

/// Application-owned recovery persistence boundary: the plain
/// [`knot_model::recovery`] store with the executor that waits out debounces and
/// runs its work off the foreground.
#[derive(Clone)]
pub(crate) struct RecoveryStore {
    store: plain::RecoveryStore,
    executor: BackgroundExecutor,
}

impl RecoveryStore {
    pub(crate) fn user_path() -> Result<PathBuf, String> {
        directories::ProjectDirs::from("", "", "Knot")
            .map(|dirs| dirs.data_local_dir().join("recovery.sqlite3"))
            .ok_or_else(|| "cannot determine the user application-data directory".into())
    }

    pub(crate) fn open(path: PathBuf, executor: BackgroundExecutor) -> Self {
        Self {
            store: plain::RecoveryStore::open(path),
            executor,
        }
    }

    /// A store that lives only as long as this value, for tests that need
    /// no file.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn in_memory(executor: BackgroundExecutor) -> Self {
        Self {
            store: plain::RecoveryStore::in_memory(),
            executor,
        }
    }

    #[cfg(test)]
    pub(crate) fn last_error(&self) -> Option<String> {
        self.store.last_error()
    }

    /// Replace the automatic protection for a dirty document, coalescing through
    /// the debounce. Identical captures are skipped.
    pub(crate) fn submit_automatic(&self, draft: SnapshotDraft) {
        self.schedule(self.store.submit_automatic(draft, self.executor.now()));
    }

    /// Retire the automatic protection for a document that is no longer dirty.
    pub(crate) fn retire_automatic(&self, document_id: uuid::Uuid) {
        self.schedule(
            self.store
                .retire_automatic(document_id, self.executor.now()),
        );
    }

    fn schedule(&self, write: Option<plain::CaptureWrite>) {
        let Some(write) = write else {
            return;
        };
        let executor = self.executor.clone();
        self.executor
            .spawn(async move {
                executor.timer(write.delay()).await;
                write.run(executor.now());
            })
            .detach();
    }

    fn run<T: Send + 'static>(
        &self,
        work: impl FnOnce(&plain::RecoveryStore) -> Result<T, String> + Send + 'static,
    ) -> Task<Result<T, String>> {
        let store = self.store.clone();
        self.executor.spawn(async move { work(&store) })
    }

    /// Retain an immutable checkpoint under an opaque capture key. Resolves with
    /// the row's generation only after it is durably committed, or `None` when
    /// the key already exists.
    pub(crate) fn retain(
        &self,
        owner: String,
        capture_key: String,
        draft: SnapshotDraft,
    ) -> Task<Result<Option<u64>, String>> {
        self.run(move |store| store.retain(&owner, &capture_key, &draft))
    }

    /// Release a retained checkpoint. Automatic rows are never affected.
    pub(crate) fn release(&self, owner: String, capture_key: String) -> Task<Result<bool, String>> {
        self.run(move |store| store.release(&owner, &capture_key))
    }

    /// Drain a capture still inside its debounce window. The quit path awaits it.
    pub(crate) fn flush(&self) -> Task<Result<(), String>> {
        self.run(|store| store.flush())
    }

    #[cfg(test)]
    pub(crate) fn automatic(
        &self,
        document_id: uuid::Uuid,
    ) -> Task<Result<Option<StoredSnapshot>, String>> {
        self.snapshot(SnapshotKind::Automatic, document_id.to_string())
    }

    /// Read one snapshot by its retention role and capture key.
    pub(crate) fn snapshot(
        &self,
        kind: SnapshotKind,
        capture_key: String,
    ) -> Task<Result<Option<StoredSnapshot>, String>> {
        self.run(move |store| store.snapshot(kind, &capture_key))
    }

    /// Every stored snapshot, newest capture first.
    pub(crate) fn snapshots(&self) -> Task<Result<Vec<StoredSnapshot>, String>> {
        self.run(|store| store.snapshots())
    }

    /// One owner's retained checkpoints, newest capture first.
    pub(crate) fn retained(&self, owner: String) -> Task<Result<Vec<StoredSnapshot>, String>> {
        self.run(move |store| store.retained(&owner))
    }

    /// Explicitly discard one snapshot of either role. Resolves `false` when the
    /// snapshot no longer exists.
    pub(crate) fn discard(
        &self,
        kind: SnapshotKind,
        capture_key: String,
    ) -> Task<Result<bool, String>> {
        self.run(move |store| store.discard(kind, &capture_key))
    }

    /// Move automatic protection to another document identity without leaving
    /// the text unprotected in between.
    fn transfer_automatic(
        &self,
        from: uuid::Uuid,
        draft: SnapshotDraft,
    ) -> Task<Result<(), String>> {
        self.run(move |store| store.transfer_automatic(from, &draft))
    }
}

/// Capture a document after one of its commits.
pub(crate) fn document_committed(identity: uuid::Uuid, cx: &mut App) {
    let Some(service) = cx
        .try_global::<ApplicationRecovery>()
        .map(|global| global.0.clone())
    else {
        return;
    };
    service.capture_registered(identity, cx);
}

/// Publish a document's current dirty state or retire its automatic record.
pub(crate) fn publish(document: &Document, cx: &mut App) {
    let Some(service) = cx
        .try_global::<ApplicationRecovery>()
        .map(|global| global.0.clone())
    else {
        return;
    };
    match gather(document, cx) {
        Some(draft) => service.store.submit_automatic(draft),
        None => service.store.retire_automatic(document.identity()),
    }
}

/// Retire the automatic record for an explicitly discarded document that stays open.
pub(crate) fn discard(document_id: uuid::Uuid, cx: &mut App) {
    let Some(service) = cx
        .try_global::<ApplicationRecovery>()
        .map(|global| global.0.clone())
    else {
        return;
    };
    service.store.retire_automatic(document_id);
}

/// Drop observation and retire the automatic record when a document is removed.
pub(crate) fn forget_document(identity: uuid::Uuid, cx: &mut App) {
    let Some(service) = cx
        .try_global::<ApplicationRecovery>()
        .map(|global| global.0.clone())
    else {
        return;
    };
    service.store.retire_automatic(identity);
}

/// How a restored document relates to its resource at restore time.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum RestoredResource {
    /// No resource: an untitled document.
    Untitled,
    /// The resource is as it was captured, or the destination is still absent.
    Unchanged,
    /// The persisted resource no longer exists; the document targets it as a
    /// destination that a save creates.
    Missing,
    /// The resource changed or appeared after capture. The recovered text sits
    /// dirty on top of the current content and the capture-time version is kept,
    /// so a later save reaches the ordinary conflict handling.
    Changed,
}

/// Committed result of one restore.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum RestoreOutcome {
    Restored {
        document: DocumentId,
        resource: RestoredResource,
    },
    /// The snapshot is the automatic protection of a document that is open.
    AlreadyOpen { document: DocumentId },
    /// A live document already owns the identity or URI. It is left untouched and
    /// the recovered text opens as a separate untitled document.
    Preserved {
        owner: DocumentId,
        document: DocumentId,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum RestoreError {
    /// The snapshot was discarded, released, or restored elsewhere.
    Unavailable,
    /// The resource baseline could not be read; the snapshot is kept.
    Resource(OpenResourceError),
    Store(String),
}

impl std::fmt::Display for RestoreError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unavailable => {
                formatter.write_str("the recovered document is no longer available")
            }
            Self::Resource(error) => error.fmt(formatter),
            Self::Store(message) => formatter.write_str(message),
        }
    }
}

fn service(cx: &App) -> Option<RecoveryService> {
    cx.try_global::<ApplicationRecovery>()
        .map(|global| global.0.clone())
}

/// Snapshots the user can restore or discard: every retained capture and every
/// automatic snapshot whose document is not open, newest first.
pub(crate) fn recoverable(cx: &mut App) -> Task<Result<Vec<StoredSnapshot>, String>> {
    let Some(service) = service(cx) else {
        return Task::ready(Ok(Vec::new()));
    };
    let listing = service.store.snapshots();
    cx.spawn(async move |cx| {
        let snapshots = listing.await?;
        Ok(cx.update(|cx| {
            let documents = cx.global::<ApplicationDocuments>().0.read(cx);
            snapshots
                .into_iter()
                .filter(|snapshot| {
                    snapshot.kind == SnapshotKind::Retained
                        || documents
                            .document_by_identity(snapshot.document_id)
                            .is_none()
                })
                .collect()
        }))
    })
}

/// Restore one stored snapshot as an ordinary dirty document. Nothing is written
/// to its resource.
pub(crate) fn restore(
    kind: SnapshotKind,
    capture_key: String,
    providers: Arc<FileSystemProviderRegistry>,
    cx: &mut App,
) -> Task<Result<RestoreOutcome, RestoreError>> {
    restore_owned(kind, capture_key, None, providers, cx)
}

/// Restore one of `owner`'s retained captures. Another owner's capture is
/// indistinguishable from a missing one.
pub(crate) fn restore_retained(
    owner: String,
    capture_key: String,
    providers: Arc<FileSystemProviderRegistry>,
    cx: &mut App,
) -> Task<Result<RestoreOutcome, RestoreError>> {
    restore_owned(
        SnapshotKind::Retained,
        capture_key,
        Some(owner),
        providers,
        cx,
    )
}

fn restore_owned(
    kind: SnapshotKind,
    capture_key: String,
    owner: Option<String>,
    providers: Arc<FileSystemProviderRegistry>,
    cx: &mut App,
) -> Task<Result<RestoreOutcome, RestoreError>> {
    let Some(service) = service(cx) else {
        return Task::ready(Err(RestoreError::Store("recovery is unavailable".into())));
    };
    let read = service.store.snapshot(kind, capture_key);
    cx.spawn(async move |cx| {
        let snapshot = read
            .await
            .map_err(RestoreError::Store)?
            .filter(|snapshot| owner.is_none() || snapshot.owner == owner)
            .ok_or(RestoreError::Unavailable)?;
        restore_snapshot(&service, snapshot, providers, cx).await
    })
}

/// Durably retain the current text of an open document, clean or dirty, under
/// `owner`. Each call allocates a fresh capture key, so an owner may hold
/// several captures of one document. Resolves only after the capture is
/// committed; `None` means no open document has the identity.
pub(crate) fn retain(
    owner: String,
    document_id: uuid::Uuid,
    cx: &App,
) -> Option<Task<Result<StoredSnapshot, String>>> {
    let (draft, revision) = {
        let documents = cx.global::<ApplicationDocuments>().0.read(cx);
        let document = documents.document_by_identity(document_id)?;
        (capture(document, cx), document.model().read(cx).revision())
    };
    let Some(service) = service(cx) else {
        return Some(Task::ready(Err("recovery is unavailable".into())));
    };
    let capture_key = uuid::Uuid::new_v4().to_string();
    service.revisions.borrow_mut().insert(
        capture_key.clone(),
        CapturedRevision {
            owner: owner.clone(),
            document: document_id,
            revision,
        },
    );
    let retain = service
        .store
        .retain(owner.clone(), capture_key.clone(), draft.clone());
    Some(cx.background_spawn(async move {
        let generation = retain
            .await?
            .expect("a fresh capture key is never already retained");
        Ok(StoredSnapshot {
            kind: SnapshotKind::Retained,
            capture_key,
            owner: Some(owner),
            document_id: draft.document_id,
            title: draft.title,
            resource_uri: draft.resource_uri,
            state: draft.state,
            provider_version: draft.provider_version,
            generation,
            captured_at_ms: draft.captured_at_ms,
            text: draft.text,
        })
    }))
}

/// Whether `capture_key` is one of `owner`'s captures of `document_id` taken
/// in this session at the document's current `revision`. Captures from earlier
/// sessions, other owners, or older revisions never match.
pub(crate) fn captures_revision(
    owner: &str,
    capture_key: &str,
    document_id: uuid::Uuid,
    revision: u64,
    cx: &App,
) -> bool {
    service(cx).is_some_and(|service| {
        service
            .revisions
            .borrow()
            .get(capture_key)
            .is_some_and(|captured| {
                captured.owner == owner
                    && captured.document == document_id
                    && captured.revision == revision
            })
    })
}

/// One owner's retained captures, newest first.
pub(crate) fn retained(owner: String, cx: &App) -> Task<Result<Vec<StoredSnapshot>, String>> {
    match service(cx) {
        Some(service) => service.store.retained(owner),
        None => Task::ready(Err("recovery is unavailable".into())),
    }
}

/// Release one of `owner`'s retained captures. Resolves `false` when the owner
/// holds no capture with that key.
pub(crate) fn release(owner: String, capture_key: String, cx: &App) -> Task<Result<bool, String>> {
    match service(cx) {
        Some(service) => {
            service.revisions.borrow_mut().remove(&capture_key);
            service.store.release(owner, capture_key)
        }
        None => Task::ready(Err("recovery is unavailable".into())),
    }
}

/// Explicitly discard one stored snapshot. Resolves `false` when it no longer exists.
pub(crate) fn discard_snapshot(
    kind: SnapshotKind,
    capture_key: String,
    cx: &App,
) -> Task<Result<bool, String>> {
    match service(cx) {
        Some(service) => service.store.discard(kind, capture_key),
        None => Task::ready(Err("recovery is unavailable".into())),
    }
}

/// Make every dirty document's current text durable before a hot exit.
/// Resolves `true` only when the store committed all of it; otherwise quit
/// must fall back to asking about each document.
pub(crate) fn protect_for_exit(cx: &mut App) -> Task<bool> {
    let Some(service) = service(cx) else {
        return Task::ready(false);
    };
    let documents = cx.global::<ApplicationDocuments>().0.clone();
    documents.update(cx, |documents, cx| {
        for document in documents.documents() {
            if document.is_dirty(cx) {
                publish(document, cx);
            }
        }
    });
    let flush = service.store.flush();
    cx.background_spawn(async move { flush.await.is_ok() })
}

/// Documents restored silently at startup and the snapshots left for the listing.
#[derive(Debug, Default)]
pub(crate) struct StartupRecovery {
    pub(crate) restored: Vec<DocumentId>,
    pub(crate) remaining: usize,
    pub(crate) error: Option<String>,
}

/// Restore every automatic snapshot no live document claims, newest first.
///
/// When several snapshots target one URI only the newest is restored; older
/// ones and snapshots whose resource cannot be read stay in the store and are
/// counted as remaining. Retained captures are left to their owners and the
/// native listing, and are not counted.
pub(crate) fn restore_at_startup(
    providers: Arc<FileSystemProviderRegistry>,
    cx: &mut App,
) -> Task<StartupRecovery> {
    let Some(service) = service(cx) else {
        return Task::ready(StartupRecovery::default());
    };
    let listing = service.store.snapshots();
    cx.spawn(async move |cx| {
        let mut recovery = StartupRecovery::default();
        let snapshots = match listing.await {
            Ok(snapshots) => snapshots,
            Err(error) => {
                recovery.error = Some(error);
                return recovery;
            }
        };
        let mut claimed = HashSet::new();
        for snapshot in snapshots {
            // A retained capture belongs to its owner's session, not to startup.
            if snapshot.kind == SnapshotKind::Retained {
                continue;
            }
            if snapshot
                .resource_uri
                .as_ref()
                .is_some_and(|uri| !claimed.insert(uri.clone()))
            {
                recovery.remaining += 1;
                continue;
            }
            match restore_snapshot(&service, snapshot, providers.clone(), cx).await {
                Ok(RestoreOutcome::Restored { document, .. }) => recovery.restored.push(document),
                Ok(RestoreOutcome::AlreadyOpen { .. }) => {}
                Ok(RestoreOutcome::Preserved { document, .. }) => {
                    recovery.restored.push(document);
                }
                Err(error) => {
                    tracing::error!(target: "knot::recovery", "restore failed: {error}");
                    recovery.remaining += 1;
                }
            }
        }
        recovery
    })
}

/// A retained capture whose text and resource baseline were read off the
/// foreground. Committing it creates the live document in one foreground turn.
pub(crate) struct StagedRestore {
    snapshot: StoredSnapshot,
    loaded: Option<OpenResource>,
}

/// Read one of `owner`'s retained captures and load its resource baseline
/// without creating a document.
pub(crate) fn stage_retained(
    owner: String,
    capture_key: String,
    providers: Arc<FileSystemProviderRegistry>,
    cx: &App,
) -> Task<Result<StagedRestore, RestoreError>> {
    let Some(service) = service(cx) else {
        return Task::ready(Err(RestoreError::Store("recovery is unavailable".into())));
    };
    let read = service.store.snapshot(SnapshotKind::Retained, capture_key);
    cx.background_spawn(async move {
        let snapshot = read
            .await
            .map_err(RestoreError::Store)?
            .filter(|snapshot| snapshot.owner.as_deref() == Some(owner.as_str()))
            .ok_or(RestoreError::Unavailable)?;
        stage_snapshot(snapshot, providers).await
    })
}

/// Commit a staged capture as a live document. The caller has checked that no
/// live document owns its identity or resource, so the text never opens as a
/// separate copy.
pub(crate) fn commit_staged(
    staged: StagedRestore,
    cx: &mut App,
) -> Result<RestoreOutcome, RestoreError> {
    let Some(service) = service(cx) else {
        return Err(RestoreError::Store("recovery is unavailable".into()));
    };
    commit_restore(&service, staged.snapshot, staged.loaded, cx)
}

/// Drain pending automatic captures so every dirty document is durably
/// protected when the returned task succeeds.
pub(crate) fn drain(cx: &App) -> Task<Result<(), String>> {
    match service(cx) {
        Some(service) => service.store.flush(),
        None => Task::ready(Err("recovery is unavailable".into())),
    }
}

async fn stage_snapshot(
    snapshot: StoredSnapshot,
    providers: Arc<FileSystemProviderRegistry>,
) -> Result<StagedRestore, RestoreError> {
    let loaded = match (&snapshot.resource_uri, snapshot.state) {
        (_, SnapshotState::Untitled) => None,
        (Some(uri), _) => {
            let uri = ResourceUri::parse(uri)
                .map_err(|error| RestoreError::Store(format!("invalid recovered URI: {error}")))?;
            Some(
                load_resource_kind(providers, uri, Some(ResourceKind::File))
                    .await
                    .map_err(RestoreError::Resource)?,
            )
        }
        (None, _) => {
            return Err(RestoreError::Store(
                "recovered document has no resource".into(),
            ));
        }
    };
    Ok(StagedRestore { snapshot, loaded })
}

async fn restore_snapshot(
    service: &RecoveryService,
    snapshot: StoredSnapshot,
    providers: Arc<FileSystemProviderRegistry>,
    cx: &mut AsyncApp,
) -> Result<RestoreOutcome, RestoreError> {
    let StagedRestore { snapshot, loaded } = stage_snapshot(snapshot, providers).await?;
    let service = service.clone();
    cx.update(|cx| commit_restore(&service, snapshot, loaded, cx))
}

fn commit_restore(
    service: &RecoveryService,
    snapshot: StoredSnapshot,
    loaded: Option<OpenResource>,
    cx: &mut App,
) -> Result<RestoreOutcome, RestoreError> {
    let documents = cx.global::<ApplicationDocuments>().0.clone();
    let (baseline, state, resource) = match (snapshot.state, loaded) {
        (SnapshotState::Untitled, _) => (
            String::new(),
            DocumentState::Untitled { clean_revision: 0 },
            RestoredResource::Untitled,
        ),
        (state, Some(OpenResource::Missing(uri))) => (
            String::new(),
            DocumentState::Destination { uri },
            if state == SnapshotState::Persisted {
                RestoredResource::Missing
            } else {
                RestoredResource::Unchanged
            },
        ),
        (SnapshotState::Destination, Some(OpenResource::File { uri, text, .. })) => (
            text,
            DocumentState::Destination { uri },
            RestoredResource::Changed,
        ),
        (SnapshotState::Persisted, Some(OpenResource::File { uri, text, version })) => {
            let captured =
                ResourceVersion::new(snapshot.provider_version.clone().unwrap_or_default());
            let resource = if version == captured {
                RestoredResource::Unchanged
            } else {
                RestoredResource::Changed
            };
            (
                text,
                DocumentState::Persisted {
                    uri,
                    persisted_revision: 0,
                    version: captured,
                },
                resource,
            )
        }
        (_, Some(OpenResource::Directory(_))) | (_, None) => {
            unreachable!("file loads reject directories and only untitled snapshots skip loading")
        }
    };
    let (by_identity, by_resource) = {
        let documents = documents.read(cx);
        (
            documents
                .document_by_identity(snapshot.document_id)
                .map(Document::id),
            state
                .resource_uri()
                .and_then(|uri| documents.document_for_resource(uri)),
        )
    };
    if snapshot.kind == SnapshotKind::Automatic
        && let Some(document) = by_identity
    {
        return Ok(RestoreOutcome::AlreadyOpen { document });
    }
    if let Some(owner) = by_resource.or(by_identity) {
        let model = cx.new(|_| Buffer::new(BufferModel::from_recovered_text("", &snapshot.text)));
        let document = documents.update(cx, |documents, cx| {
            documents
                .create_recovered(
                    format!("{} (Recovered)", snapshot.title),
                    model,
                    DocumentState::Untitled { clean_revision: 0 },
                    None,
                    cx,
                )
                .expect("a fresh untitled identity is never live")
        });
        let draft = gather(documents.read(cx).get(document).unwrap(), cx);
        match (snapshot.kind, draft) {
            // The separate copy now carries the automatic protection.
            (SnapshotKind::Automatic, Some(draft)) => service
                .store
                .transfer_automatic(snapshot.document_id, draft)
                .detach(),
            _ => documents.update(cx, |documents, cx| {
                publish(documents.get(document).unwrap(), cx);
            }),
        }
        return Ok(RestoreOutcome::Preserved { owner, document });
    }
    // Retained captures restore under a fresh identity: the automatic role may
    // still protect newer text for the original one.
    let identity = (snapshot.kind == SnapshotKind::Automatic).then_some(snapshot.document_id);
    let model = cx.new(|_| Buffer::new(BufferModel::from_recovered_text(baseline, &snapshot.text)));
    let document = documents.update(cx, |documents, cx| {
        let document = documents
            .create_recovered(snapshot.title.clone(), model, state, identity, cx)
            .expect("ownership was checked in this turn");
        publish(documents.get(document).unwrap(), cx);
        document
    });
    Ok(RestoreOutcome::Restored { document, resource })
}

fn gather(document: &Document, cx: &App) -> Option<SnapshotDraft> {
    document.is_dirty(cx).then(|| capture(document, cx))
}

fn capture(document: &Document, cx: &App) -> SnapshotDraft {
    let (state, provider_version) = match document.state() {
        DocumentState::Untitled { .. } => (SnapshotState::Untitled, None),
        DocumentState::Destination { .. } => (SnapshotState::Destination, None),
        DocumentState::Persisted { version, .. } => {
            (SnapshotState::Persisted, Some(version.as_bytes().to_vec()))
        }
    };
    SnapshotDraft {
        document_id: document.identity(),
        title: document.title().to_string(),
        resource_uri: document
            .resource_uri()
            .map(|uri| uri.as_url().as_str().to_owned()),
        state,
        provider_version,
        text: document.model().read(cx).text(),
        captured_at_ms: now_ms(),
    }
}

pub(crate) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as i64)
        .unwrap_or(0)
}

/// The document revision a retained capture recorded, kept for this session so
/// session replacement can validate captures without reading the store.
struct CapturedRevision {
    owner: String,
    document: uuid::Uuid,
    revision: u64,
}

/// Foreground recovery service: the store and the captured revisions.
#[derive(Clone)]
pub(crate) struct RecoveryService {
    store: RecoveryStore,
    revisions: Rc<RefCell<HashMap<String, CapturedRevision>>>,
}

impl RecoveryService {
    pub(crate) fn new(store: RecoveryStore) -> Self {
        Self {
            store,
            revisions: Rc::new(RefCell::new(HashMap::new())),
        }
    }

    pub(crate) fn store(&self) -> &RecoveryStore {
        &self.store
    }

    fn capture_registered(&self, identity: uuid::Uuid, cx: &mut App) {
        let update = {
            let Some(documents) = cx
                .try_global::<ApplicationDocuments>()
                .map(|global| global.0.clone())
            else {
                return;
            };
            let documents = documents.read(cx);
            documents
                .document_by_identity(identity)
                .map(|document| gather(document, cx))
        };
        match update {
            Some(Some(draft)) => self.store.submit_automatic(draft),
            Some(None) => self.store.retire_automatic(identity),
            // A removed document is handled by `forget_document`.
            None => {}
        }
    }
}

pub(crate) struct ApplicationRecovery(pub(crate) RecoveryService);

impl Global for ApplicationRecovery {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::settle;

    #[gpui::test]
    async fn a_capture_is_written_after_its_delay(cx: &mut gpui::TestAppContext) {
        let store = RecoveryStore::in_memory(cx.background_executor.clone());
        let id = uuid::Uuid::new_v4();
        store.submit_automatic(SnapshotDraft {
            document_id: id,
            title: "Untitled".into(),
            resource_uri: None,
            state: SnapshotState::Untitled,
            provider_version: None,
            text: "unsaved".into(),
            captured_at_ms: now_ms(),
        });
        settle(cx);
        assert!(store.automatic(id).await.unwrap().is_none());

        cx.background_executor.advance_clock(plain::SETTLE);
        settle(cx);
        assert_eq!(store.last_error(), None);
        assert_eq!(store.automatic(id).await.unwrap().unwrap().text, "unsaved");
    }
}
