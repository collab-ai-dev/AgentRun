//! The SQLite backend, for development and drills: one process holds an exclusive lock on
//! `<file>.lock`; `journal_mode=WAL`, `foreign_keys=ON`, `synchronous=FULL`; one connection.
//!
//! A read is a deferred transaction and a write an immediate one, so writes are serialized by the
//! one connection and row locks are not needed. The stamp is the next value of the `stamps`
//! counter, and the horizon is the counter.

use std::fmt;
use std::fs::{File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use parking_lot::Mutex;
use rusqlite::types::{ToSql, ToSqlOutput, ValueRef};
use rusqlite::{Connection, ErrorCode, params_from_iter};
use snafu::ResultExt;

use super::sql::{Dialect, Engine, Param, create_statements, inserted};
use super::{Access, Clock, Row, Tx, Value, in_time, start_of};
use crate::error::{
    BackendSnafu, CommitUnknownSnafu, ContendedSnafu, FileLockedSnafu, InvariantSnafu,
    LayoutMismatchSnafu, ReadFileSnafu, Result, StoreError, UnavailableSnafu,
};
use crate::schema::{ColumnType, LAYOUT, Table};

/// The statements a connection keeps prepared.
const STATEMENT_CACHE: usize = 1024;

/// An open SQLite database.
pub struct SqliteDatabase {
    path: Option<PathBuf>,
    conn: Mutex<Connection>,
    _lock: Option<File>,
    clock: Arc<dyn Clock>,
}

impl fmt::Debug for SqliteDatabase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SqliteDatabase")
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

fn classify(error: rusqlite::Error) -> StoreError {
    let reason = error.to_string();
    classed(&error, reason)
}

/// The error of a statement, which it names.
fn during(sql: &str) -> impl Fn(rusqlite::Error) -> StoreError {
    move |error| {
        let reason = format!("{error}, in {}", start_of(sql));
        classed(&error, reason)
    }
}

fn classed(error: &rusqlite::Error, reason: String) -> StoreError {
    match error {
        rusqlite::Error::InvalidColumnType(..)
        | rusqlite::Error::FromSqlConversionFailure(..)
        | rusqlite::Error::IntegralValueOutOfRange(..)
        | rusqlite::Error::Utf8Error(..) => InvariantSnafu {
            what: "row",
            detail: reason,
        }
        .build(),
        rusqlite::Error::SqliteFailure(e, _) => match e.code {
            ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked => {
                ContendedSnafu { reason }.build()
            }
            ErrorCode::ConstraintViolation
                if e.extended_code == rusqlite::ffi::SQLITE_CONSTRAINT_PRIMARYKEY
                    || e.extended_code == rusqlite::ffi::SQLITE_CONSTRAINT_UNIQUE =>
            {
                ContendedSnafu { reason }.build()
            }
            ErrorCode::CannotOpen
            | ErrorCode::SystemIoFailure
            | ErrorCode::DiskFull
            | ErrorCode::ReadOnly
            | ErrorCode::OutOfMemory => UnavailableSnafu { reason }.build(),
            _ => BackendSnafu { reason }.build(),
        },
        _ => BackendSnafu { reason }.build(),
    }
}

impl ToSql for Param {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        match self {
            Param::One(value) => value.to_sql(),
            Param::List(values) => {
                let items = values.iter().map(|value| match value {
                    Value::Null => serde_json::Value::Null,
                    Value::Int(v) => (*v).into(),
                    Value::Text(v) => v.as_str().into(),
                });
                let list = serde_json::Value::Array(items.collect());
                Ok(ToSqlOutput::from(list.to_string()))
            }
        }
    }
}

impl ToSql for Value {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        Ok(match self {
            Value::Null => ToSqlOutput::Borrowed(ValueRef::Null),
            Value::Int(v) => ToSqlOutput::Borrowed(ValueRef::Integer(*v)),
            Value::Text(v) => ToSqlOutput::Borrowed(ValueRef::Text(v.as_bytes())),
        })
    }
}

