//! The application state database: one SQLite file holding versioned JSON
//! records, one table each.
//!
//! [`StateDatabase`] owns a single connection, so writes from every record
//! are serialized and never contend for the file. A [`RecordStore`] is one
//! record's handle: its cached value updates synchronously on publish so
//! readers see it immediately, and SQLite writes follow with a trailing-edge
//! debounce. The runtime that waits out the debounce and runs writes off the
//! foreground belongs to the caller: [`RecordStore::publish`] returns the
//! write to schedule and [`StateDatabase::flush_job`] the work to run. A
//! failed write keeps the cache, records the error, and leaves the value
//! pending for a later retry. Missing, corrupt, or versioned-away records
//! read as absent without creating the database.
//!
//! A [`KeyedStore`] is the same for a table of many rows, one per string key,
//! each with a last-used time: all rows load once into a cache, and changes
//! are pending upserts and deletes written together.

use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{Arc, Mutex, Weak},
    time::Duration,
};

use rusqlite::{Connection, params};
use serde::{Serialize, de::DeserializeOwned};

const APPLICATION_ID: i64 = 0x4b4e4f54;

fn keyed_schema(table: &str) -> String {
    format!(
        "CREATE TABLE IF NOT EXISTS {table}(key TEXT PRIMARY KEY, version INTEGER NOT NULL, payload TEXT NOT NULL CHECK(json_valid(payload)), last_used INTEGER NOT NULL) STRICT"
    )
}

fn schema(table: &str) -> String {
    format!(
        "CREATE TABLE IF NOT EXISTS {table}(state INTEGER PRIMARY KEY CHECK(state = 0), version INTEGER NOT NULL, payload TEXT NOT NULL CHECK(json_valid(payload))) STRICT"
    )
}

/// A record whose pending value can be written by a database-wide flush.
pub trait PendingRecord: Send + Sync {
    fn generation(&self) -> u64;
    fn write_pending(&self) -> Result<(), String>;
}

struct Database {
    path: PathBuf,
    /// Opened on the first read of an existing file or the first write.
    connection: Mutex<Option<Connection>>,
    records: Mutex<Vec<Weak<dyn PendingRecord>>>,
}

/// SQLite's name for a private in-memory database, which lives as long as
/// its one connection.
pub const IN_MEMORY: &str = ":memory:";

/// Shared handle to the application state database.
#[derive(Clone)]
pub struct StateDatabase {
    inner: Arc<Database>,
}

impl StateDatabase {
    /// A database that lives only as long as this value, for tests that
    /// need no file.
    pub fn in_memory() -> Self {
        Self::open(IN_MEMORY.into())
    }

    pub fn open(path: PathBuf) -> Self {
        Self {
            inner: Arc::new(Database {
                path,
                connection: Mutex::new(None),
                records: Mutex::new(Vec::new()),
            }),
        }
    }

