//! Every statement of the node store. SQL text appears only in this module; the rest of the
//! crate calls these functions with typed values.

pub(crate) mod diagnostics_sql;
pub(crate) mod node_sql;
pub(crate) mod schema;
pub(crate) mod shard_sql;

use std::fmt;
use std::path::Path;
use std::str::FromStr;
use std::time::Duration;

use rusqlite::types::Type;
use rusqlite::{Connection, OpenFlags, OptionalExtension, Row, ffi};

use crate::config::{READER_BUSY_TIMEOUT, STATEMENT_CACHE, WRITER_CACHE_KIB};
use crate::degraded::DegradedReason;

pub(crate) use rusqlite::Error as SqlError;

/// The result of a statement.
pub(crate) type SqlResult<T> = rusqlite::Result<T>;

/// Which kind of database a connection opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DatabaseKind {
    /// The node database.
    Node,
    /// A sandbox shard.
    Shard,
}

impl DatabaseKind {
    fn schema(self) -> &'static str {
        match self {
            DatabaseKind::Node => schema::NODE_SCHEMA,
            DatabaseKind::Shard => schema::SHARD_SCHEMA,
        }
    }
}

/// The pragmas of a writing connection.
#[derive(Clone, Copy, Debug)]
pub(crate) struct WriterPragmas {
    /// The database kind (a shard keeps its temporary tables in memory).
    pub(crate) kind: DatabaseKind,
    /// The journal size limit in bytes.
    pub(crate) journal_size_limit: i64,
    /// How long the writer waits for the checkpoint connection's truncate.
    pub(crate) busy_timeout: Duration,
}

fn open(path: &Path, flags: OpenFlags) -> SqlResult<Connection> {
    let conn = Connection::open_with_flags(path, flags | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    conn.set_prepared_statement_cache_capacity(STATEMENT_CACHE);
    Ok(conn)
}

/// Opens the writing connection of a database, creating the file where it is absent.
pub(crate) fn open_writer(path: &Path, pragmas: WriterPragmas) -> SqlResult<Connection> {
    let conn = open(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE,
    )?;
    conn.busy_timeout(pragmas.busy_timeout)?;
    // Reading the schema first proves the file opens as a database.
    conn.query_row("SELECT count(*) FROM sqlite_master", [], |row| {
        row.get::<_, i64>(0)
    })?;
    let mode: String = conn.query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))?;
    if !mode.eq_ignore_ascii_case("wal") {
        return Err(SqlError::SqliteFailure(
            ffi::Error::new(ffi::SQLITE_CANTOPEN),
            Some(format!("the database keeps journal mode {mode}, not WAL")),
        ));
    }
    conn.execute_batch("PRAGMA synchronous = OFF; PRAGMA foreign_keys = ON;")?;
    conn.execute_batch("PRAGMA wal_autocheckpoint = 0;")?;
    conn.execute_batch(&format!(
        "PRAGMA journal_size_limit = {}; PRAGMA cache_size = -{};",
        pragmas.journal_size_limit, WRITER_CACHE_KIB
    ))?;
    if pragmas.kind == DatabaseKind::Shard {
        conn.execute_batch("PRAGMA temp_store = MEMORY;")?;
    }
    Ok(conn)
}