impl SqliteDatabase {
    /// Opens (or creates) the database file at `path`: holds `<file>.lock`, sets the pragmas, and
    /// declares the layout.
    pub fn open(path: &Path, clock: Arc<dyn Clock>) -> Result<Self> {
        let lock_path = {
            let mut p = path.as_os_str().to_owned();
            p.push(".lock");
            PathBuf::from(p)
        };
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&lock_path)
            .context(ReadFileSnafu { path: &lock_path })?;
        match lock.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => {
                return FileLockedSnafu { path: lock_path }.fail();
            }
            Err(TryLockError::Error(error)) => {
                return Err(error).context(ReadFileSnafu { path: lock_path });
            }
        }
        let conn = Connection::open(path).map_err(classify)?;
        Self::prepare(conn, Some(path.to_owned()), Some(lock), clock)
    }

    /// An in-memory database, for tests of the logic layer.
    pub fn open_in_memory(clock: Arc<dyn Clock>) -> Result<Self> {
        let conn = Connection::open_in_memory().map_err(classify)?;
        Self::prepare(conn, None, None, clock)
    }

    fn prepare(
        conn: Connection,
        path: Option<PathBuf>,
        lock: Option<File>,
        clock: Arc<dyn Clock>,
    ) -> Result<Self> {
        conn.set_prepared_statement_cache_capacity(STATEMENT_CACHE);
        if path.is_some() {
            let mode: String = conn
                .query_row("PRAGMA journal_mode=WAL", [], |r| r.get(0))
                .map_err(classify)?;
            if !mode.eq_ignore_ascii_case("wal") {
                return BackendSnafu {
                    reason: format!("journal_mode is {mode}, not wal"),
                }
                .fail();
            }
        }
        conn.execute_batch(
            "PRAGMA foreign_keys=ON; PRAGMA synchronous=FULL; PRAGMA busy_timeout=5000;",
        )
        .map_err(classify)?;
        declare(&conn)?;
        Ok(SqliteDatabase {
            path,
            conn: Mutex::new(conn),
            _lock: lock,
            clock,
        })
    }

    /// The database file, when it has one.
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// SQLite's own checks of the file: `integrity_check` and `foreign_key_check`. Answers each
    /// problem found; none on a sound file.
    pub fn integrity(&self) -> Result<Vec<String>> {
        let conn = self.conn.lock();
        let mut problems = Vec::new();
        let mut check = conn.prepare("PRAGMA integrity_check").map_err(classify)?;
        let lines = check
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(classify)?;
        for line in lines {
            let line = line.map_err(classify)?;
            if line != "ok" {
                problems.push(line);
            }
        }
        let mut keys = conn.prepare("PRAGMA foreign_key_check").map_err(classify)?;
        let missing = keys
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, Option<i64>>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })
            .map_err(classify)?;
        for row in missing {
            let (table, rowid, parent) = row.map_err(classify)?;
            let rowid = rowid.map_or_else(|| "?".to_owned(), |r| r.to_string());
            problems.push(format!(
                "row {rowid} of {table} names a row of {parent} that is not there"
            ));
        }
        Ok(problems)
    }

    /// Loads rows in one transaction whose foreign keys are checked at its commit (a row may name
    /// one loaded after it); a row whose key is present replaces it (the layout's own rows, made
    /// at open). Answers the rows loaded.
    pub fn load(&self, rows: &mut dyn Iterator<Item = Result<Row>>) -> Result<u64> {
        let conn = self.conn.lock();
        if !conn.is_autocommit() {
            let _ = conn.execute_batch("ROLLBACK");
        }
        conn.execute_batch("BEGIN IMMEDIATE; PRAGMA defer_foreign_keys=ON;")
            .map_err(classify)?;
        let mut open = Open {
            conn: &conn,
            finished: false,
        };
        let result = (|| {
            let mut tx = SqliteTx {
                conn: &conn,
                access: Access::Write,
                clock: self.clock.as_ref(),
                now: None,
                stamp: None,
                deadline: None,
                statements: 0,
            };
            let mut loaded = 0;
            for row in rows {
                let row = row?;
                if !tx.update(&row)? {
                    tx.insert(&row)?;
                }
                loaded += 1;
            }
            Ok(loaded)
        })();
        open.finished = true;
        match result {
            Ok(loaded) => match conn.execute_batch("COMMIT") {
                Ok(()) => Ok(loaded),
                Err(error) => {
                    let _ = conn.execute_batch("ROLLBACK");
                    Err(classify(error))
                }
            },
            Err(error) => {
                let _ = conn.execute_batch("ROLLBACK");
                Err(error)
            }
        }
    }

    /// Runs `body` as one transaction that sends no statement after `deadline`. A body that panics
    /// leaves no transaction open: the guard rolls it back as the panic unwinds.
    pub fn transaction_by(
        &self,
        access: Access,
        deadline: Option<Instant>,
        body: &mut dyn FnMut(&mut dyn Tx) -> Result<()>,
    ) -> Result<()> {
        let conn = self.conn.lock();
        if !conn.is_autocommit() {
            let _ = conn.execute_batch("ROLLBACK");
        }
        let begin = match access {
            Access::Read => "BEGIN DEFERRED",
            Access::Write => "BEGIN IMMEDIATE",
        };
        conn.execute_batch(begin).map_err(classify)?;
        let mut open = Open {
            conn: &conn,
            finished: false,
        };
        let result = {
            let mut tx = SqliteTx {
                conn: &conn,
                access,
                clock: self.clock.as_ref(),
                now: None,
                stamp: None,
                deadline,
                statements: 0,
            };
            body(&mut tx)
        };
        open.finished = true;
        match result {
            Ok(()) => match conn.execute_batch("COMMIT") {
                Ok(()) => Ok(()),
                Err(error) => {
                    let _ = conn.execute_batch("ROLLBACK");
                    match classify(error) {
                        e @ StoreError::Contended { .. } => Err(e),
                        other => CommitUnknownSnafu {
                            reason: other.to_string(),
                        }
                        .fail(),
                    }
                }
            },
            Err(error) => {
                let _ = conn.execute_batch("ROLLBACK");
                Err(error)
            }
        }
    }
}

