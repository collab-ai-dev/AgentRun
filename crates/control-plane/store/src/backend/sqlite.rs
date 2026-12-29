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
use rusqlite::{Connection, ErrorCode, OpenFlags, params_from_iter};
use snafu::ResultExt;

use super::sql::{
    Dialect, Engine, Param, Taken, create_statements, drawn_epoch, highest_stamp, inserted,
};
use super::{Access, Clock, Horizon, Purpose, Row, Tx, Value, in_time, start_of};
use crate::error::{
    BackendSnafu, CommitUnknownSnafu, ContendedSnafu, FileLockedSnafu, InvariantSnafu,
    LayoutMismatchSnafu, ReadFileSnafu, Result, StampsAheadSnafu, StoreError, UnavailableSnafu,
    WrongDatabaseSnafu,
};
use crate::schema::{ColumnType, LAYOUT, Table};

/// The statements a connection keeps prepared.
const STATEMENT_CACHE: usize = 1024;

/// An open SQLite database.
pub struct SqliteDatabase {
    path: Option<PathBuf>,
    conn: Mutex<Connection>,
    _lock: Option<Held>,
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

/// `<file>.lock`, held. A child that this process forks has the descriptor too until it executes its
/// program, so a close alone would leave the file locked that long: the lock is let go by name.
struct Held(File);

impl Drop for Held {
    fn drop(&mut self) {
        // A file that does not unlock is closed next, which lets go of it too.
        let _ = self.0.unlock();
    }
}

/// Holds `<file>.lock`: one process has the database.
fn hold(path: &Path) -> Result<Held> {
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
        Ok(()) => Ok(Held(lock)),
        Err(TryLockError::WouldBlock) => FileLockedSnafu { path: lock_path }.fail(),
        Err(TryLockError::Error(error)) => Err(error).context(ReadFileSnafu { path: lock_path }),
    }
}

impl SqliteDatabase {
    /// Opens (or creates) the database file at `path`: holds `<file>.lock`, sets the pragmas, and
    /// declares the layout.
    pub fn open(path: &Path, clock: Arc<dyn Clock>) -> Result<Self> {
        let lock = hold(path)?;
        let conn = Connection::open(path).map_err(classify)?;
        Self::prepare(conn, Some(path.to_owned()), Some(lock), clock)
    }

    /// Opens the database file at `path` for `purpose`. Only a store that serves makes one where
    /// none is; a reader holds no lock, so it reads beside the store.
    pub fn open_for(path: &Path, clock: Arc<dyn Clock>, purpose: Purpose) -> Result<Self> {
        let (flags, lock) = match purpose {
            Purpose::Serve => return Self::open(path, clock),
            Purpose::Read => (OpenFlags::SQLITE_OPEN_READ_ONLY, None),
            Purpose::Repair => (OpenFlags::SQLITE_OPEN_READ_WRITE, Some(path)),
        };
        std::fs::metadata(path).context(ReadFileSnafu { path })?;
        let lock = lock.map(hold).transpose()?;
        let conn = Connection::open_with_flags(path, flags | OpenFlags::SQLITE_OPEN_NO_MUTEX)
            .map_err(classify)?;
        bounded(&conn)?;
        if tables_of(&conn)?.is_empty() {
            let what = format!("{} holds no store", path.display());
            return WrongDatabaseSnafu { what }.fail();
        }
        Ok(SqliteDatabase {
            path: Some(path.to_owned()),
            conn: Mutex::new(conn),
            _lock: lock,
            clock,
        })
    }

