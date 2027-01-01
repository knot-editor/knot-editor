//! Opening SQLite files the same way for every store, and checking that a
//! store's file holds its own schema.

use std::{path::Path, time::Duration};

use anyhow::ensure;
use rusqlite::{Connection, OpenFlags, Transaction};

/// Open the database at `path`, creating its directory and file when missing.
/// A successful write is a durable commit.
pub fn open(path: &Path) -> anyhow::Result<Connection> {
    // An in-memory database has an empty parent.
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let connection = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    connection.busy_timeout(Duration::from_secs(5))?;
    connection.pragma_update(None, "synchronous", "FULL")?;
    connection.pragma_update(None, "journal_mode", "DELETE")?;
    Ok(connection)
}

/// Create the schema of an empty database, or reject a database with another
/// one. `objects` are the name and SQL of every schema object, sorted by name.
pub fn ensure_schema(
    transaction: &Transaction<'_>,
    application_id: i64,
    version: i64,
    objects: &[(&str, &str)],
) -> anyhow::Result<()> {
    let found_version: i64 = transaction.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    let found_application: i64 =
        transaction.query_row("PRAGMA application_id", [], |row| row.get(0))?;
    let found: Vec<(String, String)> = transaction
        .prepare(
            "SELECT name, sql FROM sqlite_schema WHERE name NOT GLOB 'sqlite_*' ORDER BY name",
        )?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<Result<_, _>>()?;
    if found_version == 0 && found_application == 0 && found.is_empty() {
        for (_, sql) in objects {
            transaction.execute_batch(sql)?;
        }
        transaction.pragma_update(None, "application_id", application_id)?;
        transaction.pragma_update(None, "user_version", version)?;
        return Ok(());
    }
    ensure!(
        found_version == version
            && found_application == application_id
            && found
                .iter()
                .map(|(name, sql)| (name.as_str(), sql.as_str()))
                .eq(objects.iter().copied()),
        "unsupported database schema (application {found_application}, version {found_version})"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const APPLICATION: i64 = 7;
    const VERSION: i64 = 2;
    const OBJECTS: &[(&str, &str)] = &[
        ("first", "CREATE TABLE first (a TEXT)"),
        ("second", "CREATE TABLE second (b TEXT)"),
    ];

    fn ensure(connection: &mut Connection) -> anyhow::Result<()> {
        let transaction = connection.transaction()?;
        ensure_schema(&transaction, APPLICATION, VERSION, OBJECTS)?;
        transaction.commit()?;
        Ok(())
    }

    fn pragma<T: rusqlite::types::FromSql>(connection: &Connection, name: &str) -> T {
        connection
            .query_row(&format!("PRAGMA {name}"), [], |row| row.get(0))
            .unwrap()
    }

    #[test]
    fn opening_creates_the_directory_and_sets_the_pragmas() {
        let root = tempfile::tempdir().unwrap();
        let connection = open(&root.path().join("nested/store.sqlite3")).unwrap();
        assert_eq!(pragma::<i64>(&connection, "busy_timeout"), 5000);
        assert_eq!(pragma::<i64>(&connection, "synchronous"), 2);
        assert_eq!(pragma::<String>(&connection, "journal_mode"), "delete");
    }

    #[test]
    fn an_in_memory_database_opens() {
        open(Path::new(crate::state_database::IN_MEMORY)).unwrap();
    }

    #[test]
    fn an_empty_database_gets_the_schema_and_is_accepted_again() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("store.sqlite3");
        ensure(&mut open(&path).unwrap()).unwrap();

        let mut connection = open(&path).unwrap();
        assert_eq!(pragma::<i64>(&connection, "application_id"), APPLICATION);
        assert_eq!(pragma::<i64>(&connection, "user_version"), VERSION);
        connection
            .execute("INSERT INTO second VALUES ('kept')", [])
            .unwrap();
        ensure(&mut connection).unwrap();
        let kept: String = connection
            .query_row("SELECT b FROM second", [], |row| row.get(0))
            .unwrap();
        assert_eq!(kept, "kept");
    }

    #[test]
    fn another_version_application_or_schema_is_rejected() {
        for change in [
            "PRAGMA user_version = 3",
            "PRAGMA application_id = 8",
            "CREATE TABLE third (c TEXT)",
            "DROP TABLE second",
            "ALTER TABLE first ADD COLUMN c TEXT",
        ] {
            let mut connection = Connection::open_in_memory().unwrap();
            ensure(&mut connection).unwrap();
            connection.execute_batch(change).unwrap();
            let error = ensure(&mut connection).unwrap_err();
            assert!(
                error.to_string().contains("unsupported database schema"),
                "{change}: {error}"
            );
        }
    }
}
