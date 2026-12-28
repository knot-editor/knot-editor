use super::*;

fn open_store(path: &std::path::Path) -> RecoveryStore {
    RecoveryStore::open(path.to_owned())
}

fn automatic(store: &RecoveryStore, id: uuid::Uuid) -> Option<StoredSnapshot> {
    store
        .snapshot(SnapshotKind::Automatic, &id.to_string())
        .unwrap()
}

fn submit(store: &RecoveryStore, draft: SnapshotDraft) {
    store.submit_automatic(draft, Instant::now());
}

fn draft(document_id: uuid::Uuid, text: &str) -> SnapshotDraft {
    SnapshotDraft {
        document_id,
        title: "Untitled".into(),
        resource_uri: None,
        state: SnapshotState::Untitled,
        provider_version: None,
        text: text.into(),
        captured_at_ms: 1,
    }
}

#[test]
fn automatic_captures_survive_database_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("recovery.sqlite3");
    let id = uuid::Uuid::new_v4();
    let store = open_store(&path);
    assert!(!path.exists());
    submit(&store, draft(id, "unsaved"));
    store.flush().unwrap();
    assert!(path.exists());
    drop(store);
    let reopened = open_store(&path);
    let stored = automatic(&reopened, id).unwrap();
    assert_eq!(stored.text, "unsaved");
    assert_eq!(stored.kind, SnapshotKind::Automatic);
    assert_eq!(stored.state, SnapshotState::Untitled);
    assert_eq!(reopened.last_error(), None);
}

#[test]
fn coalesced_captures_persist_only_the_latest() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("recovery.sqlite3");
    let id = uuid::Uuid::new_v4();
    let store = open_store(&path);
    submit(&store, draft(id, "first"));
    submit(&store, draft(id, "second"));
    store.flush().unwrap();
    assert_eq!(automatic(&open_store(&path), id).unwrap().text, "second");
}

#[test]
fn identical_captures_skip_writes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("recovery.sqlite3");
    let id = uuid::Uuid::new_v4();
    let store = open_store(&path);
    submit(&store, draft(id, "same"));
    store.flush().unwrap();
    // Another connection sees `data_version` change whenever the store commits.
    let probe = Connection::open(&path).unwrap();
    let data_version = || {
        probe
            .query_row("PRAGMA data_version", [], |row| row.get::<_, i64>(0))
            .unwrap()
    };
    let written = data_version();
    submit(&store, draft(id, "same"));
    store.flush().unwrap();
    assert_eq!(data_version(), written);
}

#[test]
fn retiring_a_document_removes_its_automatic_row() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("recovery.sqlite3");
    let id = uuid::Uuid::new_v4();
    let store = open_store(&path);
    submit(&store, draft(id, "discarded"));
    store.flush().unwrap();
    assert!(automatic(&open_store(&path), id).is_some());
    store.retire_automatic(id, Instant::now());
    store.flush().unwrap();
    assert!(automatic(&open_store(&path), id).is_none());
}

#[test]
fn retained_rows_are_immutable_and_survive_automatic_captures() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("recovery.sqlite3");
    let id = uuid::Uuid::new_v4();
    let store = open_store(&path);
    assert!(
        store
            .retain("owner", "retained-1", &draft(id, "checkpoint"))
            .unwrap()
            .is_some()
    );
    // Reusing the same opaque key never overwrites the immutable capture.
    assert!(
        store
            .retain("owner", "retained-1", &draft(id, "newer"))
            .unwrap()
            .is_none()
    );
    // A later automatic capture is a separate role and does not replace it.
    submit(&store, draft(id, "automatic"));
    store.flush().unwrap();
    let snapshots = open_store(&path).snapshots().unwrap();
    let retained: Vec<_> = snapshots
        .iter()
        .filter(|snapshot| snapshot.kind == SnapshotKind::Retained)
        .collect();
    assert_eq!(retained.len(), 1);
    assert_eq!(retained[0].text, "checkpoint");
    let protection = snapshots
        .iter()
        .find(|snapshot| snapshot.kind == SnapshotKind::Automatic)
        .unwrap();
    assert_eq!(protection.text, "automatic");
    assert!(store.release("owner", "retained-1").unwrap());
    assert!(
        open_store(&path)
            .snapshots()
            .unwrap()
            .iter()
            .all(|snapshot| snapshot.kind != SnapshotKind::Retained)
    );
    // Releasing does not touch the automatic protection.
    assert_eq!(automatic(&open_store(&path), id).unwrap().text, "automatic");
}