    /// Declares the layout in the file at `path`, which holds no table, and runs `body` in the same
    /// transaction. Foreign keys are checked at its end: a row may name one loaded after it.
    pub fn fill(
        path: &Path,
        clock: Arc<dyn Clock>,
        body: &mut dyn FnMut(&mut dyn Tx) -> Result<()>,
    ) -> Result<()> {
        let lock = hold(path)?;
        let conn = Connection::open(path).map_err(classify)?;
        write_ahead(&conn)?;
        bounded(&conn)?;
        let db = SqliteDatabase {
            path: Some(path.to_owned()),
            conn: Mutex::new(conn),
            _lock: Some(lock),
            clock,
        };
        let empty = |conn: &Connection| {
            if !tables_of(conn)?.is_empty() {
                let what = format!(
                    "{} holds tables: a restore needs an empty one",
                    path.display()
                );
                return WrongDatabaseSnafu { what }.fail();
            }
            declare_in(conn)?;
            conn.execute_batch("PRAGMA defer_foreign_keys=ON")
                .map_err(classify)
        };
        db.run(Access::Write, None, &empty, body)
    }

    /// An in-memory database, for tests of the logic layer.
    pub fn open_in_memory(clock: Arc<dyn Clock>) -> Result<Self> {
        let conn = Connection::open_in_memory().map_err(classify)?;
        Self::prepare(conn, None, None, clock)
    }

    fn prepare(
        conn: Connection,
        path: Option<PathBuf>,
        lock: Option<Held>,
        clock: Arc<dyn Clock>,
    ) -> Result<Self> {
        conn.set_prepared_statement_cache_capacity(STATEMENT_CACHE);
        if path.is_some() {
            write_ahead(&conn)?;
        }
        bounded(&conn)?;
        declare(&conn)?;
        let db = SqliteDatabase {
            path,
            conn: Mutex::new(conn),
            _lock: lock,
            clock,
        };
        db.check_stamps()?;
        Ok(db)
    }