/// Opens a reader: `query_only`, waiting at most 5 s for a busy database. A reader that closes
/// last checkpoints the log at its own level, so it syncs nothing either.
pub(crate) fn open_reader(path: &Path, kind: DatabaseKind) -> SqlResult<Connection> {
    let conn = open(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    conn.busy_timeout(READER_BUSY_TIMEOUT)?;
    conn.execute_batch("PRAGMA query_only = ON; PRAGMA synchronous = OFF;")?;
    if kind == DatabaseKind::Shard {
        conn.execute_batch("PRAGMA temp_store = MEMORY;")?;
    }
    Ok(conn)
}

/// Opens a connection of another process beside the one that owns the database: it makes no file,
/// waits at most 5 s for a busy database, and leaves the log to the owner's checkpoints.
pub(crate) fn open_beside(path: &Path) -> SqlResult<Connection> {
    let conn = open(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    conn.busy_timeout(READER_BUSY_TIMEOUT)?;
    conn.execute_batch(
        "PRAGMA synchronous = OFF; PRAGMA foreign_keys = ON; PRAGMA wal_autocheckpoint = 0;",
    )?;
    Ok(conn)
}

/// Opens the checkpoint connection: no busy handler, so a truncate that meets a reader or a
/// writer answers `blocked` at once, and the synchronous level of the database's writer, since
/// SQLite applies the level of the connection that runs a checkpoint.
pub(crate) fn open_checkpointer(
    path: &Path,
    synchronous: i64,
    journal_size_limit: i64,
) -> SqlResult<Connection> {
    let conn = open(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    conn.busy_timeout(Duration::ZERO)?;
    conn.execute_batch(&format!(
        "PRAGMA synchronous = {synchronous}; PRAGMA journal_size_limit = {journal_size_limit};"
    ))?;
    Ok(conn)
}

/// The connection's `synchronous` level (0 is `OFF`).
pub(crate) fn synchronous(conn: &Connection) -> SqlResult<i64> {
    conn.query_row("PRAGMA synchronous", [], |row| row.get(0))
}

#[cfg(test)]
/// The connection's `journal_mode`.
pub(crate) fn journal_mode(conn: &Connection) -> SqlResult<String> {
    conn.query_row("PRAGMA journal_mode", [], |row| row.get(0))
}

#[cfg(test)]
/// Reads a pragma's integer value, for the tests of the pragmas.
pub(crate) fn pragma_i64(conn: &Connection, name: PragmaName) -> SqlResult<i64> {
    conn.query_row(&format!("PRAGMA {}", name.as_str()), [], |row| row.get(0))
}

#[cfg(test)]
/// The pragmas a test reads back.
#[derive(Clone, Copy, Debug)]
pub(crate) enum PragmaName {
    ForeignKeys,
    WalAutocheckpoint,
    JournalSizeLimit,
    TempStore,
    QueryOnly,
    CacheSize,
}

#[cfg(test)]
impl PragmaName {
    const fn as_str(self) -> &'static str {
        match self {
            PragmaName::ForeignKeys => "foreign_keys",
            PragmaName::WalAutocheckpoint => "wal_autocheckpoint",
            PragmaName::JournalSizeLimit => "journal_size_limit",
            PragmaName::TempStore => "temp_store",
            PragmaName::QueryOnly => "query_only",
            PragmaName::CacheSize => "cache_size",
        }
    }
}

/// The layout number a database holds, and whether it holds any table.
pub(crate) fn layout(conn: &Connection) -> SqlResult<(u32, bool)> {
    let version: i64 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    let tables: i64 = conn.query_row(
        "SELECT count(*) FROM sqlite_master WHERE type = 'table'",
        [],
        |row| row.get(0),
    )?;
    Ok((u32::try_from(version).unwrap_or(u32::MAX), tables > 0))
}

/// Creates the schema of an empty database, stamps its layout number and stores its first
/// metadata, in one transaction.
pub(crate) fn create_schema(
    conn: &Connection,
    kind: DatabaseKind,
    layout: u32,
    metadata: &[(&str, &str)],
) -> SqlResult<()> {
    begin_immediate(conn)?;
    let created = (|| {
        conn.execute_batch(kind.schema())?;
        conn.execute_batch(&format!("PRAGMA user_version = {layout};"))?;
        for (key, value) in metadata {
            put_metadata(conn, key, value)?;
        }
        Ok(())
    })();
    match created {
        Ok(()) => commit(conn),
        Err(error) => {
            rollback(conn);
            Err(error)
        }
    }
}

#[cfg(test)]
/// The schema a database holds, one normalized statement per line in name order: what the
/// layout test pins.
pub(crate) fn schema_text(conn: &Connection) -> SqlResult<String> {
    let mut statement = conn.prepare(
        "SELECT type, name, sql FROM sqlite_master WHERE sql IS NOT NULL ORDER BY type, name",
    )?;
    let rows = statement.query_map([], |row| {
        let kind: String = row.get(0)?;
        let name: String = row.get(1)?;
        let sql: String = row.get(2)?;
        let sql = sql.split_whitespace().collect::<Vec<_>>().join(" ");
        Ok(format!("{kind} {name}: {sql}"))
    })?;
    let mut lines = Vec::new();
    for line in rows {
        lines.push(line?);
    }
    let version: i64 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    lines.push(format!("user_version {version}"));
    Ok(lines.join("\n"))
}

/// Begins a write transaction that takes the database's write lock at once.
pub(crate) fn begin_immediate(conn: &Connection) -> SqlResult<()> {
    conn.prepare_cached("BEGIN IMMEDIATE")?.execute([])?;
    Ok(())
}

/// Commits the open transaction.
pub(crate) fn commit(conn: &Connection) -> SqlResult<()> {
    conn.prepare_cached("COMMIT")?.execute([])?;
    Ok(())
}

/// Rolls back an open transaction, if SQLite has not already.
pub(crate) fn rollback(conn: &Connection) {
    if !conn.is_autocommit()
        && let Err(error) = conn.execute_batch("ROLLBACK")
    {
        tracing::warn!(%error, "a rollback of the node store failed");
    }
}

/// Begins a read transaction, so several reads see one snapshot.
pub(crate) fn begin_read(conn: &Connection) -> SqlResult<()> {
    conn.prepare_cached("BEGIN DEFERRED")?.execute([])?;
    Ok(())
}

/// Ends a read transaction.
pub(crate) fn end_read(conn: &Connection) {
    if !conn.is_autocommit()
        && let Err(error) = conn.execute_batch("COMMIT")
    {
        tracing::warn!(%error, "ending a read of the node store failed");
    }
}

/// One `wal_checkpoint` pass's answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CheckpointAnswer {
    /// The pass met a reader or a writer it could not wait for.
    pub(crate) busy: bool,
    /// Frames in the log.
    pub(crate) log_frames: i64,
    /// Frames the pass moved into the database.
    pub(crate) checkpointed_frames: i64,
}

/// Runs `wal_checkpoint(PASSIVE)`.
pub(crate) fn checkpoint_passive(conn: &Connection) -> SqlResult<CheckpointAnswer> {
    checkpoint(conn, "PRAGMA wal_checkpoint(PASSIVE)")
}

/// Runs `wal_checkpoint(TRUNCATE)`; with no busy handler, one that meets a reader or a writer
/// answers busy at once.
pub(crate) fn checkpoint_truncate(conn: &Connection) -> SqlResult<CheckpointAnswer> {
    match checkpoint(conn, "PRAGMA wal_checkpoint(TRUNCATE)") {
        Err(error) if is_busy(&error) => Ok(CheckpointAnswer {
            busy: true,
            log_frames: -1,
            checkpointed_frames: -1,
        }),
        other => other,
    }
}

fn checkpoint(conn: &Connection, sql: &str) -> SqlResult<CheckpointAnswer> {
    conn.query_row(sql, [], |row| {
        Ok(CheckpointAnswer {
            busy: row.get::<_, i64>(0)? != 0,
            log_frames: row.get(1)?,
            checkpointed_frames: row.get(2)?,
        })
    })
}

/// Bounds the database's pages, as a full filesystem would. A test's tool.
#[cfg(test)]
pub(crate) fn set_max_page_count(conn: &Connection, pages: i64) -> SqlResult<i64> {
    conn.query_row(&format!("PRAGMA max_page_count = {pages}"), [], |row| {
        row.get(0)
    })
}

/// Refuses or allows every write of the connection, as a read-only filesystem would. A test's
/// tool.
#[cfg(test)]
pub(crate) fn set_query_only(conn: &Connection, on: bool) -> SqlResult<()> {
    conn.execute_batch(if on {
        "PRAGMA query_only = ON;"
    } else {
        "PRAGMA query_only = OFF;"
    })
}

/// The pages the database holds.
#[cfg(test)]
pub(crate) fn page_count(conn: &Connection) -> SqlResult<i64> {
    conn.query_row("PRAGMA page_count", [], |row| row.get(0))
}

/// A metadata value.
pub(crate) fn get_metadata(conn: &Connection, key: &str) -> SqlResult<Option<String>> {
    conn.prepare_cached("SELECT value FROM metadata WHERE key = ?1")?
        .query_row([key], |row| row.get(0))
        .optional()
}

/// Sets a metadata value.
pub(crate) fn put_metadata(conn: &Connection, key: &str, value: &str) -> SqlResult<()> {
    conn.prepare_cached(
        "INSERT INTO metadata (key, value) VALUES (?1, ?2)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
    )?
    .execute([key, value])?;
    Ok(())
}

/// Removes a metadata value.
pub(crate) fn delete_metadata(conn: &Connection, key: &str) -> SqlResult<bool> {
    Ok(conn
        .prepare_cached("DELETE FROM metadata WHERE key = ?1")?
        .execute([key])?
        > 0)
}

/// Why the filesystem refused a statement, where it did.
pub(crate) fn degraded_reason(error: &SqlError) -> Option<DegradedReason> {
    match error.sqlite_error_code()? {
        rusqlite::ErrorCode::DiskFull => Some(DegradedReason::Full),
        rusqlite::ErrorCode::ReadOnly | rusqlite::ErrorCode::PermissionDenied => {
            Some(DegradedReason::ReadOnly)
        }
        rusqlite::ErrorCode::SystemIoFailure | rusqlite::ErrorCode::CannotOpen => {
            Some(DegradedReason::Io)
        }
        rusqlite::ErrorCode::DatabaseCorrupt | rusqlite::ErrorCode::NotADatabase => {
            Some(DegradedReason::Corrupt)
        }
        _ => None,
    }
}

/// Whether a statement found the file corrupt or not a database.
pub(crate) fn is_corrupt(error: &SqlError) -> bool {
    matches!(
        error.sqlite_error_code(),
        Some(rusqlite::ErrorCode::DatabaseCorrupt | rusqlite::ErrorCode::NotADatabase)
    )
}

/// Whether a statement met a lock it could not wait for.
pub(crate) fn is_busy(error: &SqlError) -> bool {
    matches!(
        error.sqlite_error_code(),
        Some(rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked)
    )
}

/// Whether a statement broke a uniqueness or a key constraint.
pub(crate) fn is_constraint(error: &SqlError) -> bool {
    matches!(
        error.sqlite_error_code(),
        Some(rusqlite::ErrorCode::ConstraintViolation)
    )
}

/// A stored value that is not a value of its column's type.
#[derive(Debug)]
struct BadValue {
    column: &'static str,
    value: String,
}

impl fmt::Display for BadValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?} is not a stored {}", self.value, self.column)
    }
}