/// Rolls back a transaction whose body did not finish (it panicked).
struct Open<'c> {
    conn: &'c Connection,
    finished: bool,
}

impl Drop for Open<'_> {
    fn drop(&mut self) {
        if !self.finished {
            let _ = self.conn.execute_batch("ROLLBACK");
        }
    }
}

/// Holds the layout: creates what is absent in an empty database and stamps the layout number;
/// refuses a database of another layout.
fn declare(conn: &Connection) -> Result<()> {
    conn.execute_batch("BEGIN IMMEDIATE").map_err(classify)?;
    let result = declare_in(conn);
    match result {
        Ok(()) => conn.execute_batch("COMMIT").map_err(classify),
        Err(e) => {
            let _ = conn.execute_batch("ROLLBACK");
            Err(e)
        }
    }
}

fn declare_in(conn: &Connection) -> Result<()> {
    let mut existing: Vec<String> = Vec::new();
    {
        let mut stmt = conn
            .prepare(
                "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'",
            )
            .map_err(classify)?;
        let rows = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(classify)?;
        for row in rows {
            existing.push(row.map_err(classify)?);
        }
    }
    let layout_table = Table::StoreLayout.def().name;
    if !existing.is_empty() {
        if !existing.iter().any(|t| t == layout_table) {
            return LayoutMismatchSnafu {
                found: "none".to_owned(),
                expected: LAYOUT,
            }
            .fail();
        }
        let found: Option<i64> = conn
            .query_row("SELECT max(layout) FROM store_layout", [], |r| r.get(0))
            .map_err(classify)?;
        if found != Some(LAYOUT) {
            return LayoutMismatchSnafu {
                found: found.map_or_else(|| "none".to_owned(), |f| f.to_string()),
                expected: LAYOUT,
            }
            .fail();
        }
    }
    for table in Table::ALL {
        let def = table.def();
        if existing.iter().any(|t| t == def.name) {
            continue;
        }
        for statement in create_statements(Dialect::Sqlite, def) {
            conn.execute_batch(&statement).map_err(classify)?;
        }
    }
    if existing.is_empty() {
        conn.execute("INSERT INTO store_layout (layout) VALUES (?1)", [LAYOUT])
            .map_err(classify)?;
        conn.execute("INSERT INTO stamps (name, value) VALUES ('tx', 0)", [])
            .map_err(classify)?;
    }
    Ok(())
}

struct SqliteTx<'c> {
    conn: &'c Connection,
    access: Access,
    clock: &'c dyn Clock,
    now: Option<i64>,
    stamp: Option<i64>,
    deadline: Option<Instant>,
    statements: u64,
}