    /// Load one record synchronously and return its handle.
    pub fn record<T>(&self, table: &'static str, version: u32, debounce: Duration) -> RecordStore<T>
    where
        T: Clone + PartialEq + Serialize + DeserializeOwned + Send + 'static,
    {
        let current = self.read(table, version);
        let inner = Arc::new(Inner {
            database: self.clone(),
            table,
            version,
            debounce,
            state: Mutex::new(State {
                current,
                pending: None,
                generation: 0,
                last_error: None,
            }),
        });
        let pending: Arc<dyn PendingRecord> = inner.clone();
        let mut records = self.inner.records.lock().unwrap();
        records.retain(|record| record.strong_count() > 0);
        records.push(Arc::downgrade(&pending));
        RecordStore { inner }
    }

    /// Load every row of a keyed table synchronously and return its handle.
    /// Rows that are damaged or of another version read as absent.
    pub fn keyed<T>(&self, table: &'static str, version: u32, debounce: Duration) -> KeyedStore<T>
    where
        T: Clone + PartialEq + Serialize + DeserializeOwned + Send + 'static,
    {
        let rows = self.read_rows(table, version);
        let inner = Arc::new(KeyedInner {
            database: self.clone(),
            table,
            version,
            debounce,
            state: Mutex::new(KeyedState {
                rows,
                pending: BTreeMap::new(),
                generation: 0,
                last_error: None,
            }),
        });
        let pending: Arc<dyn PendingRecord> = inner.clone();
        let mut records = self.inner.records.lock().unwrap();
        records.retain(|record| record.strong_count() > 0);
        records.push(Arc::downgrade(&pending));
        KeyedStore { inner }
    }

    /// The write of every record's pending value, for the caller to run off
    /// the foreground. Every record is attempted; the first failure is
    /// reported.
    pub fn flush_job(&self) -> FlushJob {
        FlushJob(
            self.inner
                .records
                .lock()
                .unwrap()
                .iter()
                .filter_map(Weak::upgrade)
                .collect(),
        )
    }

    fn read<T: DeserializeOwned>(&self, table: &str, version: u32) -> Option<T> {
        let mut connection = self.inner.connection.lock().unwrap();
        if connection.is_none() {
            // Never create the database on read: a fresh install has no record,
            // and neither has an in-memory database before its first write.
            if !self.inner.path.is_file() {
                return None;
            }
            match Connection::open(&self.inner.path) {
                Ok(opened) => *connection = Some(opened),
                Err(error) => {
                    self.warn_read("open", &error);
                    return None;
                }
            }
        }
        let (stored, payload): (u32, String) = connection
            .as_ref()?
            .query_row(
                &format!("SELECT version, payload FROM {table} WHERE state = 0"),
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(|error| {
                if !matches!(error, rusqlite::Error::QueryReturnedNoRows) {
                    self.warn_read(table, &error);
                }
            })
            .ok()?;
        if stored != version {
            return None;
        }
        serde_json::from_str(&payload)
            .map_err(|error| self.warn_read(table, &error))
            .ok()
    }

    fn warn_read(&self, what: &str, error: &dyn std::fmt::Display) {
        tracing::warn!(
            target: "knot::state",
            "cannot read {what} from {}: {error}",
            self.inner.path.display()
        );
    }

    fn read_rows<T: DeserializeOwned>(
        &self,
        table: &str,
        version: u32,
    ) -> BTreeMap<String, (T, i64)> {
        let mut connection = self.inner.connection.lock().unwrap();
        if connection.is_none() {
            if !self.inner.path.is_file() {
                return BTreeMap::new();
            }
            match Connection::open(&self.inner.path) {
                Ok(opened) => *connection = Some(opened),
                Err(error) => {
                    self.warn_read("open", &error);
                    return BTreeMap::new();
                }
            }
        }
        let Some(connection) = connection.as_ref() else {
            return BTreeMap::new();
        };
        // A table missing from the file is normal: nothing was written yet.
        let Ok(mut statement) = connection.prepare(&format!(
            "SELECT key, payload, last_used FROM {table} WHERE version = ?1"
        )) else {
            return BTreeMap::new();
        };
        let rows = match statement.query_map(params![version], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
            ))
        }) {
            Ok(rows) => rows,
            Err(error) => {
                self.warn_read(table, &error);
                return BTreeMap::new();
            }
        };
        rows.filter_map(|row| row.map_err(|error| self.warn_read(table, &error)).ok())
            .filter_map(|(key, payload, last_used)| {
                let value = serde_json::from_str(&payload)
                    .map_err(|error| self.warn_read(&format!("{table} row {key}"), &error))
                    .ok()?;
                Some((key, (value, last_used)))
            })
            .collect()
    }

    /// Run `body` on the open connection with `schema` created, opening the
    /// file and its directory on the first write.
    fn with_writer(
        &self,
        table: &str,
        schema: &str,
        body: impl FnOnce(&Connection) -> rusqlite::Result<()>,
    ) -> Result<(), String> {
        let path = &self.inner.path;
        let failed = |error: &dyn std::fmt::Display| format!("{table} {}: {error}", path.display());
        let mut connection = self.inner.connection.lock().unwrap();
        if connection.is_none() {
            if let Some(parent) = path.parent()
                && !parent.as_os_str().is_empty()
            {
                std::fs::create_dir_all(parent).map_err(|error| failed(&error))?;
            }
            *connection = Some(Connection::open(path).map_err(|error| failed(&error))?);
        }
        let connection = connection.as_ref().expect("connection opened above");
        connection
            .execute_batch(&format!(
                "PRAGMA application_id = {APPLICATION_ID}; {schema}"
            ))
            .map_err(|error| failed(&error))?;
        body(connection).map_err(|error| failed(&error))
    }

