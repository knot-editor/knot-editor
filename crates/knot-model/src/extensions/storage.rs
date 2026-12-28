//! Application-global JSON records, with one serialized SQLite connection per
//! owner. Operations return futures that do the SQLite work when polled; the
//! application runs them off the foreground.

use std::{
    collections::BTreeMap,
    future::Future,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use serde_json::Value;

use crate::extensions::package::{validate_bundled_name, validate_name};

const APPLICATION_ID: i64 = 0x4b4e4f54;
const SCHEMA: &str = "CREATE TABLE records (key TEXT PRIMARY KEY NOT NULL, value TEXT NOT NULL CHECK(json_valid(value))) STRICT";

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct StorageOwner(Owner);

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Owner {
    Package(String),
    PersonalConfig,
}

impl StorageOwner {
    /// Accept only canonical installed-package identities supplied by the application.
    pub fn package(name: &str) -> Result<Self, String> {
        validate_name(name)?;
        Ok(Self(Owner::Package(name.to_owned())))
    }

    /// Accept a canonical built-in identity supplied by the application.
    pub fn bundled(name: &str) -> Result<Self, String> {
        validate_bundled_name(name)?;
        Ok(Self(Owner::Package(name.to_owned())))
    }

    pub fn personal_config() -> Self {
        Self(Owner::PersonalConfig)
    }

    /// Stable owner identity recorded beside application-held data, such as
    /// retained recovery captures. Package names are scoped, so they never
    /// collide with the personal-config identity.
    pub fn identity(&self) -> String {
        match &self.0 {
            Owner::Package(name) => name.clone(),
            Owner::PersonalConfig => "personal-config".into(),
        }
    }

    fn relative_path(&self) -> PathBuf {
        match &self.0 {
            Owner::Package(name) => {
                let (scope, package) = name.split_once('/').unwrap();
                PathBuf::from("packages")
                    .join(scope)
                    .join(format!("{package}.sqlite3"))
            }
            Owner::PersonalConfig => PathBuf::from("personal-config.sqlite3"),
        }
    }
}

#[derive(Debug)]
pub enum StorageError {
    Cancelled,
    Unavailable { database: PathBuf, cause: String },
}

impl std::fmt::Display for StorageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Cancelled => write!(f, "storage caller cancelled"),
            Self::Unavailable { database, cause } => {
                write!(f, "storage {}: {cause}", database.display())
            }
        }
    }
}

impl std::error::Error for StorageError {}

/// Constructing and binding owners performs no I/O. Lazy schema initialization
/// and connection locking happen inside the returned futures, which block.
pub struct ExtensionStorage {
    /// Where owners' databases live; `None` keeps each in memory.
    root: Option<PathBuf>,
    databases: Mutex<BTreeMap<StorageOwner, Arc<Database>>>,
    work: Arc<Mutex<WorkState>>,
}

impl ExtensionStorage {
    pub fn new(root: PathBuf) -> Self {
        Self::with_root(Some(root))
    }

    /// Storage whose databases live only as long as it does, for tests that
    /// need no files.
    #[cfg(any(test, feature = "test-support"))]
    pub fn in_memory() -> Self {
        Self::with_root(None)
    }

    fn with_root(root: Option<PathBuf>) -> Self {
        Self {
            root,
            databases: Mutex::new(BTreeMap::new()),
            work: Arc::new(Mutex::new(WorkState {
                accepting: true,
                pending: 0,
                drained: None,
            })),
        }
    }

    pub fn for_owner(&self, owner: StorageOwner) -> OwnerStorage {
        let database = self
            .databases
            .lock()
            .unwrap()
            .entry(owner.clone())
            .or_insert_with(|| {
                Arc::new(Database {
                    path: match &self.root {
                        Some(root) => root.join(owner.relative_path()),
                        None => ":memory:".into(),
                    },
                    connection: Mutex::new(None),
                })
            })
            .clone();
        OwnerStorage {
            database,
            work: self.work.clone(),
            caller: None,
        }
    }

    /// Stop admission synchronously. The returned future waits for admitted
    /// work and closes the connections.
    pub fn shutdown(self) -> impl Future<Output = ()> + Send + 'static {
        let (sender, receiver) = tokio::sync::oneshot::channel();
        {
            let mut work = self.work.lock().unwrap();
            work.accepting = false;
            if work.pending == 0 {
                let _ = sender.send(());
            } else {
                work.drained = Some(sender);
            }
        }
        let databases = self.databases.into_inner().unwrap();
        async move {
            let _ = receiver.await;
            for database in databases.into_values() {
                database.connection.lock().unwrap().take();
            }
        }
    }
}

