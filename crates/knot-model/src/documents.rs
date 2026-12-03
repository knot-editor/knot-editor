//! The document collection: identity, persistence relationship, and dirty
//! state of the open documents.
//!
//! A document pairs a buffer model handle, `M`, with the identity the
//! application keeps across persistence and presentation changes. The
//! collection never reads or changes the model: callers pass revisions in and
//! read content equality through [`Document::is_dirty_with`], so the owner of
//! the handle decides how to reach the model.

use std::{collections::HashMap, sync::Arc};

use crate::{filesystem::ResourceVersion, resource::ResourceUri, workbench::DocumentId};

/// A document's persistence relationship.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DocumentState {
    /// A user document with no destination yet.
    ///
    /// It is clean at creation and dirty whenever its current content state no
    /// longer matches the state recorded at `clean_revision`.
    Untitled { clean_revision: u64 },
    /// A user document associated with a destination that does not exist yet.
    ///
    /// It remains dirty until the first successful persistence transitions it
    /// to [`DocumentState::Persisted`].
    Destination { uri: ResourceUri },
    /// A user document whose contents have been persisted to a resource.
    ///
    /// Edits are dirty while the model's current content state differs from the
    /// state recorded at `persisted_revision`.
    Persisted {
        uri: ResourceUri,
        persisted_revision: u64,
        version: ResourceVersion,
    },
}

impl DocumentState {
    pub fn resource_uri(&self) -> Option<&ResourceUri> {
        match self {
            Self::Destination { uri } | Self::Persisted { uri, .. } => Some(uri),
            Self::Untitled { .. } => None,
        }
    }

    pub fn persisted_revision(&self) -> Option<u64> {
        match self {
            Self::Persisted {
                persisted_revision, ..
            } => Some(*persisted_revision),
            _ => None,
        }
    }

