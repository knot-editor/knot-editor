//! Controls through which tests drive and observe the recovery store.

use super::*;

impl RecoveryStore {
    /// A store that lives only as long as this value, for tests that need
    /// no file.
    pub(crate) fn in_memory(executor: BackgroundExecutor) -> Self {
        Self {
            store: plain::RecoveryStore::in_memory(),
            executor,
        }
    }
}

#[cfg(test)]
impl RecoveryStore {
    pub(crate) fn automatic(
        &self,
        document_id: uuid::Uuid,
    ) -> Task<Result<Option<StoredSnapshot>, String>> {
        self.snapshot(SnapshotKind::Automatic, document_id.to_string())
    }
}
