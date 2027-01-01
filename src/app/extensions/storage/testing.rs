//! Controls through which tests drive and observe extension storage.

use super::*;

impl ExtensionStorage {
    /// Storage whose databases live only as long as it does, for tests that
    /// need no files.
    pub(crate) fn in_memory(executor: BackgroundExecutor) -> Self {
        Self {
            storage: plain::ExtensionStorage::in_memory(),
            executor,
        }
    }
}

#[cfg(test)]
impl OwnerStorage {
    pub(crate) fn write_with_gate(
        &self,
        started: std::sync::mpsc::Sender<()>,
        resume: std::sync::mpsc::Receiver<()>,
    ) -> Task<Result<(), StorageError>> {
        self.executor
            .spawn(self.storage.write_with_gate(started, resume))
    }
}

pub(crate) fn test_executor() -> BackgroundExecutor {
    static EXECUTOR: std::sync::OnceLock<BackgroundExecutor> = std::sync::OnceLock::new();
    EXECUTOR
        .get_or_init(|| BackgroundExecutor::new(Arc::new(gpui::ThreadedDispatcher::new())))
        .clone()
}