impl std::error::Error for BadValue {}

fn bad(index: usize, column: &'static str, value: &str) -> SqlError {
    SqlError::FromSqlConversionFailure(
        index,
        Type::Text,
        Box::new(BadValue {
            column,
            value: value.to_owned(),
        }),
    )
}

/// A text column parsed by `parse`.
pub(crate) fn text_col<T, E>(
    row: &Row<'_>,
    index: usize,
    column: &'static str,
    parse: impl FnOnce(&str) -> Result<T, E>,
) -> SqlResult<T> {
    let text: String = row.get(index)?;
    parse(&text).map_err(|_| bad(index, column, &text))
}

/// A nullable text column parsed by `parse`.
pub(crate) fn opt_text_col<T, E>(
    row: &Row<'_>,
    index: usize,
    column: &'static str,
    parse: impl FnOnce(&str) -> Result<T, E>,
) -> SqlResult<Option<T>> {
    let text: Option<String> = row.get(index)?;
    text.map(|text| parse(&text).map_err(|_| bad(index, column, &text)))
        .transpose()
}

/// A text column of a closed set, parsed by `parse`.
pub(crate) fn enum_col<T>(
    row: &Row<'_>,
    index: usize,
    column: &'static str,
    parse: impl FnOnce(&str) -> Option<T>,
) -> SqlResult<T> {
    let text: String = row.get(index)?;
    parse(&text).ok_or_else(|| bad(index, column, &text))
}

