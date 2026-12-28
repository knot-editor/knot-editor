//! Unsaved-document recovery: snapshot storage here, and the choices made while
//! restoring in [`restore`].
//!
//! The store is one `recovery.sqlite3` beside the application state database.
//! It holds a versioned `snapshots` table with two retention roles:
//! `automatic` rows are the replaceable protection for a live dirty document
//! (one row per document UUID), and `retained` rows are immutable checkpoints
//! owned by a suspended window or another extension owner.
//!
//! Each document coalesces its captures through a trailing-edge debounce and
//! fires at least every five seconds while typing continues. The runtime that
//! waits out the debounce and runs writes off the foreground belongs to the
//! caller: [`RecoveryStore::submit_automatic`] returns the write to schedule,
//! and every other operation blocks on SQLite. Every fired capture is written
//! and committed with `FULL` synchronization before it is considered accepted,
//! so the advertised crash-loss window is the cadence itself. A failed write
//! records the error and leaves the capture pending for a later retry.
//!
//! A missing, corrupt, or incompatible database is preserved and reported; it
//! is never replaced.

use std::{
    collections::HashMap,
    hash::{Hash, Hasher},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use anyhow::{Context as _, ensure};
use rusqlite::{Connection, OpenFlags, params, types::ToSql};

pub mod restore;

const RECOVERY_VERSION: u32 = 1;
const APPLICATION_ID: i64 = 0x4b4e5254;

const SCHEMA: &str = "CREATE TABLE snapshots(\
kind TEXT NOT NULL CHECK(kind IN ('automatic','retained')),\
capture_key TEXT NOT NULL,\
owner TEXT,\
document_id TEXT NOT NULL,\
title TEXT NOT NULL,\
resource_uri TEXT,\
state TEXT NOT NULL CHECK(state IN ('untitled','destination','persisted')),\
provider_version BLOB,\
generation INTEGER NOT NULL,\
captured_at INTEGER NOT NULL,\
text TEXT NOT NULL,\
PRIMARY KEY(kind, capture_key)) STRICT";

/// Trailing-edge settle delay: a capture fires this long after edits stop.
pub const SETTLE: Duration = Duration::from_millis(1000);
/// Upper bound on a continuous typing burst without a durable capture.
const MAX_INTERVAL: Duration = Duration::from_millis(5000);

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum SnapshotKind {
    Automatic,
    Retained,
}

impl SnapshotKind {
    fn as_column(self) -> &'static str {
        match self {
            Self::Automatic => "automatic",
            Self::Retained => "retained",
        }
    }

    fn from_column(value: &str) -> Option<Self> {
        match value {
            "automatic" => Some(Self::Automatic),
            "retained" => Some(Self::Retained),
            _ => None,
        }
    }
}

/// The persistence relationship captured for a document.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum SnapshotState {
    Untitled,
    Destination,
    Persisted,
}

impl SnapshotState {
    fn as_column(self) -> &'static str {
        match self {
            Self::Untitled => "untitled",
            Self::Destination => "destination",
            Self::Persisted => "persisted",
        }
    }

    fn from_column(value: &str) -> Option<Self> {
        match value {
            "untitled" => Some(Self::Untitled),
            "destination" => Some(Self::Destination),
            "persisted" => Some(Self::Persisted),
            _ => None,
        }
    }
}

/// Foreground-copied snapshot content ready to be written.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct SnapshotDraft {
    pub document_id: uuid::Uuid,
    pub title: String,
    pub resource_uri: Option<String>,
    pub state: SnapshotState,
    pub provider_version: Option<Vec<u8>>,
    pub text: String,
    pub captured_at_ms: i64,
}

impl SnapshotDraft {
    /// Content identity used to skip identical captures. The capture timestamp
    /// is deliberately excluded: it records when a snapshot was taken, not what
    /// it contains.
    fn digest(&self) -> u64 {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        self.document_id.hash(&mut hasher);
        self.title.hash(&mut hasher);
        self.resource_uri.hash(&mut hasher);
        self.state.hash(&mut hasher);
        self.provider_version.hash(&mut hasher);
        self.text.hash(&mut hasher);
        hasher.finish()
    }
}

/// One durable snapshot row.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StoredSnapshot {
    pub kind: SnapshotKind,
    pub capture_key: String,
    pub owner: Option<String>,
    pub document_id: uuid::Uuid,
    pub title: String,
    pub resource_uri: Option<String>,
    pub state: SnapshotState,
    pub provider_version: Option<Vec<u8>>,
    pub generation: u64,
    pub captured_at_ms: i64,
    pub text: String,
}