#[test]
fn discard_removes_either_role_and_transfer_moves_protection_atomically() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("recovery.sqlite3");
    let orphan = uuid::Uuid::new_v4();
    let store = open_store(&path);
    submit(&store, draft(orphan, "orphan"));
    store.flush().unwrap();
    assert!(
        store
            .retain("owner", "kept", &draft(orphan, "kept"))
            .unwrap()
            .is_some()
    );

    let copy = draft(uuid::Uuid::new_v4(), "orphan");
    store.transfer_automatic(orphan, &copy).unwrap();
    let reopened = open_store(&path);
    assert!(automatic(&reopened, orphan).is_none());
    assert_eq!(
        automatic(&reopened, copy.document_id).unwrap().text,
        "orphan"
    );
    // The retained capture of the same document is a separate role.
    assert!(
        reopened
            .snapshot(SnapshotKind::Retained, "kept")
            .unwrap()
            .is_some()
    );

    assert!(store.discard(SnapshotKind::Retained, "kept").unwrap());
    assert!(
        store
            .discard(SnapshotKind::Automatic, &copy.document_id.to_string())
            .unwrap()
    );
    assert!(
        !store
            .discard(SnapshotKind::Automatic, &copy.document_id.to_string())
            .unwrap()
    );
    assert!(open_store(&path).snapshots().unwrap().is_empty());
}

#[test]
fn incompatible_or_corrupt_databases_are_preserved() {
    let dir = tempfile::tempdir().unwrap();
    let future = dir.path().join("future.sqlite3");
    let connection = Connection::open(&future).unwrap();
    connection.execute_batch(SCHEMA).unwrap();
    connection
        .pragma_update(None, "application_id", APPLICATION_ID)
        .unwrap();
    connection.pragma_update(None, "user_version", 999).unwrap();
    drop(connection);
    let store = open_store(&future);
    submit(&store, draft(uuid::Uuid::new_v4(), "kept"));
    assert!(store.flush().is_err());
    assert!(store.last_error().is_some());
    // The incompatible database is preserved, not replaced.
    let connection = Connection::open(&future).unwrap();
    let version: i64 = connection
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap();
    assert_eq!(version, 999);
    drop(connection);

    let corrupt = dir.path().join("corrupt.sqlite3");
    std::fs::write(&corrupt, "not a database").unwrap();
    let store = open_store(&corrupt);
    submit(&store, draft(uuid::Uuid::new_v4(), "kept"));
    assert!(store.flush().is_err());
    assert_eq!(std::fs::read(&corrupt).unwrap(), b"not a database");
}

#[test]
fn interrupted_capture_leaves_the_previous_row_durable() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("recovery.sqlite3");
    let id = uuid::Uuid::new_v4();
    let store = open_store(&path);
    submit(&store, draft(id, "durable"));
    store.flush().unwrap();
    // A newer capture is still inside its debounce window when the process
    // disappears; the durable row is the previously committed one.
    submit(&store, draft(id, "in flight"));
    drop(store);
    assert_eq!(automatic(&open_store(&path), id).unwrap().text, "durable");
    // The next capture commits the new text.
    let reopened = open_store(&path);
    submit(&reopened, draft(id, "in flight"));
    reopened.flush().unwrap();
    assert_eq!(automatic(&open_store(&path), id).unwrap().text, "in flight");
}

#[test]
fn write_failure_keeps_the_capture_and_reports() {
    let dir = tempfile::tempdir().unwrap();
    let blocker = dir.path().join("blocker");
    std::fs::write(&blocker, "not a directory").unwrap();
    let path = blocker.join("recovery.sqlite3");
    let store = open_store(&path);
    submit(&store, draft(uuid::Uuid::new_v4(), "unsaved"));
    assert!(store.flush().is_err());
    assert!(store.last_error().is_some());
    // Nothing durable was written and the pending capture is retained for a
    // later retry; editing is never blocked by the failure.
    assert!(!path.exists());
}