struct WorkState {
    accepting: bool,
    pending: usize,
    drained: Option<tokio::sync::oneshot::Sender<()>>,
}

struct AdmittedWork(Arc<Mutex<WorkState>>);
impl Drop for AdmittedWork {
    fn drop(&mut self) {
        let mut work = self.0.lock().unwrap();
        work.pending -= 1;
        if work.pending == 0
            && let Some(sender) = work.drained.take()
        {
            let _ = sender.send(());
        }
    }
}

#[derive(Clone)]
pub struct OwnerStorage {
    database: Arc<Database>,
    work: Arc<Mutex<WorkState>>,
    caller: Option<Arc<AtomicBool>>,
}

impl OwnerStorage {
    pub fn with_caller(mut self, caller: Arc<AtomicBool>) -> Self {
        self.caller = Some(caller);
        self
    }

    /// Admit the operation now; the future runs it.
    fn run<T, W>(
        &self,
        work: W,
    ) -> impl Future<Output = Result<T, StorageError>> + Send + 'static + use<T, W>
    where
        T: Send + 'static,
        W: FnOnce(&mut Connection) -> anyhow::Result<T> + Send + 'static,
    {
        let admitted = {
            let mut state = self.work.lock().unwrap();
            state.accepting.then(|| {
                state.pending += 1;
                AdmittedWork(self.work.clone())
            })
        };
        let database = self.database.clone();
        let caller = self.caller.clone();
        async move {
            let Some(_admitted) = admitted else {
                return Err(StorageError::Cancelled);
            };
            let mut connection = database.connection.lock().unwrap();
            if caller
                .as_ref()
                .is_some_and(|caller| !caller.load(Ordering::Acquire))
            {
                return Err(StorageError::Cancelled);
            }
            database
                .run(&mut connection, work)
                .map_err(|error| StorageError::Unavailable {
                    database: database.path.clone(),
                    cause: error.to_string(),
                })
        }
    }

    /// Whether the owner's connection is open.
    #[cfg(any(test, feature = "test-support"))]
    pub fn is_open(&self) -> bool {
        self.database.connection.lock().unwrap().is_some()
    }

    /// A write that holds its transaction open until `resume` fires.
    #[cfg(any(test, feature = "test-support"))]
    pub fn write_with_gate(
        &self,
        started: std::sync::mpsc::Sender<()>,
        resume: std::sync::mpsc::Receiver<()>,
    ) -> impl Future<Output = Result<(), StorageError>> + Send + 'static + use<> {
        self.run(move |connection| {
            let transaction = connection.transaction()?;
            transaction.execute("INSERT INTO records VALUES ('key', '42')", [])?;
            started.send(()).unwrap();
            resume.recv_timeout(Duration::from_secs(5)).unwrap();
            transaction.commit()?;
            Ok(())
        })
    }

    pub fn read(
        &self,
        key: String,
    ) -> impl Future<Output = Result<Option<Value>, StorageError>> + Send + 'static + use<> {
        self.run(move |connection| {
            let value: Option<String> = connection
                .query_row("SELECT value FROM records WHERE key = ?1", [key], |row| {
                    row.get(0)
                })
                .optional()?;
            value
                .map(|value| serde_json::from_str(&value))
                .transpose()
                .map_err(Into::into)
        })
    }

    pub fn list(
        &self,
    ) -> impl Future<Output = Result<Vec<String>, StorageError>> + Send + 'static + use<> {
        self.run(|connection| {
            Ok(connection
                .prepare("SELECT key FROM records ORDER BY key COLLATE BINARY")?
                .query_map([], |row| row.get(0))?
                .collect::<Result<_, _>>()?)
        })
    }

    pub fn write(
        &self,
        key: String,
        value: Value,
    ) -> impl Future<Output = Result<(), StorageError>> + Send + 'static + use<> {
        self.run(move |connection| {
            connection.execute(
                "INSERT INTO records (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![key, serde_json::to_string(&value)?],
            )?;
            Ok(())
        })
    }

    pub fn delete(
        &self,
        key: String,
    ) -> impl Future<Output = Result<(), StorageError>> + Send + 'static + use<> {
        self.run(move |connection| {
            connection.execute("DELETE FROM records WHERE key = ?1", [key])?;
            Ok(())
        })
    }
}

struct Database {
    path: PathBuf,
    connection: Mutex<Option<Connection>>,
}