    pub fn persisted_version(&self) -> Option<&ResourceVersion> {
        match self {
            Self::Persisted { version, .. } => Some(version),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PersistenceCapture {
    identity: uuid::Uuid,
    generation: u64,
    state: DocumentState,
}

/// How a document's file differs from what the document last saved or loaded.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ExternalChange {
    /// The file holds a newer version, which the user has not yet been asked
    /// about once `asked` is false.
    Changed {
        version: ResourceVersion,
        asked: bool,
    },
    /// The file was deleted; the document keeps its text and is associated
    /// with the missing file.
    Deleted,
}

/// A document: identity, persistence relationship, and its model handle.
pub struct Document<M> {
    id: DocumentId,
    identity: uuid::Uuid,
    title: Arc<str>,
    model: M,
    state: DocumentState,
    persistence_generation: u64,
    external: Option<ExternalChange>,
    /// Restored from a recovery snapshot and not saved since: its text was
    /// never approved for its file.
    recovered: bool,
}

impl<M> Document<M> {
    pub fn external_change(&self) -> Option<&ExternalChange> {
        self.external.as_ref()
    }

    pub fn id(&self) -> DocumentId {
        self.id
    }

    /// Opaque identity retained across persistence and presentation changes.
    pub fn identity(&self) -> uuid::Uuid {
        self.identity
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn model(&self) -> &M {
        &self.model
    }

    pub fn state(&self) -> &DocumentState {
        &self.state
    }

    pub fn resource_uri(&self) -> Option<&ResourceUri> {
        self.state.resource_uri()
    }

    /// Whether an automatic save leaves the document alone regardless of its
    /// text: it has no file yet, its model is read-only, its file changed on
    /// disk, or it was recovered and has not been saved explicitly since.
    pub fn skips_automatic_save(&self, editable: bool) -> bool {
        matches!(self.state, DocumentState::Untitled { .. })
            || !editable
            || self.external.is_some()
            || self.recovered
    }

    /// Whether the document differs from its clean baseline. `content_matches`
    /// says whether the model's content equals its content at a revision.
    pub fn is_dirty_with(&self, content_matches: impl FnOnce(&M, u64) -> bool) -> bool {
        match self.state {
            DocumentState::Untitled { clean_revision } => {
                !content_matches(&self.model, clean_revision)
            }
            DocumentState::Destination { .. } => true,
            DocumentState::Persisted {
                persisted_revision, ..
            } => !content_matches(&self.model, persisted_revision),
        }
    }
}

/// Whether an insertion made a document or found the resource's existing one.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Inserted {
    New(DocumentId),
    Existing(DocumentId),
}

impl Inserted {
    pub fn id(self) -> DocumentId {
        match self {
            Self::New(id) | Self::Existing(id) => id,
        }
    }
}

/// The application-owned lifetime and persistence registry for documents.
pub struct DocumentCollection<M> {
    next_id: u64,
    documents: Vec<Document<M>>,
    resources: HashMap<ResourceUri, DocumentId>,
}

impl<M> Default for DocumentCollection<M> {
    fn default() -> Self {
        Self {
            next_id: 1,
            documents: Vec::new(),
            resources: HashMap::new(),
        }
    }
}

impl<M: PartialEq> DocumentCollection<M> {
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a user document with no destination, clean at `clean_revision`.
    pub fn insert_untitled(
        &mut self,
        title: impl Into<Arc<str>>,
        model: M,
        clean_revision: u64,
    ) -> DocumentId {
        self.insert(
            title,
            model,
            DocumentState::Untitled { clean_revision },
            uuid::Uuid::new_v4(),
        )
    }

    pub fn insert_destination(
        &mut self,
        title: impl Into<Arc<str>>,
        model: M,
        uri: ResourceUri,
    ) -> Inserted {
        self.insert_resource(title, model, DocumentState::Destination { uri })
    }

    pub fn insert_persisted(
        &mut self,
        title: impl Into<Arc<str>>,
        model: M,
        uri: ResourceUri,
        persisted_revision: u64,
        version: ResourceVersion,
    ) -> Inserted {
        self.insert_resource(
            title,
            model,
            DocumentState::Persisted {
                uri,
                persisted_revision,
                version,
            },
        )
    }

    /// Insert a recovered user document, keeping its recorded identity when one
    /// is given. Returns `None` when the identity or resource is already live,
    /// so recovered content never replaces an open document.
    pub fn insert_recovered(
        &mut self,
        title: impl Into<Arc<str>>,
        model: M,
        state: DocumentState,
        identity: Option<uuid::Uuid>,
    ) -> Option<DocumentId> {
        if identity.is_some_and(|identity| self.document_by_identity(identity).is_some())
            || state
                .resource_uri()
                .is_some_and(|uri| self.resources.contains_key(uri))
        {
            return None;
        }
        let uri = state.resource_uri().cloned();
        let id = self.insert(
            title,
            model,
            state,
            identity.unwrap_or_else(uuid::Uuid::new_v4),
        );
        self.documents.last_mut().expect("just inserted").recovered = true;
        if let Some(uri) = uri {
            self.resources.insert(uri, id);
        }
        Some(id)
    }

    pub fn documents(&self) -> impl Iterator<Item = &Document<M>> {
        self.documents.iter()
    }

    pub fn get(&self, id: DocumentId) -> Option<&Document<M>> {
        self.documents.iter().find(|document| document.id == id)
    }

    pub fn document_by_identity(&self, identity: uuid::Uuid) -> Option<&Document<M>> {
        self.documents
            .iter()
            .find(|document| document.identity == identity)
    }

    pub fn document_for_resource(&self, uri: &ResourceUri) -> Option<DocumentId> {
        self.resources.get(uri).copied()
    }

    /// The document whose model is `model`.
    pub fn document_for_model(&self, model: &M) -> Option<DocumentId> {
        self.documents
            .iter()
            .find(|document| &document.model == model)
            .map(|document| document.id)
    }

    /// Remove a document and release its resource.
    pub fn take(&mut self, id: DocumentId) -> Option<Document<M>> {
        let index = self
            .documents
            .iter()
            .position(|document| document.id == id)?;
        let document = self.documents.remove(index);
        if let Some(uri) = document.resource_uri() {
            self.resources.remove(uri);
        }
        Some(document)
    }

    /// Record that the file holds `version`, which the document has not
    /// loaded. Returns whether this is news: a version already recorded, asked
    /// about or kept, raises nothing again.
    pub fn mark_changed(&mut self, id: DocumentId, version: ResourceVersion) -> bool {
        let Some(document) = self.documents.iter_mut().find(|document| document.id == id) else {
            return false;
        };
        if matches!(&document.external, Some(ExternalChange::Changed { version: known, .. }) if *known == version)
        {
            return false;
        }
        document.external = Some(ExternalChange::Changed {
            version,
            asked: false,
        });
        true
    }

    /// Whether the user should now be asked about a marked document, which is
    /// true once per marked version.
    pub fn take_prompt(&mut self, id: DocumentId) -> bool {
        match self
            .documents
            .iter_mut()
            .find(|document| document.id == id)
            .and_then(|document| document.external.as_mut())
        {
            Some(ExternalChange::Changed { asked, .. }) if !*asked => {
                *asked = true;
                true
            }
            _ => false,
        }
    }

    /// Ask about a document still marked changed the next time it is focused,
    /// as if it had not been asked yet.
    pub fn rearm_prompt(&mut self, id: DocumentId) {
        if let Some(ExternalChange::Changed { asked, .. }) = self
            .documents
            .iter_mut()
            .find(|document| document.id == id)
            .and_then(|document| document.external.as_mut())
        {
            *asked = false;
        }
    }

    /// Move every persisted document at or under `from` to the matching URI
    /// under `to`, retitled by `title`, keeping identity, text, and recorded
    /// version. A document whose new URI another document owns stays put.
    /// Returns the moved documents.
    pub fn relocate(
        &mut self,
        from: &ResourceUri,
        to: &ResourceUri,
        title: impl Fn(&ResourceUri) -> Arc<str>,
    ) -> Vec<DocumentId> {
        let moves: Vec<_> = self
            .documents
            .iter()
            .filter_map(|document| match &document.state {
                DocumentState::Persisted { uri, .. } => {
                    Some((document.id, uri.clone(), uri.rebase(from, to)?))
                }
                _ => None,
            })
            .collect();
        // Take every source out first so documents can swap places in a tree.
        for (_, old, _) in &moves {
            self.resources.remove(old);
        }
        let mut moved = Vec::new();
        for (id, old, new) in moves {
            if self.resources.contains_key(&new) {
                self.resources.insert(old, id);
                continue;
            }
            let document = self
                .documents
                .iter_mut()
                .find(|document| document.id == id)
                .expect("a moved document is live");
            if let DocumentState::Persisted { uri, .. } = &mut document.state {
                *uri = new.clone();
            }
            document.title = title(&new);
            self.resources.insert(new, id);
            moved.push(id);
        }
        moved
    }

    /// Mark every persisted document at or under `uri` deleted. Returns them.
    pub fn mark_deleted_under(&mut self, uri: &ResourceUri) -> Vec<DocumentId> {
        let ids: Vec<_> = self
            .documents
            .iter()
            .filter(|document| {
                matches!(&document.state, DocumentState::Persisted { uri: own, .. } if own.is_within(uri))
            })
            .map(|document| document.id)
            .collect();
        ids.into_iter()
            .filter(|id| self.mark_deleted(*id))
            .collect()
    }

    /// Turn a persisted document whose file is gone into a dirty one
    /// associated with the missing file. Returns whether it changed.
    pub fn mark_deleted(&mut self, id: DocumentId) -> bool {
        let Some(document) = self.documents.iter_mut().find(|document| document.id == id) else {
            return false;
        };
        let DocumentState::Persisted { uri, .. } = &document.state else {
            return false;
        };
        document.state = DocumentState::Destination { uri: uri.clone() };
        document.external = Some(ExternalChange::Deleted);
        true
    }

    /// Record `revision` as the document's clean baseline, as a save does:
    /// the document is clean while its content matches that revision. A
    /// destination with nothing persisted yet stays dirty. Returns whether
    /// a baseline was recorded.
    pub fn mark_clean(&mut self, id: DocumentId, revision: u64) -> bool {
        let Some(document) = self.documents.iter_mut().find(|document| document.id == id) else {
            return false;
        };
        match &mut document.state {
            DocumentState::Untitled { clean_revision } => *clean_revision = revision,
            DocumentState::Persisted {
                persisted_revision, ..
            } => *persisted_revision = revision,
            DocumentState::Destination { .. } => return false,
        }
        document.recovered = false;
        true
    }

    pub fn begin_persistence(&mut self, id: DocumentId, model: &M) -> Option<PersistenceCapture> {
        let document = self
            .documents
            .iter_mut()
            .find(|document| document.id == id)?;
        if &document.model != model {
            return None;
        }
        document.persistence_generation = document
            .persistence_generation
            .checked_add(1)
            .expect("document persistence generation overflowed");
        Some(PersistenceCapture {
            identity: document.identity(),
            generation: document.persistence_generation,
            state: document.state.clone(),
        })
    }

    /// Commit exactly the bytes and revision captured before asynchronous I/O.
    ///
    /// The document may have acquired newer edits, which remain dirty. Identity
    /// changes and later persistence attempts invalidate this completion.
    /// Returns whether the document moved to a new resource, or `None` when
    /// the completion is stale.
    pub fn complete_persistence(
        &mut self,
        id: DocumentId,
        model: &M,
        capture: &PersistenceCapture,
        resource: (impl Into<Arc<str>>, ResourceUri),
        persisted_state: (ResourceVersion, u64),
    ) -> Option<bool> {
        let (title, uri) = resource;
        let (version, revision) = persisted_state;
        if self
            .resources
            .get(&uri)
            .is_some_and(|existing| *existing != id)
        {
            return None;
        }
        let document = self
            .documents
            .iter_mut()
            .find(|document| document.id == id)?;
        if document.identity() != capture.identity
            || &document.model != model
            || document.persistence_generation != capture.generation
            || document.state != capture.state
        {
            return None;
        }
        // Only Save As, or a first save, moves the document to a new resource;
        // a plain Save keeps its language even after its shebang changed.
        let moved = document.resource_uri() != Some(&uri);
        if let Some(old_uri) = document.resource_uri() {
            self.resources.remove(old_uri);
        }
        document.title = title.into();
        document.external = None;
        document.recovered = false;
        document.state = DocumentState::Persisted {
            uri: uri.clone(),
            persisted_revision: revision,
            version,
        };
        self.resources.insert(uri, id);
        Some(moved)
    }

    fn insert_resource(
        &mut self,
        title: impl Into<Arc<str>>,
        model: M,
        state: DocumentState,
    ) -> Inserted {
        let uri = state
            .resource_uri()
            .expect("resource document state has a URI")
            .clone();
        if let Some(existing) = self.document_for_resource(&uri) {
            return Inserted::Existing(existing);
        }
        let id = self.insert(title, model, state, uuid::Uuid::new_v4());
        self.resources.insert(uri, id);
        Inserted::New(id)
    }

    fn insert(
        &mut self,
        title: impl Into<Arc<str>>,
        model: M,
        state: DocumentState,
        identity: uuid::Uuid,
    ) -> DocumentId {
        let id = DocumentId::new(self.next_id);
        self.next_id = self
            .next_id
            .checked_add(1)
            .expect("document identity space exhausted");
        self.documents.push(Document {
            id,
            identity,
            title: title.into(),
            model,
            state,
            persistence_generation: 0,
            external: None,
            recovered: false,
        });
        id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(value: u8) -> ResourceVersion {
        ResourceVersion::new([value])
    }

    fn uri(text: &str) -> ResourceUri {
        ResourceUri::parse(text).unwrap()
    }

    #[test]
    fn a_model_finds_the_document_that_owns_it() {
        let mut documents = DocumentCollection::new();
        let first = documents.insert_untitled("First", 1u32, 0);
        let second = documents.insert_destination("notes.txt", 2, uri("mem://workspace/notes.txt"));

        assert_eq!(documents.document_for_model(&1), Some(first));
        assert_eq!(documents.document_for_model(&2), Some(second.id()));
        assert_eq!(documents.document_for_model(&3), None);
    }

    #[test]
    fn resources_are_deduplicated_and_untitled_documents_never_take_one() {
        let uri = uri("MEM://workspace/src/../notes.txt");
        let mut documents = DocumentCollection::new();
        let first = documents.insert_destination("notes.txt", 1u32, uri.clone());
        let duplicate = documents.insert_persisted("notes.txt", 2, uri.clone(), 0, version(1));

        assert!(matches!(first, Inserted::New(_)));
        assert_eq!(duplicate, Inserted::Existing(first.id()));
        assert_eq!(documents.documents().count(), 1);
        assert_eq!(documents.get(first.id()).unwrap().model(), &1);

        let untitled = documents.insert_untitled("Untitled", 3, 0);
        let capture = documents.begin_persistence(untitled, &3).unwrap();
        assert_eq!(
            documents.complete_persistence(
                untitled,
                &3,
                &capture,
                ("notes.txt", uri.clone()),
                (version(2), 0)
            ),
            None
        );

        let identity = documents.get(first.id()).unwrap().identity();
        assert!(documents.take(first.id()).is_some());
        assert_eq!(documents.document_for_resource(&uri), None);
        let reopened = documents.insert_persisted("notes.txt", 4, uri, 0, version(3));
        assert_ne!(reopened.id(), first.id());
        assert_ne!(documents.get(reopened.id()).unwrap().identity(), identity);
    }

    #[test]
    fn dirty_state_follows_the_baseline_of_each_persistence_state() {
        let mut documents = DocumentCollection::new();
        let untitled = documents.insert_untitled("Untitled", 1u32, 5);
        let destination = documents
            .insert_destination("a.txt", 2, uri("mem://w/a.txt"))
            .id();
        let persisted = documents
            .insert_persisted("b.txt", 3, uri("mem://w/b.txt"), 7, version(1))
            .id();
        // The model's content matches revision 5 and 7 only.
        let matches = |_: &u32, revision: u64| revision == 5 || revision == 7;
        assert!(!documents.get(untitled).unwrap().is_dirty_with(matches));
        assert!(documents.get(destination).unwrap().is_dirty_with(matches));
        assert!(!documents.get(persisted).unwrap().is_dirty_with(matches));
        assert!(
            documents
                .get(persisted)
                .unwrap()
                .is_dirty_with(|_, _| false)
        );
    }

    #[test]
    fn automatic_save_skips_untitled_read_only_and_externally_changed_documents() {
        let mut documents = DocumentCollection::new();
        let untitled = documents.insert_untitled("Untitled", 1u32, 5);
        let persisted = documents
            .insert_persisted("b.txt", 3, uri("mem://w/b.txt"), 7, version(1))
            .id();
        assert!(documents.get(untitled).unwrap().skips_automatic_save(true));
        assert!(!documents.get(persisted).unwrap().skips_automatic_save(true));
        assert!(
            documents
                .get(persisted)
                .unwrap()
                .skips_automatic_save(false)
        );
        assert!(documents.mark_deleted(persisted));
        assert!(documents.get(persisted).unwrap().skips_automatic_save(true));
    }

    #[test]
    fn automatic_save_skips_a_recovered_document_until_it_is_saved() {
        let mut documents = DocumentCollection::new();
        let state = DocumentState::Persisted {
            uri: uri("mem://w/b.txt"),
            persisted_revision: 0,
            version: version(1),
        };
        let recovered = documents
            .insert_recovered("b.txt", 3u32, state, None)
            .unwrap();
        assert!(documents.get(recovered).unwrap().skips_automatic_save(true));
        let capture = documents.begin_persistence(recovered, &3).unwrap();
        documents
            .complete_persistence(
                recovered,
                &3,
                &capture,
                ("b.txt", uri("mem://w/b.txt")),
                (version(2), 1),
            )
            .unwrap();
        assert!(!documents.get(recovered).unwrap().skips_automatic_save(true));
    }

    #[test]
    fn mark_clean_moves_the_baseline_of_untitled_and_persisted_documents() {
        let mut documents = DocumentCollection::new();
        let untitled = documents.insert_untitled("Untitled", 1u32, 5);
        let destination = documents
            .insert_destination("a.txt", 2, uri("mem://w/a.txt"))
            .id();
        let persisted = documents
            .insert_persisted("b.txt", 3, uri("mem://w/b.txt"), 7, version(1))
            .id();
        assert!(documents.mark_clean(untitled, 9));
        assert!(documents.mark_clean(persisted, 11));
        assert!(
            !documents.mark_clean(destination, 3),
            "a destination stays dirty"
        );
        assert!(!documents.mark_clean(DocumentId::new(999), 0));
        let matches = |_: &u32, revision: u64| revision == 9 || revision == 11;
        assert!(!documents.get(untitled).unwrap().is_dirty_with(matches));
        assert!(!documents.get(persisted).unwrap().is_dirty_with(matches));
        assert!(documents.get(destination).unwrap().is_dirty_with(matches));
    }

    #[test]
    fn recovered_documents_keep_identity_and_never_displace_live_ones() {
        let uri = uri("mem://workspace/notes.txt");
        let identity = uuid::Uuid::new_v4();
        let mut documents = DocumentCollection::new();
        let id = documents
            .insert_recovered(
                "notes.txt",
                1u32,
                DocumentState::Persisted {
                    uri: uri.clone(),
                    persisted_revision: 0,
                    version: version(1),
                },
                Some(identity),
            )
            .unwrap();
        assert_eq!(documents.get(id).unwrap().identity(), identity);
        assert_eq!(documents.document_for_resource(&uri), Some(id));

        for (state, identity) in [
            (
                DocumentState::Untitled { clean_revision: 0 },
                Some(identity),
            ),
            (DocumentState::Destination { uri: uri.clone() }, None),
        ] {
            assert!(
                documents
                    .insert_recovered("other", 2, state, identity)
                    .is_none()
            );
        }
        assert_eq!(documents.documents().count(), 1);
    }

    #[test]
    fn stale_persistence_completion_cannot_change_document_state() {
        let uri = uri("mem://workspace/notes.txt");
        let mut documents = DocumentCollection::new();
        let id = documents
            .insert_persisted("notes.txt", 1u32, uri.clone(), 0, version(1))
            .id();

        assert!(documents.begin_persistence(id, &2).is_none());
        let stale = documents.begin_persistence(id, &1).unwrap();
        let current = documents.begin_persistence(id, &1).unwrap();
        let finish = |documents: &mut DocumentCollection<u32>, id, capture| {
            documents.complete_persistence(
                id,
                &1,
                capture,
                ("notes.txt", uri.clone()),
                (version(2), 1),
            )
        };
        assert_eq!(finish(&mut documents, id, &stale), None);
        assert_eq!(
            finish(&mut documents, DocumentId::new(u64::MAX), &current),
            None
        );
        assert_eq!(
            documents.get(id).unwrap().state().persisted_revision(),
            Some(0)
        );
        assert_eq!(finish(&mut documents, id, &current), Some(false));
        assert_eq!(
            documents.get(id).unwrap().state().persisted_revision(),
            Some(1)
        );
    }

    #[test]
    fn save_as_retargets_resource_identity_only_on_a_current_completion() {
        let old_uri = uri("mem://workspace/old.txt");
        let new_uri = uri("mem://workspace/new.txt");
        let mut documents = DocumentCollection::new();
        let id = documents
            .insert_persisted("old.txt", 1u32, old_uri.clone(), 0, version(1))
            .id();
        let identity = documents.get(id).unwrap().identity();
        let capture = documents.begin_persistence(id, &1).unwrap();

        assert_eq!(
            documents.complete_persistence(
                id,
                &1,
                &capture,
                ("new.txt", new_uri.clone()),
                (version(2), 0)
            ),
            Some(true)
        );
        assert_eq!(documents.document_for_resource(&old_uri), None);
        assert_eq!(documents.document_for_resource(&new_uri), Some(id));
        assert_eq!(documents.get(id).unwrap().title(), "new.txt");
        assert_eq!(documents.get(id).unwrap().identity(), identity);
    }

    #[test]
    fn a_changed_mark_is_raised_and_asked_once_per_version() {
        let mut documents = DocumentCollection::new();
        let id = documents
            .insert_persisted("a.txt", 1u32, uri("mem://w/a.txt"), 0, version(1))
            .id();
        assert!(!documents.take_prompt(id));

        assert!(documents.mark_changed(id, version(2)));
        assert!(!documents.mark_changed(id, version(2)));
        assert!(documents.take_prompt(id));
        assert!(!documents.take_prompt(id));
        assert!(
            !documents.mark_changed(id, version(2)),
            "a kept version stays kept"
        );
        assert!(documents.mark_changed(id, version(3)));
        assert!(documents.take_prompt(id));
    }

    #[test]
    fn rearming_asks_again_only_while_the_mark_stands() {
        let mut documents = DocumentCollection::new();
        let id = documents
            .insert_persisted("a.txt", 1u32, uri("mem://w/a.txt"), 0, version(1))
            .id();
        documents.rearm_prompt(id);
        assert!(!documents.take_prompt(id), "nothing is marked");

        documents.mark_changed(id, version(2));
        assert!(documents.take_prompt(id));
        documents.rearm_prompt(id);
        assert!(documents.take_prompt(id));
        assert!(!documents.take_prompt(id));
    }

    #[test]
    fn persistence_clears_the_mark() {
        let mut documents = DocumentCollection::new();
        let id = documents
            .insert_persisted("a.txt", 1u32, uri("mem://w/a.txt"), 0, version(1))
            .id();
        documents.mark_changed(id, version(2));
        let capture = documents.begin_persistence(id, &1).unwrap();
        documents.complete_persistence(
            id,
            &1,
            &capture,
            ("a.txt", uri("mem://w/a.txt")),
            (version(2), 0),
        );
        assert!(documents.get(id).unwrap().external_change().is_none());
    }

    #[test]
    fn a_deleted_file_makes_the_document_a_destination_until_it_is_saved() {
        let mut documents = DocumentCollection::new();
        let file = uri("mem://w/a.txt");
        let id = documents
            .insert_persisted("a.txt", 1u32, file.clone(), 0, version(1))
            .id();
        assert!(documents.mark_deleted(id));
        let document = documents.get(id).unwrap();
        assert!(matches!(
            document.state(),
            DocumentState::Destination { .. }
        ));
        assert_eq!(document.external_change(), Some(&ExternalChange::Deleted));
        assert_eq!(documents.document_for_resource(&file), Some(id));
        assert!(!documents.mark_deleted(id));

        assert!(
            documents.mark_changed(id, version(5)),
            "a reappeared file is news"
        );
        let capture = documents.begin_persistence(id, &1).unwrap();
        documents.complete_persistence(id, &1, &capture, ("a.txt", file), (version(6), 0));
        assert!(documents.get(id).unwrap().external_change().is_none());
    }

    fn opened(documents: &mut DocumentCollection<u32>, model: u32, text: &str) -> DocumentId {
        documents
            .insert_persisted(text, model, uri(&format!("mem://w/{text}")), 0, version(1))
            .id()
    }

    fn title(uri: &ResourceUri) -> Arc<str> {
        uri.to_string().rsplit('/').next().unwrap().into()
    }

    #[test]
    fn a_moved_tree_takes_its_open_documents_along() {
        let mut documents = DocumentCollection::new();
        let file = opened(&mut documents, 1, "dir/a.txt");
        let nested = opened(&mut documents, 2, "dir/sub/b.txt");
        let sibling = opened(&mut documents, 3, "dir2/c.txt");
        let unrelated = opened(&mut documents, 4, "other.txt");
        let untitled = documents.insert_untitled("Untitled", 5, 0);
        let identity = documents.get(file).unwrap().identity();

        let moved = documents.relocate(&uri("mem://w/dir"), &uri("mem://w/x/new"), title);

        assert_eq!(moved, vec![file, nested]);
        let document = documents.get(file).unwrap();
        assert_eq!(document.resource_uri(), Some(&uri("mem://w/x/new/a.txt")));
        assert_eq!(document.title(), "a.txt");
        assert_eq!(document.identity(), identity);
        assert_eq!(document.model(), &1);
        assert_eq!(document.state().persisted_version(), Some(&version(1)));
        assert_eq!(
            documents.document_for_resource(&uri("mem://w/x/new/sub/b.txt")),
            Some(nested)
        );
        assert_eq!(
            documents.document_for_resource(&uri("mem://w/dir/a.txt")),
            None
        );
        assert_eq!(
            documents.get(sibling).unwrap().resource_uri(),
            Some(&uri("mem://w/dir2/c.txt"))
        );
        assert_eq!(
            documents.get(unrelated).unwrap().resource_uri(),
            Some(&uri("mem://w/other.txt"))
        );
        assert_eq!(documents.get(untitled).unwrap().resource_uri(), None);
    }

    #[test]
    fn relocation_skips_deleted_documents_and_taken_destinations() {
        let mut documents = DocumentCollection::new();
        let gone = opened(&mut documents, 1, "dir/gone.txt");
        assert!(documents.mark_deleted(gone));
        let owner = documents
            .insert_destination("a.txt", 2, uri("mem://w/new/a.txt"))
            .id();
        let blocked = opened(&mut documents, 3, "dir/a.txt");

        let moved = documents.relocate(&uri("mem://w/dir"), &uri("mem://w/new"), title);

        assert!(moved.is_empty());
        assert_eq!(
            documents.document_for_resource(&uri("mem://w/dir/a.txt")),
            Some(blocked)
        );
        assert_eq!(
            documents.document_for_resource(&uri("mem://w/new/a.txt")),
            Some(owner)
        );
        assert_eq!(
            documents.get(gone).unwrap().resource_uri(),
            Some(&uri("mem://w/dir/gone.txt"))
        );
    }

    #[test]
    fn deletion_marks_the_documents_at_or_under_a_uri() {
        let mut documents = DocumentCollection::new();
        let file = opened(&mut documents, 1, "dir/a.txt");
        let nested = opened(&mut documents, 2, "dir/sub/b.txt");
        let sibling = opened(&mut documents, 3, "dir2/c.txt");
        let already = opened(&mut documents, 4, "dir/d.txt");
        assert!(documents.mark_deleted(already));

        let deleted = documents.mark_deleted_under(&uri("mem://w/dir"));

        assert_eq!(deleted, vec![file, nested]);
        for id in [file, nested] {
            let document = documents.get(id).unwrap();
            assert!(matches!(
                document.state(),
                DocumentState::Destination { .. }
            ));
            assert_eq!(document.external_change(), Some(&ExternalChange::Deleted));
        }
        assert!(matches!(
            documents.get(sibling).unwrap().state(),
            DocumentState::Persisted { .. }
        ));
    }
}
