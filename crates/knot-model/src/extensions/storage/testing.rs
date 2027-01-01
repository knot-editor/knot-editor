//! Controls through which tests open and hold extension storage.

use super::*;

impl ExtensionStorage {
    /// Storage whose databases live only as long as it does, for tests that
    /// need no files.
    pub fn in_memory() -> Self {
        Self::with_root(None)
    }
}

impl OwnerStorage {
    /// Whether the owner's connection is open.
    pub fn is_open(&self) -> bool {
        self.database.connection.lock().is_some()
    }

    /// A write that holds its transaction open until `resume` fires.
    pub fn write_with_gate(
        &self,
        started: std::sync::mpsc::Sender<()>,
        resume: std::sync::mpsc::Receiver<()>,
    ) -> impl Future<Output = Result<(), StorageError>> + Send + 'static + use<> {
        self.run(move |connection| {
            let transaction = connection.transaction()?;
            transaction.execute("INSERT INTO records VALUES ('key', '42')", [])?;
            started.send(()).unwrap();
            resume
                .recv_timeout(std::time::Duration::from_secs(5))
                .unwrap();
            transaction.commit()?;
            Ok(())
        })
    }
}