/// An integer column that holds an unsigned value.
pub(crate) fn u64_col(row: &Row<'_>, index: usize, column: &'static str) -> SqlResult<u64> {
    let value: i64 = row.get(index)?;
    u64::try_from(value).map_err(|_| bad(index, column, &value.to_string()))
}

/// An unsigned value as an integer column, refusing one SQLite cannot hold.
pub(crate) fn u64_param(value: u64) -> SqlResult<i64> {
    i64::try_from(value).map_err(|_| {
        SqlError::ToSqlConversionFailure(Box::new(bad(0, "integer", &value.to_string())))
    })
}

/// The roster sequence column: a decimal string, empty while unstamped.
pub(crate) fn seq_col(
    row: &Row<'_>,
    index: usize,
) -> SqlResult<Option<agentrun_identity::RosterSequence>> {
    let text: Option<String> = row.get(index)?;
    match text.as_deref() {
        None | Some("") => Ok(None),
        Some(text) => u64::from_str(text)
            .map(|value| Some(agentrun_identity::RosterSequence(value)))
            .map_err(|_| bad(index, "seq", text)),
    }
}

/// The roster sequence as its column's text.
pub(crate) fn seq_text(seq: Option<agentrun_identity::RosterSequence>) -> String {
    seq.map(|seq| seq.0.to_string()).unwrap_or_default()
}

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;