    fn write_rows<T: Serialize>(
        &self,
        table: &str,
        version: u32,
        changes: &BTreeMap<String, Option<(T, i64)>>,
    ) -> Result<(), String> {
        self.with_writer(table, &keyed_schema(table), |connection| {
            let transaction = connection.unchecked_transaction()?;
            for (key, change) in changes {
                match change {
                    Some((value, last_used)) => {
                        let payload = serde_json::to_string(value).expect("records serialize");
                        transaction.execute(
                            &format!(
                                "INSERT INTO {table}(key, version, payload, last_used) VALUES (?1, ?2, ?3, ?4) \
                                 ON CONFLICT(key) DO UPDATE SET version = excluded.version, payload = excluded.payload, last_used = excluded.last_used"
                            ),
                            params![key, version, payload, last_used],
                        )?;
                    }
                    None => {
                        transaction
                            .execute(&format!("DELETE FROM {table} WHERE key = ?1"), params![key])?;
                    }
                }
            }
            transaction.commit()
        })
    }

    fn write(&self, table: &str, version: u32, payload: &str) -> Result<(), String> {
        self.with_writer(table, &schema(table), |connection| {
            connection
            .execute(
                &format!(
                    "INSERT INTO {table}(state, version, payload) VALUES (0, ?1, ?2) \
                     ON CONFLICT(state) DO UPDATE SET version = excluded.version, payload = excluded.payload"
                ),
                params![version, payload],
            )
            .map(drop)
        })
    }
}

struct State<T> {
    current: Option<T>,
    pending: Option<T>,
    generation: u64,
    last_error: Option<String>,
}

struct Inner<T> {
    database: StateDatabase,
    table: &'static str,
    version: u32,
    debounce: Duration,
    state: Mutex<State<T>>,
}

impl<T> Inner<T>
where
    T: Clone + Serialize + Send,
{
    fn commit(&self, value: T) -> Result<(), String> {
        let payload = serde_json::to_string(&value).expect("records serialize");
        match self.database.write(self.table, self.version, &payload) {
            Ok(()) => {
                self.state.lock().unwrap().last_error = None;
                Ok(())
            }
            Err(error) => {
                let mut state = self.state.lock().unwrap();
                state.last_error = Some(error.clone());
                // A newer publish keeps priority over the failed value.
                if state.pending.is_none() {
                    state.pending = Some(value);
                }
                Err(error)
            }
        }
    }
}

impl<T> PendingRecord for Inner<T>
where
    T: Clone + Serialize + Send,
{
    fn generation(&self) -> u64 {
        self.state.lock().unwrap().generation
    }

    fn write_pending(&self) -> Result<(), String> {
        let pending = self.state.lock().unwrap().pending.take();
        match pending {
            Some(value) => self.commit(value),
            None => Ok(()),
        }
    }
}

/// One record's handle in the [`StateDatabase`].
pub struct RecordStore<T> {
    inner: Arc<Inner<T>>,
}

impl<T> Clone for RecordStore<T> {
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
        }
    }
}

impl<T> RecordStore<T>
where
    T: Clone + PartialEq + Serialize + DeserializeOwned + Send + 'static,
{
    pub fn current(&self) -> Option<T> {
        self.inner.state.lock().unwrap().current.clone()
    }

    pub fn last_error(&self) -> Option<String> {
        self.inner.state.lock().unwrap().last_error.clone()
    }

    /// Replace the record. Returns the debounced write to schedule, or
    /// `None` when the value equals the current one.
    pub fn publish(&self, value: T) -> Option<DebouncedWrite> {
        let generation = {
            let mut state = self.inner.state.lock().unwrap();
            if state.current.as_ref() == Some(&value) {
                return None;
            }
            state.current = Some(value.clone());
            state.pending = Some(value);
            state.generation += 1;
            state.generation
        };
        let inner = self.inner.clone();
        Some(DebouncedWrite {
            delay: inner.debounce,
            generation,
            record: inner,
        })
    }

    /// The write of this record's pending value, for the caller to run off
    /// the foreground.
    pub fn flush_job(&self) -> FlushJob {
        FlushJob(vec![self.inner.clone()])
    }
}

struct KeyedState<T> {
    rows: BTreeMap<String, (T, i64)>,
    /// Changes not yet written: `None` deletes the row.
    pending: BTreeMap<String, Option<(T, i64)>>,
    generation: u64,
    last_error: Option<String>,
}

