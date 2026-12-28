//! Restore decisions: how a stored snapshot becomes a document again.
//!
//! A restore loads the current resource through its provider as revision 0 and
//! puts the recovered text on top of it as one edit, so dirty state derives
//! from the ordinary content comparison. It never replaces a live document:
//! when the identity or URI is already owned, the recovered text opens as a
//! separate untitled document. [`StagedRestore::plan`] makes these choices;
//! the caller creates the buffer and document it describes.

use std::{collections::HashSet, sync::Arc};

use super::{SnapshotDraft, SnapshotKind, SnapshotState, StoredSnapshot};
use crate::{
    documents::{Document, DocumentCollection, DocumentState},
    filesystem::{FileSystemProviderRegistry, ResourceKind, ResourceVersion},
    open::{OpenResource, OpenResourceError, load_resource_kind},
    resource::ResourceUri,
    workbench::DocumentId,
};

/// How a restored document relates to its resource at restore time.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RestoredResource {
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
pub enum RestoreOutcome {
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
pub enum RestoreError {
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

/// A document to create from a snapshot: `text` applied as one edit over
/// `baseline`, which is the content at revision 0.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RecoveredDocument {
    pub title: String,
    pub baseline: String,
    pub text: String,
    pub state: DocumentState,
    /// The identity to keep, or `None` for a fresh one.
    pub identity: Option<uuid::Uuid>,
}

/// What restoring a snapshot does, given the documents that are open.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RestorePlan {
    /// The snapshot already protects this open document; nothing changes.
    AlreadyOpen { document: DocumentId },
    /// `owner` holds the identity or URI, so the text opens as a separate
    /// untitled copy.
    Preserve {
        owner: DocumentId,
        copy: RecoveredDocument,
        /// The identity whose automatic protection moves to the copy.
        protection: Option<uuid::Uuid>,
    },
    Restore {
        document: RecoveredDocument,
        resource: RestoredResource,
    },
}

/// A snapshot whose resource baseline has been read.
#[derive(Debug)]
pub struct StagedRestore {
    snapshot: StoredSnapshot,
    loaded: Option<OpenResource>,
}