impl<'c> SqliteTx<'c> {
    /// The statement of `sql`, where the transaction may still send one.
    fn sends(&mut self, sql: &str) -> Result<rusqlite::CachedStatement<'c>> {
        in_time(self.deadline, sql)?;
        self.statements += 1;
        self.conn.prepare_cached(sql).map_err(during(sql))
    }
}

impl Engine for SqliteTx<'_> {
    fn dialect(&self) -> Dialect {
        Dialect::Sqlite
    }

    fn access(&self) -> Access {
        self.access
    }

    fn now_ms(&mut self) -> Result<i64> {
        Ok(*self.now.get_or_insert_with(|| self.clock.now_ms()))
    }

    fn stamp(&mut self) -> Result<i64> {
        if let Some(stamp) = self.stamp {
            return Ok(stamp);
        }
        let value: i64 = self
            .conn
            .query_row(
                "UPDATE stamps SET value = value + 1 WHERE name = 'tx' RETURNING value",
                [],
                |r| r.get(0),
            )
            .map_err(classify)?;
        self.stamp = Some(value);
        Ok(value)
    }

    fn horizon(&mut self) -> Result<i64> {
        self.conn
            .query_row("SELECT value FROM stamps WHERE name = 'tx'", [], |r| {
                r.get(0)
            })
            .map_err(classify)
    }

    fn statements(&self) -> u64 {
        self.statements
    }

    fn execute(&mut self, sql: &str, params: &[Param]) -> Result<u64> {
        let mut stmt = self.sends(sql)?;
        let changed = stmt
            .execute(params_from_iter(params.iter()))
            .map_err(during(sql))?;
        Ok(changed as u64)
    }

    fn rows(
        &mut self,
        sql: &str,
        params: &[Param],
        types: &[ColumnType],
    ) -> Result<Vec<Vec<Value>>> {
        let mut stmt = self.sends(sql)?;
        let value = |row: &rusqlite::Row<'_>, i: usize, ty: ColumnType| match ty {
            ColumnType::Int | ColumnType::Serial => row
                .get::<_, Option<i64>>(i)
                .map(|v| v.map_or(Value::Null, Value::Int)),
            ColumnType::Text => row
                .get::<_, Option<String>>(i)
                .map(|v| v.map_or(Value::Null, Value::Text)),
        };
        stmt.query_map(params_from_iter(params.iter()), |row| {
            let values = types.iter().enumerate().map(|(i, ty)| value(row, i, *ty));
            values.collect()
        })
        .and_then(Iterator::collect)
        .map_err(during(sql))
    }

    fn insert_rows(&mut self, table: Table, rows: &[Row]) -> Result<u64> {
        let def = table.def();
        let (at, names): (Vec<usize>, Vec<&str>) = inserted(def).map(|(i, c)| (i, c.name)).unzip();
        let marks: Vec<String> = (1..=names.len()).map(|i| format!("?{i}")).collect();
        let sql = format!(
            "INSERT INTO {} ({}) VALUES ({}) ON CONFLICT DO NOTHING",
            def.name,
            names.join(", "),
            marks.join(", ")
        );
        let mut stmt = self.sends(&sql)?;
        let mut inserted = 0;
        for row in rows {
            let values = at.iter().filter_map(|i| row.values().get(*i));
            inserted += stmt
                .execute(params_from_iter(values))
                .map_err(during(&sql))? as u64;
        }
        Ok(inserted)
    }

    fn raise_rows(
        &mut self,
        table: Table,
        key: &'static str,
        column: &'static str,
        to: &[(Value, i64)],
    ) -> Result<u64> {
        let sql = format!(
            "UPDATE {} SET {column} = ?2 WHERE {key} = ?1 AND {column} < ?2",
            table.def().name,
        );
        let mut stmt = self.sends(&sql)?;
        let mut raised = 0;
        for (key, high) in to {
            let bound = [key, &Value::Int(*high)];
            raised += stmt
                .execute(params_from_iter(bound))
                .map_err(during(&sql))? as u64;
        }
        Ok(raised)
    }
}

#[cfg(test)]
#[path = "sqlite.test.rs"]
mod tests;