impl Database {
    fn run<T>(
        &self,
        connection: &mut Option<Connection>,
        work: impl FnOnce(&mut Connection) -> anyhow::Result<T>,
    ) -> anyhow::Result<T> {
        if connection.is_none() {
            *connection = Some(self.open()?);
        }
        work(connection.as_mut().unwrap())
    }

    fn open(&self) -> anyhow::Result<Connection> {
        std::fs::create_dir_all(self.path.parent().unwrap())?;
        let mut connection = Connection::open_with_flags(
            &self.path,
            OpenFlags::SQLITE_OPEN_READ_WRITE
                | OpenFlags::SQLITE_OPEN_CREATE
                | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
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
            transaction.pragma_update(None, "user_version", 1)?;
        } else {
            anyhow::ensure!(
                version == 1
                    && application == APPLICATION_ID
                    && objects == [("records".into(), SCHEMA.into())],
                "unsupported storage schema (application {application}, version {version})"
            );
        }
        transaction.commit()?;
        // Ordinary rollback journaling and FULL synchronization make success a durable commit.
        connection.pragma_update(None, "journal_mode", "DELETE")?;
        Ok(connection)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::FutureExt as _;
    use pollster::block_on;
    use serde_json::json;

    fn store(root: &std::path::Path) -> ExtensionStorage {
        ExtensionStorage::new(root.to_owned())
    }

    fn package(name: &str) -> StorageOwner {
        StorageOwner::package(name).unwrap()
    }

    #[test]
    fn records_are_durable_and_missing_differs_from_null() {
        let root = tempfile::tempdir().unwrap();
        let storage = store(root.path());
        let records = storage.for_owner(package("@sample/records"));
        assert!(!records.database.path.exists());
        assert_eq!(block_on(records.read("missing".into())).unwrap(), None);
        block_on(records.write("null".into(), Value::Null)).unwrap();
        block_on(records.write("b".into(), json!([1, {"a": true}]))).unwrap();
        block_on(records.write("a".into(), json!("old"))).unwrap();
        block_on(records.write("a".into(), json!("new"))).unwrap();
        block_on(records.delete("absent".into())).unwrap();
        assert_eq!(block_on(records.list()).unwrap(), ["a", "b", "null"]);
        assert_eq!(
            block_on(records.read("null".into())).unwrap(),
            Some(Value::Null)
        );
        block_on(records.delete("b".into())).unwrap();
        drop(records);
        drop(storage);
        let reopened = store(root.path()).for_owner(package("@sample/records"));
        assert_eq!(
            block_on(reopened.read("a".into())).unwrap(),
            Some(json!("new"))
        );
        assert_eq!(block_on(reopened.list()).unwrap(), ["a", "null"]);
        block_on(reopened.run(|connection| {
            assert_eq!(
                connection.query_row("PRAGMA journal_mode", [], |row| row.get::<_, String>(0))?,
                "delete"
            );
            assert_eq!(
                connection.query_row("PRAGMA synchronous", [], |row| row.get::<_, i64>(0))?,
                2
            );
            Ok(())
        }))
        .unwrap();
    }

    #[test]
    fn owners_are_isolated_and_connections_are_reused() {
        let root = tempfile::tempdir().unwrap();
        let storage = store(root.path());
        let first = storage.for_owner(package("@one/records"));
        let same = storage.for_owner(package("@one/records"));
        assert!(Arc::ptr_eq(&first.database, &same.database));
        let others = [
            storage.for_owner(package("@two/records")),
            storage.for_owner(StorageOwner::personal_config()),
        ];
        block_on(first.write("key".into(), json!(1))).unwrap();
        for other in others {
            assert_eq!(block_on(other.read("key".into())).unwrap(), None);
            block_on(other.write("key".into(), json!(2))).unwrap();
        }
        assert_eq!(block_on(same.read("key".into())).unwrap(), Some(json!(1)));
        for invalid in [
            "../escape",
            "@one/../escape",
            "@one/..",
            "@One/name",
            "@knot/config",
            "/tmp/db",
        ] {
            assert!(StorageOwner::package(invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn bundled_identities_use_the_reserved_scope() {
        assert!(StorageOwner::package("@knot/projects").is_err());
        assert_eq!(
            StorageOwner::bundled("@knot/projects")
                .unwrap()
                .relative_path(),
            PathBuf::from("packages/@knot/projects.sqlite3")
        );
        assert!(StorageOwner::bundled("@example/projects").is_err());
    }

    #[test]
    fn failed_write_preserves_the_existing_record() {
        let root = tempfile::tempdir().unwrap();
        let records = store(root.path()).for_owner(package("@one/records"));
        block_on(records.write("a".into(), json!({"old": true}))).unwrap();
        block_on(records.run(|connection| {
            connection.execute_batch("CREATE TEMP TRIGGER reject_write BEFORE UPDATE ON records BEGIN SELECT RAISE(ABORT, 'injected write failure'); END")?;
            Ok(())
        })).unwrap();
        let error = block_on(records.write("a".into(), json!({"new": true}))).unwrap_err();
        assert!(error.to_string().contains("injected write failure"));
        assert_eq!(
            block_on(records.read("a".into())).unwrap(),
            Some(json!({"old": true}))
        );
    }

    #[test]
    fn concurrent_calls_serialize_on_one_connection() {
        let root = tempfile::tempdir().unwrap();
        let records = store(root.path()).for_owner(package("@one/concurrent"));
        let tasks: Vec<_> = (0..20)
            .map(|index| records.write(format!("key-{index:02}"), json!(index)))
            .collect();
        for task in tasks {
            block_on(task).unwrap();
        }
        assert_eq!(block_on(records.list()).unwrap().len(), 20);
    }

    #[test]
    fn unsupported_and_corrupt_databases_are_preserved() {
        let root = tempfile::tempdir().unwrap();
        let storage = store(root.path());
        for (name, setup) in [
            ("version", "PRAGMA user_version = 99"),
            (
                "foreign",
                "CREATE TABLE important (content TEXT); INSERT INTO important VALUES ('keep')",
            ),
            (
                "shape",
                "PRAGMA application_id = 1263423316; PRAGMA user_version = 1; CREATE TABLE records (other TEXT)",
            ),
        ] {
            let records = storage.for_owner(package(&format!("@one/{name}")));
            let path = records.database.path.clone();
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            let connection = Connection::open(&path).unwrap();
            connection.execute_batch(setup).unwrap();
            drop(connection);
            let before = std::fs::read(&path).unwrap();
            let error = block_on(records.list()).unwrap_err();
            let StorageError::Unavailable { database, cause } = error else {
                panic!("unexpected cancellation")
            };
            assert_eq!(database, path);
            assert!(cause.contains("unsupported storage schema"));
            assert_eq!(std::fs::read(&path).unwrap(), before);
        }
        let corrupt = storage.for_owner(package("@one/corrupt"));
        std::fs::write(&corrupt.database.path, b"not a database").unwrap();
        assert!(block_on(corrupt.list()).is_err());
        assert_eq!(
            std::fs::read(&corrupt.database.path).unwrap(),
            b"not a database"
        );
        block_on(
            // A failing database does not disable another owner.
            storage
                .for_owner(StorageOwner::personal_config())
                .write("ok".into(), json!(true)),
        )
        .unwrap();
    }

    #[test]
    fn unwritable_location_fails_without_replacing_existing_data() {
        let root = tempfile::tempdir().unwrap();
        let obstruction = root.path().join("storage");
        std::fs::write(&obstruction, b"keep").unwrap();
        let records = store(&obstruction).for_owner(StorageOwner::personal_config());
        let error = block_on(records.write("key".into(), json!(1))).unwrap_err();
        let StorageError::Unavailable { database, .. } = error else {
            panic!("unexpected cancellation")
        };
        assert_eq!(database, obstruction.join("personal-config.sqlite3"));
        assert_eq!(std::fs::read(obstruction).unwrap(), b"keep");
    }

    #[cfg(unix)]
    #[test]
    fn read_only_database_rejects_mutation_without_replacement() {
        use std::os::unix::fs::PermissionsExt;
        let root = tempfile::tempdir().unwrap();
        let storage = store(root.path());
        let records = storage.for_owner(StorageOwner::personal_config());
        block_on(records.write("key".into(), json!(1))).unwrap();
        let path = records.database.path.clone();
        drop(records);
        drop(storage);
        let before = std::fs::read(&path).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o444)).unwrap();
        let records = store(root.path()).for_owner(StorageOwner::personal_config());
        assert!(block_on(records.write("key".into(), json!(2))).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), before);
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
    }
    #[test]
    fn cancellation_before_execution_does_not_open_the_database() {
        let root = tempfile::tempdir().unwrap();
        let storage = store(root.path());
        let caller = Arc::new(AtomicBool::new(true));
        let records = storage
            .for_owner(StorageOwner::personal_config())
            .with_caller(caller.clone());
        let write = records.write("key".into(), json!(1));
        caller.store(false, Ordering::Release);
        assert!(matches!(block_on(write), Err(StorageError::Cancelled)));
        assert!(!records.database.path.exists());
        block_on(storage.shutdown());
    }

    #[test]
    fn shutdown_drains_admitted_work_and_closes_connections() {
        let root = tempfile::tempdir().unwrap();
        let storage = ExtensionStorage::new(root.path().to_owned());
        let caller = Arc::new(AtomicBool::new(true));
        let records = storage
            .for_owner(StorageOwner::personal_config())
            .with_caller(caller.clone());
        let (started, ready) = std::sync::mpsc::channel();
        let (resume, gate) = std::sync::mpsc::channel();
        let write = std::thread::spawn({
            let write = records.write_with_gate(started, gate);
            move || block_on(write)
        });
        ready.recv_timeout(Duration::from_secs(5)).unwrap();
        // Once started, caller cancellation cannot undo this transaction.
        caller.store(false, Ordering::Release);
        let mut drain = Box::pin(storage.shutdown());
        assert!(matches!(
            block_on(records.write("late".into(), json!(9))),
            Err(StorageError::Cancelled)
        ));
        assert!((&mut drain).now_or_never().is_none());
        resume.send(()).unwrap();
        write.join().unwrap().unwrap();
        block_on(drain);
        assert!(records.database.connection.lock().unwrap().is_none());
        let reopened = ExtensionStorage::new(root.path().to_owned());
        assert_eq!(
            block_on(
                reopened
                    .for_owner(StorageOwner::personal_config())
                    .read("key".into())
            )
            .unwrap(),
            Some(json!(42))
        );
        block_on(reopened.shutdown());
    }

    #[test]
    fn storage_process_writer() {
        let Some(root) = std::env::var_os("KNOT_STORAGE_TEST_ROOT") else {
            return;
        };
        let root = PathBuf::from(root);
        let storage = ExtensionStorage::new(root.clone());
        let records = storage.for_owner(StorageOwner::personal_config());
        if std::env::var_os("KNOT_STORAGE_TEST_INTERRUPT").is_some() {
            block_on(records.run::<(), _>(move |connection| {
                let transaction = connection.transaction()?;
                transaction.execute(
                    "UPDATE records SET value = ?1 WHERE key = 'key'",
                    [serde_json::to_string(&"x".repeat(8_000_000))?],
                )?;
                std::fs::write(root.join("uncommitted-ready"), [])?;
                loop {
                    std::thread::park();
                }
            }))
            .unwrap();
        } else {
            block_on(records.write("key".into(), json!({"committed": true}))).unwrap();
            block_on(storage.shutdown());
        }
    }

    #[test]
    fn reopen_after_process_exit_and_interrupted_replacement() {
        use std::process::{Command, Stdio};
        let root = tempfile::tempdir().unwrap();
        let child = |interrupt: bool| {
            let mut command = Command::new(std::env::current_exe().unwrap());
            command
                .args([
                    "--exact",
                    "extensions::storage::tests::storage_process_writer",
                    "--nocapture",
                ])
                .env("KNOT_STORAGE_TEST_ROOT", root.path())
                .stdout(Stdio::null())
                .stderr(Stdio::piped());
            if interrupt {
                command.env("KNOT_STORAGE_TEST_INTERRUPT", "1");
            }
            command.spawn().unwrap()
        };
        let output = child(false).wait_with_output().unwrap();
        assert!(
            output.status.success(),
            "writer failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let mut interrupted = child(true);
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while !root.path().join("uncommitted-ready").exists() {
            assert!(
                interrupted.try_wait().unwrap().is_none(),
                "writer exited before transaction"
            );
            if std::time::Instant::now() >= deadline {
                interrupted.kill().unwrap();
                interrupted.wait().unwrap();
                panic!("writer did not start transaction");
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let journal_exists = root.path().join("personal-config.sqlite3-journal").exists();
        let spilled = std::fs::metadata(root.path().join("personal-config.sqlite3"))
            .is_ok_and(|metadata| metadata.len() > 1_000_000);
        interrupted.kill().unwrap();
        interrupted.wait().unwrap();
        assert!(
            journal_exists && spilled,
            "interruption must exercise on-disk rollback"
        );
        let storage = ExtensionStorage::new(root.path().to_owned());
        assert_eq!(
            block_on(
                storage
                    .for_owner(StorageOwner::personal_config())
                    .read("key".into())
            )
            .unwrap(),
            Some(json!({"committed": true}))
        );
        block_on(storage.shutdown());
    }
}