impl StagedRestore {
    /// Read the current content of the snapshot's resource, if it has one.
    pub async fn load(
        snapshot: StoredSnapshot,
        providers: Arc<FileSystemProviderRegistry>,
    ) -> Result<Self, RestoreError> {
        let loaded = match (&snapshot.resource_uri, snapshot.state) {
            (_, SnapshotState::Untitled) => None,
            (Some(uri), _) => {
                let uri = ResourceUri::parse(uri).map_err(|error| {
                    RestoreError::Store(format!("invalid recovered URI: {error}"))
                })?;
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
        Ok(Self { snapshot, loaded })
    }

    /// Decide how the snapshot opens beside `documents`.
    pub fn plan<M: PartialEq>(self, documents: &DocumentCollection<M>) -> RestorePlan {
        let Self { snapshot, loaded } = self;
        let (baseline, state, resource) = baseline(&snapshot, loaded);
        let by_identity = documents
            .document_by_identity(snapshot.document_id)
            .map(Document::id);
        let automatic = (snapshot.kind == SnapshotKind::Automatic).then_some(snapshot.document_id);
        if automatic.is_some()
            && let Some(document) = by_identity
        {
            return RestorePlan::AlreadyOpen { document };
        }
        let by_resource = state
            .resource_uri()
            .and_then(|uri| documents.document_for_resource(uri));
        if let Some(owner) = by_resource.or(by_identity) {
            return RestorePlan::Preserve {
                owner,
                copy: RecoveredDocument {
                    title: format!("{} (Recovered)", snapshot.title),
                    baseline: String::new(),
                    text: snapshot.text,
                    state: DocumentState::Untitled { clean_revision: 0 },
                    identity: None,
                },
                protection: automatic,
            };
        }
        RestorePlan::Restore {
            document: RecoveredDocument {
                title: snapshot.title,
                baseline,
                text: snapshot.text,
                state,
                // Retained captures restore under a fresh identity: the
                // automatic role may still protect newer text for the original.
                identity: automatic,
            },
            resource,
        }
    }
}

fn baseline(
    snapshot: &StoredSnapshot,
    loaded: Option<OpenResource>,
) -> (String, DocumentState, RestoredResource) {
    match (snapshot.state, loaded) {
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
    }
}

/// The snapshots startup restores, and how many it leaves in the store.
#[derive(Debug, Default, Eq, PartialEq)]
pub struct StartupSelection {
    pub restore: Vec<StoredSnapshot>,
    pub remaining: usize,
}

/// Choose what startup restores from `snapshots`, which are newest first: every
/// automatic snapshot, but only the newest per URI. Retained captures belong to
/// their owners and are not counted as remaining.
pub fn startup_selection(snapshots: Vec<StoredSnapshot>) -> StartupSelection {
    let mut selection = StartupSelection::default();
    let mut claimed = HashSet::new();
    for snapshot in snapshots {
        if snapshot.kind == SnapshotKind::Retained {
            continue;
        }
        if snapshot
            .resource_uri
            .as_ref()
            .is_some_and(|uri| !claimed.insert(uri.clone()))
        {
            selection.remaining += 1;
        } else {
            selection.restore.push(snapshot);
        }
    }
    selection
}

/// The snapshots the user can restore or discard: every retained capture and
/// every automatic snapshot whose document is not open, in the given order.
pub fn recoverable<M: PartialEq>(
    mut snapshots: Vec<StoredSnapshot>,
    documents: &DocumentCollection<M>,
) -> Vec<StoredSnapshot> {
    snapshots.retain(|snapshot| {
        snapshot.kind == SnapshotKind::Retained
            || documents
                .document_by_identity(snapshot.document_id)
                .is_none()
    });
    snapshots
}

impl SnapshotDraft {
    /// Capture `document`, whose model currently holds `text`.
    pub fn capture<M>(document: &Document<M>, text: String, captured_at_ms: i64) -> Self {
        let (state, provider_version) = match document.state() {
            DocumentState::Untitled { .. } => (SnapshotState::Untitled, None),
            DocumentState::Destination { .. } => (SnapshotState::Destination, None),
            DocumentState::Persisted { version, .. } => {
                (SnapshotState::Persisted, Some(version.as_bytes().to_vec()))
            }
        };
        Self {
            document_id: document.identity(),
            title: document.title().to_owned(),
            resource_uri: document
                .resource_uri()
                .map(|uri| uri.as_url().as_str().to_owned()),
            state,
            provider_version,
            text,
            captured_at_ms,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::filesystem::MemoryFileSystemProvider;

    const NOTES: &str = "mem://recovery/notes.txt";
    const ABSENT: &str = "mem://recovery/absent.txt";

    type Documents = DocumentCollection<u32>;

    fn uri(value: &str) -> ResourceUri {
        ResourceUri::parse(value).unwrap()
    }

    /// A provider holding `notes.txt` with "on disk", and that file's version.
    fn fixture() -> (Arc<FileSystemProviderRegistry>, ResourceVersion) {
        let provider = Arc::new(MemoryFileSystemProvider::new(uri("mem://recovery/")).unwrap());
        provider.seed_file(uri(NOTES), b"on disk").unwrap();
        provider
            .seed_file(uri("mem://recovery/invalid.txt"), [0xff])
            .unwrap();
        provider
            .seed_directory(uri("mem://recovery/folder"))
            .unwrap();
        let mut providers = FileSystemProviderRegistry::default();
        providers.register("mem", provider).unwrap();
        let providers = Arc::new(providers);
        let Ok(OpenResource::File { version, .. }) =
            pollster::block_on(load_resource_kind(providers.clone(), uri(NOTES), None))
        else {
            panic!("expected the seeded file");
        };
        (providers, version)
    }

    fn snapshot(
        kind: SnapshotKind,
        state: SnapshotState,
        resource: Option<&str>,
        version: Option<&ResourceVersion>,
    ) -> StoredSnapshot {
        let document_id = uuid::Uuid::new_v4();
        StoredSnapshot {
            kind,
            capture_key: document_id.to_string(),
            owner: (kind == SnapshotKind::Retained).then(|| "owner".into()),
            document_id,
            title: "notes.txt".into(),
            resource_uri: resource.map(str::to_owned),
            state,
            provider_version: version.map(|version| version.as_bytes().to_vec()),
            generation: 1,
            captured_at_ms: 1,
            text: "recovered".into(),
        }
    }

    fn untitled(kind: SnapshotKind) -> StoredSnapshot {
        snapshot(kind, SnapshotState::Untitled, None, None)
    }

    fn load(
        snapshot: &StoredSnapshot,
        providers: &Arc<FileSystemProviderRegistry>,
    ) -> Result<StagedRestore, RestoreError> {
        pollster::block_on(StagedRestore::load(snapshot.clone(), providers.clone()))
    }

    fn plan(snapshot: &StoredSnapshot, documents: &Documents) -> RestorePlan {
        load(snapshot, &fixture().0).unwrap().plan(documents)
    }

    /// Open a live document under the snapshot's identity.
    fn open_original(documents: &mut Documents, snapshot: &StoredSnapshot) -> DocumentId {
        documents
            .insert_recovered(
                "live",
                1,
                DocumentState::Untitled { clean_revision: 0 },
                Some(snapshot.document_id),
            )
            .unwrap()
    }

    #[test]
    fn the_baseline_follows_the_captured_state_and_the_current_resource() {
        let (_, current) = fixture();
        let stale = ResourceVersion::new([0xde, 0xad]);
        let destination = |value| DocumentState::Destination { uri: uri(value) };
        let persisted = |version: &ResourceVersion| DocumentState::Persisted {
            uri: uri(NOTES),
            persisted_revision: 0,
            version: version.clone(),
        };
        for (state, resource, version, baseline, expected, relation) in [
            (
                SnapshotState::Untitled,
                None,
                None,
                "",
                DocumentState::Untitled { clean_revision: 0 },
                RestoredResource::Untitled,
            ),
            (
                SnapshotState::Persisted,
                Some(NOTES),
                Some(&current),
                "on disk",
                persisted(&current),
                RestoredResource::Unchanged,
            ),
            // The capture-time version stays, so a save reports the conflict.
            (
                SnapshotState::Persisted,
                Some(NOTES),
                Some(&stale),
                "on disk",
                persisted(&stale),
                RestoredResource::Changed,
            ),
            (
                SnapshotState::Persisted,
                Some(ABSENT),
                Some(&stale),
                "",
                destination(ABSENT),
                RestoredResource::Missing,
            ),
            (
                SnapshotState::Destination,
                Some(ABSENT),
                None,
                "",
                destination(ABSENT),
                RestoredResource::Unchanged,
            ),
            (
                SnapshotState::Destination,
                Some(NOTES),
                None,
                "on disk",
                destination(NOTES),
                RestoredResource::Changed,
            ),
        ] {
            let snapshot = snapshot(SnapshotKind::Automatic, state, resource, version);
            assert_eq!(
                plan(&snapshot, &Documents::new()),
                RestorePlan::Restore {
                    document: RecoveredDocument {
                        title: "notes.txt".into(),
                        baseline: baseline.into(),
                        text: "recovered".into(),
                        state: expected,
                        identity: Some(snapshot.document_id),
                    },
                    resource: relation,
                }
            );
        }
    }

    #[test]
    fn an_unreadable_baseline_fails_the_restore() {
        let (providers, _) = fixture();
        for resource in [
            "mem://recovery/invalid.txt",
            "mem://recovery/folder",
            "other://recovery/notes.txt",
        ] {
            let snapshot = snapshot(
                SnapshotKind::Automatic,
                SnapshotState::Persisted,
                Some(resource),
                None,
            );
            assert!(
                matches!(load(&snapshot, &providers), Err(RestoreError::Resource(_))),
                "{resource}"
            );
        }
        for resource in [None, Some("not a uri")] {
            let snapshot = snapshot(
                SnapshotKind::Automatic,
                SnapshotState::Persisted,
                resource,
                None,
            );
            assert!(
                matches!(load(&snapshot, &providers), Err(RestoreError::Store(_))),
                "{resource:?}"
            );
        }
    }

    #[test]
    fn an_automatic_snapshot_of_an_open_document_is_already_open() {
        let snapshot = untitled(SnapshotKind::Automatic);
        let mut documents = Documents::new();
        let document = open_original(&mut documents, &snapshot);
        assert_eq!(
            plan(&snapshot, &documents),
            RestorePlan::AlreadyOpen { document }
        );
    }

    #[test]
    fn a_retained_capture_restores_under_a_fresh_identity() {
        let RestorePlan::Restore { document, .. } =
            plan(&untitled(SnapshotKind::Retained), &Documents::new())
        else {
            panic!("expected a restore");
        };
        assert_eq!(document.identity, None);
    }

    #[test]
    fn a_retained_capture_of_an_open_document_opens_a_copy() {
        let snapshot = untitled(SnapshotKind::Retained);
        let mut documents = Documents::new();
        let live = open_original(&mut documents, &snapshot);
        let RestorePlan::Preserve {
            owner, protection, ..
        } = plan(&snapshot, &documents)
        else {
            panic!("expected a copy");
        };
        assert_eq!(owner, live);
        // The capture stays in place, so there is no protection to move.
        assert_eq!(protection, None);
    }

    #[test]
    fn a_resource_another_document_owns_opens_an_untitled_copy() {
        let (_, version) = fixture();
        let snapshot = snapshot(
            SnapshotKind::Automatic,
            SnapshotState::Persisted,
            Some(NOTES),
            Some(&version),
        );
        let mut documents = Documents::new();
        let owner = documents
            .insert_persisted("notes.txt", 1, uri(NOTES), 0, version)
            .id();
        assert_eq!(
            plan(&snapshot, &documents),
            RestorePlan::Preserve {
                owner,
                copy: RecoveredDocument {
                    title: "notes.txt (Recovered)".into(),
                    baseline: String::new(),
                    text: "recovered".into(),
                    state: DocumentState::Untitled { clean_revision: 0 },
                    identity: None,
                },
                protection: Some(snapshot.document_id),
            }
        );
    }

    #[test]
    fn startup_restores_the_newest_automatic_snapshot_per_resource() {
        let persisted = |resource| {
            snapshot(
                SnapshotKind::Automatic,
                SnapshotState::Persisted,
                Some(resource),
                None,
            )
        };
        let retained = snapshot(
            SnapshotKind::Retained,
            SnapshotState::Persisted,
            Some(NOTES),
            None,
        );
        let newer = persisted(NOTES);
        let older = persisted(NOTES);
        let other = persisted(ABSENT);
        let first = untitled(SnapshotKind::Automatic);
        let second = untitled(SnapshotKind::Automatic);
        assert_eq!(
            startup_selection(vec![
                // A retained capture does not claim its URI.
                retained,
                newer.clone(),
                first.clone(),
                older,
                other.clone(),
                second.clone(),
            ]),
            StartupSelection {
                restore: vec![newer, first, other, second],
                remaining: 1,
            }
        );
    }

    #[test]
    fn open_documents_hide_only_their_automatic_snapshot() {
        let open = untitled(SnapshotKind::Automatic);
        let mut capture = untitled(SnapshotKind::Retained);
        capture.document_id = open.document_id;
        let closed = untitled(SnapshotKind::Automatic);
        let mut documents = Documents::new();
        open_original(&mut documents, &open);
        assert_eq!(
            recoverable(vec![open, capture.clone(), closed.clone()], &documents),
            vec![capture, closed]
        );
    }

    #[test]
    fn a_capture_records_the_persistence_state() {
        let version = ResourceVersion::new([7]);
        let mut documents = Documents::new();
        let untitled = documents.insert_untitled("Untitled", 1, 0);
        let destination = documents
            .insert_destination("absent.txt", 2, uri(ABSENT))
            .id();
        let persisted = documents
            .insert_persisted("notes.txt", 3, uri(NOTES), 0, version)
            .id();
        for (id, title, state, resource, provider_version) in [
            (untitled, "Untitled", SnapshotState::Untitled, None, None),
            (
                destination,
                "absent.txt",
                SnapshotState::Destination,
                Some(ABSENT),
                None,
            ),
            (
                persisted,
                "notes.txt",
                SnapshotState::Persisted,
                Some(NOTES),
                Some(vec![7]),
            ),
        ] {
            let document = documents.get(id).unwrap();
            assert_eq!(
                SnapshotDraft::capture(document, "text".into(), 5),
                SnapshotDraft {
                    document_id: document.identity(),
                    title: title.into(),
                    resource_uri: resource.map(str::to_owned),
                    state,
                    provider_version,
                    text: "text".into(),
                    captured_at_ms: 5,
                }
            );
        }
    }
}
