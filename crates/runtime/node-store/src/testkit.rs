//! What a harness needs of a store from outside it: a database's write lock held as another
//! process would hold it.

use std::path::Path;

use snafu::ResultExt;

use crate::error::{Result, SqliteSnafu};

/// A write lock of a database file, held over a connection of its own until dropped: every
/// writer of the file meets a busy database meanwhile.
#[derive(Debug)]
pub struct HeldWriteLock(rusqlite::Connection);

impl HeldWriteLock {
    /// Takes the write lock of the database at `path`.
    pub fn take(path: &Path) -> Result<HeldWriteLock> {
        let database = path.display().to_string();
        let conn = rusqlite::Connection::open(path).context(SqliteSnafu {
            database: database.clone(),
            what: "open a database to hold its write lock",
        })?;
        conn.execute_batch("BEGIN IMMEDIATE").context(SqliteSnafu {
            database,
            what: "take a database's write lock",
        })?;
        Ok(HeldWriteLock(conn))
    }
}

impl Drop for HeldWriteLock {
    fn drop(&mut self) {
        let _ = self.0.execute_batch("ROLLBACK");
    }
}

#[cfg(test)]
#[path = "testkit.test.rs"]
mod tests;