#[derive(Clone, Debug)]
enum Intent {
    Write(SnapshotDraft),
    Delete(uuid::Uuid),
}

impl Intent {
    fn matches(&self, other: &Intent) -> bool {
        match (self, other) {
            (Intent::Write(left), Intent::Write(right)) => left.digest() == right.digest(),
            (Intent::Delete(left), Intent::Delete(right)) => left == right,
            _ => false,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Applied {
    Written(u64),
    Deleted,
}

fn applied_for(intent: &Intent) -> Applied {
    match intent {
        Intent::Write(draft) => Applied::Written(draft.digest()),
        Intent::Delete(_) => Applied::Deleted,
    }
}

struct Pending {
    intent: Intent,
    token: u64,
    burst_start: Instant,
}

/// A lazily opened, serialized connection to the recovery database.
struct Database {
    path: PathBuf,
    connection: Mutex<Option<Connection>>,
    next_generation: AtomicU64,
}

impl Database {
    fn new(path: PathBuf) -> Self {
        Self {
            path,
            connection: Mutex::new(None),
            next_generation: AtomicU64::new(0),
        }
    }

    fn run<T>(&self, work: impl FnOnce(&mut Connection) -> anyhow::Result<T>) -> anyhow::Result<T> {
        let mut connection = self.connection.lock().unwrap();
        if connection.is_none() {
            *connection = Some(self.open()?);
        }
        work(connection.as_mut().unwrap())
    }

    fn allocate_generation(&self) -> u64 {
        self.next_generation.fetch_add(1, Ordering::Relaxed) + 1
    }

    fn open(&self) -> anyhow::Result<Connection> {
        if let Some(parent) = self.path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        let mut connection = Connection::open_with_flags(
            &self.path,
            OpenFlags::SQLITE_OPEN_READ_WRITE
                | OpenFlags::SQLITE_OPEN_CREATE
                | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .with_context(|| format!("open recovery database {}", self.path.display()))?;
        connection.busy_timeout(Duration::from_secs(5))?;
        connection.pragma_update(None, "synchronous", "FULL")?;
        let transaction = connection.transaction()?;
        let version: i64 = transaction.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        let application: i64 =
            transaction.query_row("PRAGMA application_id", [], |row| row.get(0))?;
        let objects: Vec<(String, String)> = transaction
            .prepare(
                "SELECT name, sql FROM sqlite_schema WHERE name NOT GLOB 'sqlite_*' ORDER BY name",
            )?
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<Result<_, _>>()?;
        if version == 0 && application == 0 && objects.is_empty() {
            transaction.execute_batch(SCHEMA)?;
            transaction.pragma_update(None, "application_id", APPLICATION_ID)?;
            transaction.pragma_update(None, "user_version", RECOVERY_VERSION)?;
        } else {
            ensure!(
                version == RECOVERY_VERSION as i64
                    && application == APPLICATION_ID
                    && objects == [("snapshots".to_owned(), SCHEMA.to_owned())],
                "unsupported recovery schema (application {application}, version {version})"
            );
        }
        let maximum: i64 = transaction.query_row(
            "SELECT COALESCE(MAX(generation), 0) FROM snapshots",
            [],
            |row| row.get(0),
        )?;
        transaction.commit()?;
        // Ordinary rollback journaling and FULL synchronization make success a durable commit.
        connection.pragma_update(None, "journal_mode", "DELETE")?;
        self.next_generation
            .fetch_max(maximum as u64, Ordering::Relaxed);
        Ok(connection)
    }
}

#[derive(Default)]
struct StoreState {
    last_error: Option<String>,
    pending: HashMap<uuid::Uuid, Pending>,
    applied: HashMap<uuid::Uuid, Applied>,
    next_token: u64,
}

struct Inner {
    database: Database,
    state: Mutex<StoreState>,
}

/// Shared handle to the recovery database.
#[derive(Clone)]
pub struct RecoveryStore {
    inner: Arc<Inner>,
}

impl RecoveryStore {
    /// Performs no I/O: the database opens on the first operation.
    pub fn open(path: PathBuf) -> Self {
        Self {
            inner: Arc::new(Inner {
                database: Database::new(path),
                state: Mutex::default(),
            }),
        }
    }

    /// A store that lives only as long as this value, for tests that need
    /// no file.
    #[cfg(any(test, feature = "test-support"))]
    pub fn in_memory() -> Self {
        Self::open(crate::state_database::IN_MEMORY.into())
    }

    pub fn last_error(&self) -> Option<String> {
        self.inner.state.lock().unwrap().last_error.clone()
    }

    /// Replace the automatic protection for a dirty document. Returns the
    /// debounced write to schedule, or `None` for an identical capture.
    pub fn submit_automatic(&self, draft: SnapshotDraft, now: Instant) -> Option<CaptureWrite> {
        self.schedule(draft.document_id, Intent::Write(draft), now)
    }

    /// Retire the automatic protection for a document that is no longer dirty.
    /// Returns the write to schedule, or `None` when it is already retired.
    pub fn retire_automatic(&self, document_id: uuid::Uuid, now: Instant) -> Option<CaptureWrite> {
        self.schedule(document_id, Intent::Delete(document_id), now)
    }

    /// Retain an immutable checkpoint under an opaque capture key. Returns the
    /// row's generation once it is durably committed, or `None` when the key
    /// already exists.
    pub fn retain(
        &self,
        owner: &str,
        capture_key: &str,
        draft: &SnapshotDraft,
    ) -> Result<Option<u64>, String> {
        self.run(|connection| {
            let generation = self.inner.database.allocate_generation();
            Ok(
                write_retained(connection, owner, capture_key, draft, generation)?
                    .then_some(generation),
            )
        })
    }

    /// Release a retained checkpoint. Automatic rows are never affected.
    pub fn release(&self, owner: &str, capture_key: &str) -> Result<bool, String> {
        self.run(|connection| {
            let removed = connection.execute(
                "DELETE FROM snapshots WHERE kind = 'retained' AND owner = ?1 AND capture_key = ?2",
                params![owner, capture_key],
            )?;
            Ok(removed > 0)
        })
    }

    /// Write every capture still inside its debounce window. Every capture is
    /// attempted; the last failure is reported.
    pub fn flush(&self) -> Result<(), String> {
        let ids: Vec<uuid::Uuid> = {
            let state = self.inner.state.lock().unwrap();
            state.pending.keys().copied().collect()
        };
        let mut outcome = Ok(());
        for id in ids {
            let next = {
                let state = self.inner.state.lock().unwrap();
                state
                    .pending
                    .get(&id)
                    .map(|pending| (pending.intent.clone(), pending.token))
            };
            let Some((intent, token)) = next else {
                continue;
            };
            let result = self.run(|connection| apply(connection, &self.inner.database, &intent));
            let mut state = self.inner.state.lock().unwrap();
            match result {
                Ok(()) => {
                    if state.pending.get(&id).map(|pending| pending.token) == Some(token) {
                        state.pending.remove(&id);
                    }
                    state.applied.insert(id, applied_for(&intent));
                    state.last_error = None;
                }
                // The failed intent stays pending for a later capture or flush;
                // a damaged database must not block the quit path.
                Err(message) => {
                    state.last_error = Some(message.clone());
                    outcome = Err(message);
                }
            }
        }
        outcome
    }

    /// Read one snapshot by its retention role and capture key.
    pub fn snapshot(
        &self,
        kind: SnapshotKind,
        capture_key: &str,
    ) -> Result<Option<StoredSnapshot>, String> {
        self.run(|connection| {
            read_rows(
                connection,
                "SELECT kind, capture_key, owner, document_id, title, resource_uri, state, \
                 provider_version, generation, captured_at, text FROM snapshots \
                 WHERE kind = ?1 AND capture_key = ?2",
                &[&kind.as_column(), &capture_key],
            )
            .map(|mut rows| rows.pop())
        })
    }

    /// Every stored snapshot, newest capture first.
    pub fn snapshots(&self) -> Result<Vec<StoredSnapshot>, String> {
        self.run(|connection| {
            read_rows(
                connection,
                "SELECT kind, capture_key, owner, document_id, title, resource_uri, state, \
                 provider_version, generation, captured_at, text FROM snapshots \
                 ORDER BY captured_at DESC, generation DESC",
                &[],
            )
        })
    }

    /// One owner's retained checkpoints, newest capture first.
    pub fn retained(&self, owner: &str) -> Result<Vec<StoredSnapshot>, String> {
        self.run(|connection| {
            read_rows(
                connection,
                "SELECT kind, capture_key, owner, document_id, title, resource_uri, state, \
                 provider_version, generation, captured_at, text FROM snapshots \
                 WHERE kind = 'retained' AND owner = ?1 \
                 ORDER BY captured_at DESC, generation DESC",
                &[&owner],
            )
        })
    }

    /// Explicitly discard one snapshot of either role. Returns `false` when the
    /// snapshot no longer exists.
    pub fn discard(&self, kind: SnapshotKind, capture_key: &str) -> Result<bool, String> {
        let removed = self.run(|connection| {
            Ok(connection.execute(
                "DELETE FROM snapshots WHERE kind = ?1 AND capture_key = ?2",
                params![kind.as_column(), capture_key],
            )? > 0)
        })?;
        if kind == SnapshotKind::Automatic
            && let Ok(document_id) = uuid::Uuid::parse_str(capture_key)
        {
            let mut state = self.inner.state.lock().unwrap();
            state.applied.remove(&document_id);
        }
        Ok(removed)
    }

    /// Move automatic protection to another document identity in one durable
    /// transaction, so the text is never unprotected between the two rows. A
    /// failure keeps the original row.
    pub fn transfer_automatic(
        &self,
        from: uuid::Uuid,
        draft: &SnapshotDraft,
    ) -> Result<(), String> {
        let result = self.run(|connection| {
            let generation = self.inner.database.allocate_generation();
            let transaction = connection.transaction()?;
            write_automatic(&transaction, draft, generation)?;
            transaction.execute(
                "DELETE FROM snapshots WHERE kind = 'automatic' AND capture_key = ?1",
                params![from.to_string()],
            )?;
            transaction.commit()?;
            Ok(())
        });
        let mut state = self.inner.state.lock().unwrap();
        match &result {
            Ok(()) => {
                state.applied.remove(&from);
                state
                    .applied
                    .insert(draft.document_id, Applied::Written(draft.digest()));
            }
            Err(message) => state.last_error = Some(message.clone()),
        }
        result
    }

    fn run<T>(&self, work: impl FnOnce(&mut Connection) -> anyhow::Result<T>) -> Result<T, String> {
        self.inner
            .database
            .run(work)
            .map_err(|error| format!("recovery: {error:#}"))
    }

    fn schedule(
        &self,
        document_id: uuid::Uuid,
        intent: Intent,
        now: Instant,
    ) -> Option<CaptureWrite> {
        let mut state = self.inner.state.lock().unwrap();
        if let Some(pending) = state.pending.get(&document_id) {
            if pending.intent.matches(&intent) {
                return None;
            }
        } else if state.applied.get(&document_id) == Some(&applied_for(&intent)) {
            return None;
        }
        let burst_start = state
            .pending
            .get(&document_id)
            .map(|pending| pending.burst_start)
            .unwrap_or(now);
        let delay = match intent {
            // Saving or discarding a document is a discrete event, not typing.
            Intent::Delete(_) => Duration::ZERO,
            Intent::Write(_) => next_due(now, burst_start).saturating_duration_since(now),
        };
        state.next_token = state.next_token.wrapping_add(1);
        let token = state.next_token;
        state.pending.insert(
            document_id,
            Pending {
                intent,
                token,
                burst_start,
            },
        );
        drop(state);
        Some(CaptureWrite {
            store: self.clone(),
            document_id,
            token,
            delay,
        })
    }
}

/// A coalesced capture waiting out its debounce.
pub struct CaptureWrite {
    store: RecoveryStore,
    document_id: uuid::Uuid,
    token: u64,
    delay: Duration,
}

impl CaptureWrite {
    /// How long to wait before [`run`](Self::run).
    pub fn delay(&self) -> Duration {
        self.delay
    }

    /// Commit the capture unless a newer one or a flush superseded it. `now`
    /// starts the burst of the retry that follows a failure.
    pub fn run(self, now: Instant) {
        let inner = &self.store.inner;
        let intent = {
            let mut state = inner.state.lock().unwrap();
            match state.pending.get(&self.document_id) {
                Some(pending) if pending.token == self.token => state
                    .pending
                    .remove(&self.document_id)
                    .map(|pending| pending.intent),
                _ => None,
            }
        };
        let Some(intent) = intent else {
            return;
        };
        let result = self
            .store
            .run(|connection| apply(connection, &inner.database, &intent));
        let mut state = inner.state.lock().unwrap();
        match result {
            Ok(()) => {
                state.applied.insert(self.document_id, applied_for(&intent));
                state.last_error = None;
            }
            Err(message) => {
                state.last_error = Some(message);
                // Keep the intent pending so a later capture or the quit flush
                // retries; a newer capture has its own scheduled write.
                state.pending.entry(self.document_id).or_insert(Pending {
                    intent,
                    token: self.token,
                    burst_start: now,
                });
            }
        }
    }
}

/// Earliest time a coalesced capture may fire: the settle delay after the latest
/// change, but never later than the maximum interval since the burst began.
fn next_due(now: Instant, burst_start: Instant) -> Instant {
    (now + SETTLE).min(burst_start + MAX_INTERVAL)
}

fn apply(connection: &Connection, database: &Database, intent: &Intent) -> anyhow::Result<()> {
    match intent {
        Intent::Write(draft) => {
            let generation = database.allocate_generation();
            write_automatic(connection, draft, generation)
        }
        Intent::Delete(document_id) => {
            connection.execute(
                "DELETE FROM snapshots WHERE kind = 'automatic' AND capture_key = ?1",
                params![document_id.to_string()],
            )?;
            Ok(())
        }
    }
}

fn write_automatic(
    connection: &Connection,
    draft: &SnapshotDraft,
    generation: u64,
) -> anyhow::Result<()> {
    let key = draft.document_id.to_string();
    connection.execute(
        "INSERT INTO snapshots(kind, capture_key, owner, document_id, title, resource_uri, state, \
         provider_version, generation, captured_at, text) \
         VALUES('automatic', ?1, NULL, ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8) \
         ON CONFLICT(kind, capture_key) DO UPDATE SET \
         owner = NULL, document_id = excluded.document_id, title = excluded.title, \
         resource_uri = excluded.resource_uri, state = excluded.state, \
         provider_version = excluded.provider_version, generation = excluded.generation, \
         captured_at = excluded.captured_at, text = excluded.text",
        params![
            key,
            draft.title,
            draft.resource_uri,
            draft.state.as_column(),
            draft.provider_version,
            generation as i64,
            draft.captured_at_ms,
            draft.text,
        ],
    )?;
    Ok(())
}

fn write_retained(
    connection: &Connection,
    owner: &str,
    capture_key: &str,
    draft: &SnapshotDraft,
    generation: u64,
) -> anyhow::Result<bool> {
    // Retained rows are immutable: an existing key is never overwritten.
    let inserted = connection.execute(
        "INSERT OR IGNORE INTO snapshots(kind, capture_key, owner, document_id, title, \
         resource_uri, state, provider_version, generation, captured_at, text) \
         VALUES('retained', ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            capture_key,
            owner,
            draft.document_id.to_string(),
            draft.title,
            draft.resource_uri,
            draft.state.as_column(),
            draft.provider_version,
            generation as i64,
            draft.captured_at_ms,
            draft.text,
        ],
    )?;
    Ok(inserted > 0)
}

fn read_rows(
    connection: &Connection,
    sql: &str,
    parameters: &[&dyn ToSql],
) -> anyhow::Result<Vec<StoredSnapshot>> {
    let mut statement = connection.prepare(sql)?;
    let rows = statement
        .query_map(parameters, |row| {
            let kind = row.get::<_, String>(0)?;
            let state = row.get::<_, String>(6)?;
            let document_id = row.get::<_, String>(3)?;
            Ok((
                kind,
                state,
                document_id,
                (
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, Option<String>>(5)?,
                    row.get::<_, Option<Vec<u8>>>(7)?,
                    row.get::<_, i64>(8)? as u64,
                    row.get::<_, i64>(9)?,
                    row.get::<_, String>(10)?,
                ),
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    rows.into_iter()
        .map(|(kind, state, document_id, rest)| {
            let document_id = uuid::Uuid::parse_str(&document_id)
                .map_err(|error| anyhow::anyhow!("invalid document identity: {error}"))?;
            let kind = SnapshotKind::from_column(&kind)
                .ok_or_else(|| anyhow::anyhow!("invalid snapshot kind: {kind}"))?;
            let state = SnapshotState::from_column(&state)
                .ok_or_else(|| anyhow::anyhow!("invalid snapshot state: {state}"))?;
            Ok(StoredSnapshot {
                kind,
                capture_key: rest.0,
                owner: rest.1,
                document_id,
                title: rest.2,
                resource_uri: rest.3,
                state,
                provider_version: rest.4,
                generation: rest.5,
                captured_at_ms: rest.6,
                text: rest.7,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests;