    /// Refuses a file whose rows hold stamps above its counter.
    pub fn check_stamps(&self) -> Result<()> {
        let sql = format!(
            "SELECT coalesce(({}), 0), value FROM stamps WHERE name = 'tx'",
            highest_stamp()
        );
        let read = |r: &rusqlite::Row<'_>| Ok((r.get(0)?, r.get(1)?));
        let conn = self.conn.lock();
        let (stored, reached): (i64, i64) = conn.query_row(&sql, [], read).map_err(during(&sql))?;
        if stored > reached {
            return StampsAheadSnafu { stored, reached }.fail();
        }
        Ok(())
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

    /// Runs `body` as one transaction that sends no statement after `deadline`. A body that panics
    /// leaves no transaction open: the guard rolls it back as the panic unwinds.
    pub fn transaction_by(
        &self,
        access: Access,
        deadline: Option<Instant>,
        body: &mut dyn FnMut(&mut dyn Tx) -> Result<()>,
    ) -> Result<()> {
        self.run(access, deadline, &|_| Ok(()), body)
    }

    /// Runs `first` and then `body` as one transaction.
    fn run(
        &self,
        access: Access,
        deadline: Option<Instant>,
        first: &dyn Fn(&Connection) -> Result<()>,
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
            first(&conn).and_then(|()| body(&mut tx))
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

/// Keeps the writes beside the file, so readers and the writer never wait for each other.
fn write_ahead(conn: &Connection) -> Result<()> {
    let mode: String = conn
        .query_row("PRAGMA journal_mode=WAL", [], |r| r.get(0))
        .map_err(classify)?;
    if mode.eq_ignore_ascii_case("wal") {
        return Ok(());
    }
    let reason = format!("journal_mode is {mode}, not wal");
    BackendSnafu { reason }.fail()
}

fn bounded(conn: &Connection) -> Result<()> {
    conn.execute_batch("PRAGMA foreign_keys=ON; PRAGMA synchronous=FULL; PRAGMA busy_timeout=5000;")
        .map_err(classify)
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

/// The tables of the file, which are of this build's layout.
fn tables_of(conn: &Connection) -> Result<Vec<String>> {
    let sql = "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'";
    let mut stmt = conn.prepare(sql).map_err(classify)?;
    let existing: Vec<String> = stmt
        .query_map([], |r| r.get(0))
        .and_then(Iterator::collect)
        .map_err(classify)?;
    if existing.is_empty() {
        return Ok(existing);
    }
    let layout_table = Table::StoreLayout.def().name;
    let mut found = None;
    if existing.iter().any(|t| t == layout_table) {
        found = conn
            .query_row("SELECT max(layout) FROM store_layout", [], |r| r.get(0))
            .map_err(classify)?;
    }
    if found != Some(LAYOUT) {
        return LayoutMismatchSnafu {
            found: found.map_or_else(|| "none".to_owned(), |f: i64| f.to_string()),
            expected: LAYOUT,
        }
        .fail();
    }
    Ok(existing)
}

fn declare_in(conn: &Connection) -> Result<()> {
    let existing = tables_of(conn)?;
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
        let row = (LAYOUT, drawn_epoch());
        conn.execute("INSERT INTO store_layout VALUES (?1, ?2, 0)", row)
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

/// The columns of a row, which are of `types`.
fn values_of(row: &rusqlite::Row<'_>, types: &[ColumnType]) -> rusqlite::Result<Vec<Value>> {
    let value = |(i, ty): (usize, &ColumnType)| match ty {
        ColumnType::Int | ColumnType::Serial => {
            let held = row.get::<_, Option<i64>>(i)?;
            Ok(held.map_or(Value::Null, Value::Int))
        }
        ColumnType::Text => {
            let held = row.get::<_, Option<String>>(i)?;
            Ok(held.map_or(Value::Null, Value::Text))
        }
    };
    types.iter().enumerate().map(value).collect()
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

    fn horizon(&mut self) -> Result<Horizon> {
        let sql = "SELECT epoch, value FROM store_layout, stamps WHERE name = 'tx'";
        let read = |r: &rusqlite::Row<'_>| {
            Ok(Horizon {
                epoch: r.get(0)?,
                stamp: r.get(1)?,
            })
        };
        let mut stmt = self.sends(sql)?;
        stmt.query_row([], read).map_err(during(sql))
    }

    fn new_epoch(&mut self) -> Result<String> {
        let lift = format!(
            "UPDATE stamps SET value = max(value, coalesce(({}), 0)) WHERE name = 'tx'",
            highest_stamp()
        );
        self.execute(&lift, &[])?;
        let epoch = drawn_epoch();
        let drawn = Param::One(Value::text(&epoch));
        self.execute("UPDATE store_layout SET epoch = ?1", &[drawn])?;
        self.stamp = None;
        Ok(epoch)
    }

    fn stream(
        &mut self,
        _table: Table,
        sql: &str,
        types: &[ColumnType],
        visit: &mut dyn FnMut(Vec<Value>) -> Result<()>,
    ) -> Result<()> {
        let mut stmt = self.sends(sql)?;
        let mut rows = stmt.query([]).map_err(during(sql))?;
        while let Some(row) = rows.next().map_err(during(sql))? {
            visit(values_of(row, types).map_err(during(sql))?)?;
        }
        Ok(())
    }

    fn load_rows(&mut self, table: Table, rows: &[Row]) -> Result<()> {
        let def = table.def();
        let marks: Vec<String> = (1..=def.columns.len()).map(|i| format!("?{i}")).collect();
        let sql = format!(
            "INSERT OR REPLACE INTO {} VALUES ({})",
            def.name,
            marks.join(", ")
        );
        let mut stmt = self.sends(&sql)?;
        for row in rows {
            stmt.execute(params_from_iter(row.values()))
                .map_err(during(&sql))?;
        }
        Ok(())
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
        stmt.query_map(params_from_iter(params.iter()), |row| values_of(row, types))
            .and_then(Iterator::collect)
            .map_err(during(sql))
    }

    fn insert_rows(&mut self, table: Table, rows: &[Row], taken: Taken) -> Result<u64> {
        let def = table.def();
        let (at, names): (Vec<usize>, Vec<&str>) = inserted(def).map(|(i, c)| (i, c.name)).unzip();
        let marks: Vec<String> = (1..=names.len()).map(|i| format!("?{i}")).collect();
        let sql = format!(
            "INSERT INTO {} ({}) VALUES ({}) {}",
            def.name,
            names.join(", "),
            marks.join(", "),
            taken.text(def)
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
