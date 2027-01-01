//! Controls through which tests drive and observe the record store.

use super::*;

/// SQLite's name for a private in-memory database, which lives as long as
/// its one connection.
const IN_MEMORY: &str = plain::IN_MEMORY;

impl StateDatabase {
    /// A database that lives only as long as this value, for tests that
    /// need no file.
    pub(crate) fn in_memory(executor: BackgroundExecutor) -> Self {
        Self::open(IN_MEMORY.into(), executor)
    }
}

#[cfg(test)]
pub(crate) fn test_schema(table: &str) -> String {
    plain::test_schema(table)
}