struct KeyedInner<T> {
    database: StateDatabase,
    table: &'static str,
    version: u32,
    debounce: Duration,
    state: Mutex<KeyedState<T>>,
}

impl<T> PendingRecord for KeyedInner<T>
where
    T: Clone + Serialize + Send,
{
    fn generation(&self) -> u64 {
        self.state.lock().unwrap().generation
    }

    fn write_pending(&self) -> Result<(), String> {
        let changes = std::mem::take(&mut self.state.lock().unwrap().pending);
        if changes.is_empty() {
            return Ok(());
        }
        let result = self.database.write_rows(self.table, self.version, &changes);
        let mut state = self.state.lock().unwrap();
        match &result {
            Ok(()) => state.last_error = None,
            Err(error) => {
                state.last_error = Some(error.clone());
                // Newer changes to the same key keep priority over failed ones.
                for (key, change) in changes {
                    state.pending.entry(key).or_insert(change);
                }
            }
        }
        result
    }
}

/// One keyed table's handle in the [`StateDatabase`]: rows by string key,
/// each with a last-used time that orders pruning.
pub struct KeyedStore<T> {
    inner: Arc<KeyedInner<T>>,
}

impl<T> Clone for KeyedStore<T> {
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
        }
    }
}

impl<T> KeyedStore<T>
where
    T: Clone + PartialEq + Serialize + DeserializeOwned + Send + 'static,
{
    pub fn get(&self, key: &str) -> Option<T> {
        let state = self.inner.state.lock().unwrap();
        state.rows.get(key).map(|(value, _)| value.clone())
    }

    pub fn len(&self) -> usize {
        self.inner.state.lock().unwrap().rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn last_error(&self) -> Option<String> {
        self.inner.state.lock().unwrap().last_error.clone()
    }

    /// Store `value` under `key`, then delete the least recently used rows
    /// beyond `keep`. Returns the debounced write to schedule, or `None`
    /// when nothing changed.
    pub fn put(&self, key: &str, value: T, last_used: i64, keep: usize) -> Option<DebouncedWrite> {
        let mut state = self.inner.state.lock().unwrap();
        let mut changed = state.rows.get(key) != Some(&(value.clone(), last_used));
        if changed {
            state
                .rows
                .insert(key.to_owned(), (value.clone(), last_used));
            state
                .pending
                .insert(key.to_owned(), Some((value, last_used)));
        }
        while state.rows.len() > keep {
            let oldest = state
                .rows
                .iter()
                .min_by_key(|(key, (_, last_used))| (*last_used, key.as_str()))
                .map(|(key, _)| key.clone())
                .expect("rows are not empty");
            state.rows.remove(&oldest);
            state.pending.insert(oldest, None);
            changed = true;
        }
        self.scheduled(state, changed)
    }

    /// Mark the row under `key` as used at `last_used`.
    pub fn touch(&self, key: &str, last_used: i64) -> Option<DebouncedWrite> {
        let mut state = self.inner.state.lock().unwrap();
        let changed = match state.rows.get_mut(key) {
            Some((_, stored)) if *stored != last_used => {
                *stored = last_used;
                true
            }
            _ => false,
        };
        if changed {
            let row = state.rows.get(key).cloned();
            state.pending.insert(key.to_owned(), row);
        }
        self.scheduled(state, changed)
    }

    pub fn remove(&self, key: &str) -> Option<DebouncedWrite> {
        let mut state = self.inner.state.lock().unwrap();
        let changed = state.rows.remove(key).is_some();
        if changed {
            state.pending.insert(key.to_owned(), None);
        }
        self.scheduled(state, changed)
    }

    fn scheduled(
        &self,
        mut state: std::sync::MutexGuard<'_, KeyedState<T>>,
        changed: bool,
    ) -> Option<DebouncedWrite> {
        if !changed {
            return None;
        }
        state.generation += 1;
        let generation = state.generation;
        drop(state);
        let inner = self.inner.clone();
        Some(DebouncedWrite {
            delay: inner.debounce,
            generation,
            record: inner,
        })
    }

    /// The write of this table's pending changes, for the caller to run off
    /// the foreground.
    pub fn flush_job(&self) -> FlushJob {
        FlushJob(vec![self.inner.clone()])
    }
}

/// A coalesced write waiting out its debounce.
pub struct DebouncedWrite {
    delay: Duration,
    generation: u64,
    record: Arc<dyn PendingRecord>,
}

impl DebouncedWrite {
    /// How long to wait before [`run`](Self::run).
    pub fn delay(&self) -> Duration {
        self.delay
    }

    /// Write the record unless a newer publish or a flush superseded this
    /// write. Only one of the debounce and a flush can take the pending
    /// write; both persist the same value, so whichever runs first wins.
    pub fn run(self) {
        if self.record.generation() == self.generation {
            if let Err(error) = self.record.write_pending() {
                tracing::warn!(target: "knot::state", "cannot write state: {error}");
            }
        }
    }
}

/// Pending writes to run together.
pub struct FlushJob(Vec<Arc<dyn PendingRecord>>);

impl FlushJob {
    /// Attempt every record and report the first failure.
    pub fn run(self) -> Result<(), String> {
        self.0
            .iter()
            .map(|record| record.write_pending())
            .fold(Ok(()), Result::and)
    }
}

pub fn test_schema(table: &str) -> String {
    schema(table)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Debug, PartialEq, Serialize, serde::Deserialize)]
    struct Value(u32);

    const DEBOUNCE: Duration = Duration::from_millis(300);

    fn open(path: &std::path::Path) -> StateDatabase {
        StateDatabase::open(path.to_owned())
    }

    #[test]
    fn records_share_one_file_and_flush_together() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.sqlite3");
        let database = open(&path);
        let first = database.record::<Value>("first", 1, DEBOUNCE);
        let second = database.record::<Value>("second", 1, DEBOUNCE);
        let write = first.publish(Value(1)).unwrap();
        assert_eq!(write.delay(), DEBOUNCE);
        second.publish(Value(2));
        // A debounced write racing the flush on one connection writes once.
        database.flush_job().run().unwrap();
        write.run();
        assert_eq!(first.last_error(), None);
        assert_eq!(second.last_error(), None);

        let reopened = open(&path);
        assert_eq!(
            reopened.record::<Value>("first", 1, DEBOUNCE).current(),
            Some(Value(1))
        );
        assert_eq!(
            reopened.record::<Value>("second", 1, DEBOUNCE).current(),
            Some(Value(2))
        );
    }

    #[test]
    fn publishing_an_equal_value_schedules_nothing_and_a_newer_one_supersedes() {
        let database = StateDatabase::in_memory();
        let record = database.record::<Value>("value", 1, DEBOUNCE);
        let first = record.publish(Value(1)).unwrap();
        assert!(record.publish(Value(1)).is_none());
        let second = record.publish(Value(2)).unwrap();
        first.run();
        assert!(record.last_error().is_none());
        // The superseded write left the value pending for the newer one.
        second.run();
        assert_eq!(record.current(), Some(Value(2)));
    }

    #[test]
    fn a_damaged_record_leaves_the_others_readable() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.sqlite3");
        let database = open(&path);
        let good = database.record::<Value>("good", 1, DEBOUNCE);
        let bad = database.record::<Value>("bad", 1, DEBOUNCE);
        good.publish(Value(7));
        bad.publish(Value(8));
        database.flush_job().run().unwrap();
        drop((database, good, bad));
        let connection = Connection::open(&path).unwrap();
        connection
            .execute("UPDATE bad SET payload = '\"not a number\"'", [])
            .unwrap();
        drop(connection);

        let reopened = open(&path);
        assert_eq!(reopened.record::<Value>("bad", 1, DEBOUNCE).current(), None);
        assert_eq!(
            reopened.record::<Value>("good", 1, DEBOUNCE).current(),
            Some(Value(7))
        );
    }

    #[test]
    fn a_write_that_cannot_land_logs_a_warning() {
        #[derive(Clone, Default)]
        struct Captured(Arc<Mutex<Vec<u8>>>);
        impl std::io::Write for Captured {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(bytes);
                Ok(bytes.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let blocker = dir.path().join("blocker");
        std::fs::write(&blocker, "").unwrap();
        let database = open(&blocker.join("state.sqlite3"));
        let record = database.record::<Value>("first", 1, DEBOUNCE);
        let captured = Captured::default();
        let subscriber = tracing_subscriber::fmt()
            .with_writer({
                let captured = captured.clone();
                move || captured.clone()
            })
            .with_ansi(false)
            .finish();
        tracing::subscriber::with_default(subscriber, || {
            record.publish(Value(1)).unwrap().run();
        });
        let log = String::from_utf8(captured.0.lock().unwrap().clone()).unwrap();
        assert!(
            log.contains("WARN") && log.contains("knot::state") && log.contains("cannot write"),
            "{log}"
        );
    }

    #[test]
    fn flush_skips_dropped_records() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.sqlite3");
        let database = open(&path);
        database.record::<Value>("dropped", 1, DEBOUNCE);
        let kept = database.record::<Value>("kept", 1, DEBOUNCE);
        kept.publish(Value(3));
        database.flush_job().run().unwrap();
        assert!(path.exists());
    }

    #[test]
    fn keyed_rows_round_trip_upsert_and_delete() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.sqlite3");
        let database = open(&path);
        let store = database.keyed::<Value>("rows", 1, DEBOUNCE);
        assert!(store.is_empty());
        let write = store.put("a", Value(1), 10, 100).unwrap();
        store.put("b", Value(2), 20, 100);
        store.put("a", Value(3), 30, 100);
        store.remove("b");
        assert!(store.put("a", Value(3), 30, 100).is_none());
        assert_eq!(store.get("a"), Some(Value(3)));
        assert_eq!(store.get("b"), None);
        // A flush racing the debounced write writes once.
        database.flush_job().run().unwrap();
        write.run();
        assert_eq!(store.last_error(), None);

        let reopened = open(&path).keyed::<Value>("rows", 1, DEBOUNCE);
        assert_eq!(reopened.len(), 1);
        assert_eq!(reopened.get("a"), Some(Value(3)));
        assert_eq!(reopened.get("b"), None);
    }

    #[test]
    fn keyed_puts_prune_the_least_recently_used_rows() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.sqlite3");
        let database = open(&path);
        let store = database.keyed::<Value>("rows", 1, DEBOUNCE);
        store.put("old", Value(1), 1, 3);
        store.put("mid", Value(2), 2, 3);
        store.put("new", Value(3), 3, 3);
        // Touching the oldest row spares it; "mid" is now the oldest.
        store.touch("old", 4);
        store.put("newest", Value(4), 5, 3);
        assert_eq!(store.len(), 3);
        assert_eq!(store.get("mid"), None);
        assert_eq!(store.get("old"), Some(Value(1)));
        database.flush_job().run().unwrap();

        let reopened = open(&path).keyed::<Value>("rows", 1, DEBOUNCE);
        assert_eq!(reopened.len(), 3);
        assert_eq!(reopened.get("mid"), None);
        assert_eq!(reopened.get("old"), Some(Value(1)));
    }

    #[test]
    fn a_damaged_or_versioned_away_keyed_row_reads_as_absent() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.sqlite3");
        let database = open(&path);
        let store = database.keyed::<Value>("rows", 1, DEBOUNCE);
        let other = database.record::<Value>("other", 1, DEBOUNCE);
        store.put("good", Value(1), 1, 10);
        store.put("bad", Value(2), 2, 10);
        other.publish(Value(9));
        database.flush_job().run().unwrap();
        drop((database, store, other));
        let connection = Connection::open(&path).unwrap();
        connection
            .execute(
                "UPDATE rows SET payload = '\"not a number\"' WHERE key = 'bad'",
                [],
            )
            .unwrap();
        drop(connection);

        let reopened = open(&path);
        let store = reopened.keyed::<Value>("rows", 1, DEBOUNCE);
        assert_eq!(store.get("bad"), None);
        assert_eq!(store.get("good"), Some(Value(1)));
        assert_eq!(
            reopened.record::<Value>("other", 1, DEBOUNCE).current(),
            Some(Value(9))
        );
        assert!(reopened.keyed::<Value>("rows", 2, DEBOUNCE).is_empty());
    }

    #[test]
    fn a_keyed_table_missing_from_the_file_reads_empty_and_flush_skips_dropped_stores() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.sqlite3");
        let database = open(&path);
        let kept = database.record::<Value>("kept", 1, DEBOUNCE);
        kept.publish(Value(1));
        database.flush_job().run().unwrap();
        let dropped = database.keyed::<Value>("rows", 1, DEBOUNCE);
        assert!(dropped.is_empty());
        dropped.put("a", Value(1), 1, 10);
        drop(dropped);
        database.flush_job().run().unwrap();
        assert!(database.keyed::<Value>("rows", 1, DEBOUNCE).is_empty());
    }
}
