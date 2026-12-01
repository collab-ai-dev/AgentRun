//! Opening a database: the backend, where it is, and the secrets read from files only their owner
//! can read.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use snafu::ResultExt;

use crate::backend::postgres::{PostgresDatabase, PostgresSettings};
use crate::backend::sqlite::SqliteDatabase;
use crate::backend::{Clock, Database};
use crate::error::{ConfigSnafu, ReadFileSnafu, Result};

/// Which backend a store opens.
#[derive(Clone, Debug)]
pub enum BackendSettings {
    /// A SQLite file, for development and drills.
    Sqlite { path: PathBuf },
    /// A PostgreSQL database, for production.
    Postgres(PostgresSettings),
}

/// Opens the database the settings name.
pub fn open(settings: &BackendSettings, clock: Arc<dyn Clock>) -> Result<Database> {
    match settings {
        BackendSettings::Sqlite { path } => {
            Ok(Database::Sqlite(SqliteDatabase::open(path, clock)?))
        }
        BackendSettings::Postgres(settings) => Ok(Database::Postgres(Box::new(
            PostgresDatabase::open(settings.clone())?,
        ))),
    }
}

/// Reads a secret from a file only its owner can read; surrounding whitespace is dropped.
pub fn read_secret(path: &Path) -> Result<String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let meta = std::fs::metadata(path).context(ReadFileSnafu { path })?;
        if meta.permissions().mode() & 0o077 != 0 {
            return ConfigSnafu {
                reason: format!("{} may be read by others than its owner", path.display()),
            }
            .fail();
        }
    }
    let text = std::fs::read_to_string(path).context(ReadFileSnafu { path })?;
    let secret = text.trim().to_owned();
    if secret.is_empty() {
        return ConfigSnafu {
            reason: format!("{} is empty", path.display()),
        }
        .fail();
    }
    Ok(secret)
}

#[cfg(test)]
#[path = "config.test.rs"]
mod tests;
