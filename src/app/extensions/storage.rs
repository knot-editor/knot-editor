//! Extension record storage: the plain
//! [`knot_model::extensions::storage`] with the executor that runs its work off
//! the foreground.

use std::{
    path::PathBuf,
    sync::{Arc, atomic::AtomicBool},
};

use gpui::{BackgroundExecutor, Task};
use serde_json::Value;

use knot_model::extensions::storage as plain;
pub(crate) use plain::{StorageError, StorageOwner};

pub(crate) struct ExtensionStorage {
    storage: plain::ExtensionStorage,
    executor: BackgroundExecutor,
}

impl ExtensionStorage {
    #[cfg_attr(
        any(test, feature = "test-support"),
        allow(dead_code, reason = "test hosts use isolated storage roots")
    )]
    pub(crate) fn user_root() -> Result<PathBuf, String> {
        directories::ProjectDirs::from("", "", "Knot")
            .map(|dirs| dirs.data_local_dir().join("storage"))
            .ok_or_else(|| "cannot determine the user application-data directory".into())
    }

    pub(crate) fn new(root: PathBuf, executor: BackgroundExecutor) -> Self {
        Self {
            storage: plain::ExtensionStorage::new(root),
            executor,
        }
    }

    /// Storage whose databases live only as long as it does, for tests that
    /// need no files.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn in_memory(executor: BackgroundExecutor) -> Self {
        Self {
            storage: plain::ExtensionStorage::in_memory(),
            executor,
        }
    }

    pub(crate) fn for_owner(&self, owner: StorageOwner) -> OwnerStorage {
        OwnerStorage {
            storage: self.storage.for_owner(owner),
            executor: self.executor.clone(),
        }
    }

    /// Stop admission synchronously; wait and close connections on the
    /// executor, even if the returned task is dropped.
    pub(crate) fn shutdown(self) -> Task<()> {
        let drain = self.storage.shutdown();
        let (closed, completion) = tokio::sync::oneshot::channel();
        self.executor
            .spawn(async move {
                drain.await;
                let _ = closed.send(());
            })
            .detach();
        self.executor.spawn(async move {
            let _ = completion.await;
        })
    }
}

#[derive(Clone)]
pub(crate) struct OwnerStorage {
    storage: plain::OwnerStorage,
    executor: BackgroundExecutor,
}

impl OwnerStorage {
    pub(crate) fn with_caller(mut self, caller: Arc<AtomicBool>) -> Self {
        self.storage = self.storage.with_caller(caller);
        self
    }

    pub(crate) fn read(&self, key: String) -> Task<Result<Option<Value>, StorageError>> {
        self.executor.spawn(self.storage.read(key))
    }

    pub(crate) fn list(&self) -> Task<Result<Vec<String>, StorageError>> {
        self.executor.spawn(self.storage.list())
    }

    pub(crate) fn write(&self, key: String, value: Value) -> Task<Result<(), StorageError>> {
        self.executor.spawn(self.storage.write(key, value))
    }

    pub(crate) fn delete(&self, key: String) -> Task<Result<(), StorageError>> {
        self.executor.spawn(self.storage.delete(key))
    }

    #[cfg(test)]
    pub(crate) fn write_with_gate(
        &self,
        started: std::sync::mpsc::Sender<()>,
        resume: std::sync::mpsc::Receiver<()>,
    ) -> Task<Result<(), StorageError>> {
        self.executor
            .spawn(self.storage.write_with_gate(started, resume))
    }
}

#[cfg(any(test, feature = "test-support"))]
pub(crate) fn test_executor() -> BackgroundExecutor {
    static EXECUTOR: std::sync::OnceLock<BackgroundExecutor> = std::sync::OnceLock::new();
    EXECUTOR
        .get_or_init(|| BackgroundExecutor::new(Arc::new(gpui::ThreadedDispatcher::new())))
        .clone()
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    #[test]
    fn shutdown_closes_connections_after_the_waiter_is_dropped() {
        let root = tempfile::tempdir().unwrap();
        let storage = ExtensionStorage::new(root.path().to_owned(), test_executor());
        let records = storage.for_owner(StorageOwner::personal_config());
        pollster::block_on(records.write("key".into(), serde_json::json!(1))).unwrap();
        drop(storage.shutdown());
        let deadline = Instant::now() + Duration::from_secs(5);
        while records.storage.is_open() {
            assert!(Instant::now() < deadline, "connection was not closed");
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}