#[test]
fn a_burst_writes_only_its_latest_capture_within_the_maximum_interval() {
    let store = RecoveryStore::in_memory();
    let id = uuid::Uuid::new_v4();
    let start = Instant::now();
    let first = store.submit_automatic(draft(id, "first"), start).unwrap();
    assert_eq!(first.delay(), SETTLE);
    // An identical capture leaves the scheduled write in place.
    assert!(store.submit_automatic(draft(id, "first"), start).is_none());
    // A change well after the burst began is capped by the interval.
    let late = start + MAX_INTERVAL - SETTLE / 2;
    let last = store.submit_automatic(draft(id, "last"), late).unwrap();
    assert_eq!(last.delay(), SETTLE / 2);

    first.run(late);
    assert!(automatic(&store, id).is_none());
    last.run(start + MAX_INTERVAL);
    assert_eq!(automatic(&store, id).unwrap().text, "last");

    // The committed capture ended the burst.
    let next = start + MAX_INTERVAL * 2;
    let write = store.submit_automatic(draft(id, "next"), next).unwrap();
    assert_eq!(write.delay(), SETTLE);
}

#[test]
fn retiring_is_immediate_and_supersedes_a_pending_capture() {
    let store = RecoveryStore::in_memory();
    let id = uuid::Uuid::new_v4();
    let now = Instant::now();
    let capture = store.submit_automatic(draft(id, "text"), now).unwrap();
    let retire = store.retire_automatic(id, now).unwrap();
    assert_eq!(retire.delay(), Duration::ZERO);
    retire.run(now);
    capture.run(now + SETTLE);
    assert!(automatic(&store, id).is_none());
    assert!(store.retire_automatic(id, now).is_none());
}

/// A store whose directory cannot be created until the returned file is removed.
fn blocked_store(dir: &std::path::Path) -> (RecoveryStore, PathBuf) {
    let blocker = dir.join("blocker");
    std::fs::write(&blocker, "").unwrap();
    (open_store(&blocker.join("recovery.sqlite3")), blocker)
}

#[test]
fn a_failed_write_is_retried_by_a_flush() {
    let dir = tempfile::tempdir().unwrap();
    let (store, blocker) = blocked_store(dir.path());
    let id = uuid::Uuid::new_v4();
    let now = Instant::now();
    let write = store.submit_automatic(draft(id, "kept"), now).unwrap();
    write.run(now + SETTLE);
    assert!(store.last_error().is_some());

    std::fs::remove_file(blocker).unwrap();
    store.flush().unwrap();
    assert_eq!(store.last_error(), None);
    assert_eq!(automatic(&store, id).unwrap().text, "kept");
}

#[test]
fn a_failed_write_is_replaced_by_the_next_capture() {
    let dir = tempfile::tempdir().unwrap();
    let (store, blocker) = blocked_store(dir.path());
    let id = uuid::Uuid::new_v4();
    let now = Instant::now();
    let write = store.submit_automatic(draft(id, "old"), now).unwrap();
    // The failure starts a new burst, so the retry settles as usual.
    let failed = now + MAX_INTERVAL;
    write.run(failed);
    let retry = store.submit_automatic(draft(id, "new"), failed).unwrap();
    assert_eq!(retry.delay(), SETTLE);

    std::fs::remove_file(blocker).unwrap();
    retry.run(failed + SETTLE);
    assert_eq!(store.last_error(), None);
    assert_eq!(automatic(&store, id).unwrap().text, "new");
}

#[test]
fn a_capture_made_while_a_write_fails_keeps_its_own_write() {
    let dir = tempfile::tempdir().unwrap();
    let (store, blocker) = blocked_store(dir.path());
    let id = uuid::Uuid::new_v4();
    let now = Instant::now();
    let write = store.submit_automatic(draft(id, "old"), now).unwrap();

    // Holding the connection stops the write between taking its capture and failing.
    let connection = store.inner.database.connection.lock().unwrap();
    let failing = std::thread::spawn(move || write.run(now + SETTLE));
    while store.inner.state.lock().unwrap().pending.contains_key(&id) {
        std::thread::yield_now();
    }
    let newer = store
        .submit_automatic(draft(id, "newer"), now + SETTLE)
        .unwrap();
    drop(connection);
    failing.join().unwrap();
    assert!(store.last_error().is_some());

    std::fs::remove_file(blocker).unwrap();
    newer.run(now + SETTLE * 2);
    assert_eq!(automatic(&store, id).unwrap().text, "newer");
}
