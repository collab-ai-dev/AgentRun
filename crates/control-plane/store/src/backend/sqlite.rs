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

use parking_lot::Mutex;
use rusqlite::types::{ToSql, ToSqlOutput, ValueRef};
use rusqlite::{Connection, ErrorCode, params_from_iter};
use snafu::ResultExt;

use super::{Access, Clock, Cond, Lock, Order, Row, Select, Tx, Value};
use crate::error::{
    BackendSnafu, CommitUnknownSnafu, ContendedSnafu, FileLockedSnafu, LayoutMismatchSnafu,
    ReadFileSnafu, Result, StoreError, UnavailableSnafu,
};
use crate::schema::{ColumnType, LAYOUT, Partial, Table, TableDef};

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
    match &error {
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
            ErrorCode::CannotOpen | ErrorCode::SystemIoFailure | ErrorCode::DiskFull => {
                UnavailableSnafu { reason }.build()
            }
            _ => BackendSnafu { reason }.build(),
        },
        _ => BackendSnafu { reason }.build(),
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

fn sql_type(ty: ColumnType) -> &'static str {
    match ty {
        ColumnType::Int => "INTEGER",
        ColumnType::Text => "TEXT",
    }
}

/// The definitions of one table: the table, then each index.
fn create_statements(def: &TableDef) -> Vec<String> {
    let mut parts: Vec<String> = def
        .columns
        .iter()
        .map(|c| {
            format!(
                "{} {}{}",
                c.name,
                sql_type(c.ty),
                if c.nullable { "" } else { " NOT NULL" }
            )
        })
        .collect();
    parts.push(format!("PRIMARY KEY ({})", def.key.join(", ")));
    for fk in def.foreign_keys {
        let target = fk.table.def();
        parts.push(format!(
            "FOREIGN KEY ({}) REFERENCES {} ({})",
            fk.columns.join(", "),
            target.name,
            target.key.join(", ")
        ));
    }
    for check in def.checks {
        parts.push(format!("CHECK ({})", check.condition()));
    }
    let mut out = vec![format!(
        "CREATE TABLE {} ({}) STRICT",
        def.name,
        parts.join(", ")
    )];
    for index in def.indexes {
        let partial = match &index.partial {
            None => String::new(),
            Some(Partial::Equals(c, v)) => format!(" WHERE {c} = {v}"),
            Some(Partial::EqualsText(c, v)) => format!(" WHERE {c} = '{v}'"),
            Some(Partial::NotNull(c)) => format!(" WHERE {c} IS NOT NULL"),
        };
        out.push(format!(
            "CREATE {}INDEX {} ON {} ({}){}",
            if index.unique { "UNIQUE " } else { "" },
            index.name,
            def.name,
            index.columns.join(", "),
            partial
        ));
    }
    out
}

/// Renders a filter as `WHERE ...` with `?n` placeholders from `first`.
fn render_filter(filter: &[Cond], params: &mut Vec<Value>) -> String {
    if filter.is_empty() {
        return String::new();
    }
    let mut parts = Vec::with_capacity(filter.len());
    for cond in filter {
        let bind = |v: &Value, params: &mut Vec<Value>| {
            params.push(v.clone());
            format!("?{}", params.len())
        };
        let part = match cond {
            Cond::Eq(c, v) => format!("{c} = {}", bind(v, params)),
            Cond::Ne(c, v) => format!("{c} <> {}", bind(v, params)),
            Cond::Lt(c, v) => format!("{c} < {}", bind(v, params)),
            Cond::Le(c, v) => format!("{c} <= {}", bind(v, params)),
            Cond::Gt(c, v) => format!("{c} > {}", bind(v, params)),
            Cond::Ge(c, v) => format!("{c} >= {}", bind(v, params)),
            Cond::In(c, vs) if vs.is_empty() => format!("0 = 1 AND {c} IS NULL"),
            Cond::In(c, vs) => {
                let marks: Vec<String> = vs.iter().map(|v| bind(v, params)).collect();
                format!("{c} IN ({})", marks.join(", "))
            }
            Cond::IsNull(c) => format!("{c} IS NULL"),
            Cond::NotNull(c) => format!("{c} IS NOT NULL"),
        };
        parts.push(part);
    }
    format!(" WHERE {}", parts.join(" AND "))
}

fn key_filter(def: &TableDef, key: &[Value]) -> Vec<Cond> {
    def.key
        .iter()
        .zip(key.iter())
        .map(|(c, v)| Cond::Eq(c, v.clone()))
        .collect()
}

fn read_row(def: &TableDef, table: Table, row: &rusqlite::Row<'_>) -> rusqlite::Result<Vec<Value>> {
    let mut values = Vec::with_capacity(def.columns.len());
    for (i, column) in def.columns.iter().enumerate() {
        let value = match column.ty {
            ColumnType::Int => row
                .get::<_, Option<i64>>(i)?
                .map_or(Value::Null, Value::Int),
            ColumnType::Text => row
                .get::<_, Option<String>>(i)?
                .map_or(Value::Null, Value::Text),
        };
        values.push(value);
    }
    let _ = table;
    Ok(values)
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

    /// Runs `body` as one transaction. A body that panics leaves no transaction open: the guard
    /// rolls it back as the panic unwinds.
    pub fn transaction(
        &self,
        access: Access,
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
        for statement in create_statements(def) {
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
}

impl SqliteTx<'_> {
    fn query(&self, def: &TableDef, table: Table, sql: &str, params: &[Value]) -> Result<Vec<Row>> {
        let mut stmt = self.conn.prepare_cached(sql).map_err(classify)?;
        let mut rows = stmt
            .query(params_from_iter(params.iter()))
            .map_err(classify)?;
        let mut out = Vec::new();
        while let Some(row) = rows.next().map_err(classify)? {
            let values = read_row(def, table, row).map_err(classify)?;
            out.push(Row::new(table, values)?);
        }
        Ok(out)
    }

    fn execute(&self, sql: &str, params: &[Value]) -> Result<usize> {
        let mut stmt = self.conn.prepare_cached(sql).map_err(classify)?;
        stmt.execute(params_from_iter(params.iter()))
            .map_err(classify)
    }

    fn columns(def: &TableDef) -> String {
        def.columns
            .iter()
            .map(|c| c.name)
            .collect::<Vec<_>>()
            .join(", ")
    }
}

impl Tx for SqliteTx<'_> {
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

    fn get(&mut self, table: Table, key: &[Value], _lock: Lock) -> Result<Option<Row>> {
        let def = table.def();
        let mut params = Vec::new();
        let filter = render_filter(&key_filter(def, key), &mut params);
        let sql = format!("SELECT {} FROM {}{}", Self::columns(def), def.name, filter);
        Ok(self.query(def, table, &sql, &params)?.into_iter().next())
    }

    fn select(&mut self, select: &Select) -> Result<Vec<Row>> {
        let def = select.table.def();
        let mut params = Vec::new();
        let filter = render_filter(&select.filter, &mut params);
        let mut sql = format!("SELECT {} FROM {}{}", Self::columns(def), def.name, filter);
        if !select.order.is_empty() {
            let order: Vec<String> = select
                .order
                .iter()
                .map(|(c, o)| match o {
                    Order::Asc => format!("{c} ASC"),
                    Order::Desc => format!("{c} DESC"),
                })
                .collect();
            sql.push_str(&format!(" ORDER BY {}", order.join(", ")));
        }
        if let Some(limit) = select.limit {
            sql.push_str(&format!(" LIMIT {}", limit.max(0)));
        }
        self.query(def, select.table, &sql, &params)
    }

    fn count(&mut self, table: Table, filter: &[Cond]) -> Result<i64> {
        let def = table.def();
        let mut params = Vec::new();
        let filter = render_filter(filter, &mut params);
        let sql = format!("SELECT count(*) FROM {}{}", def.name, filter);
        let mut stmt = self.conn.prepare_cached(&sql).map_err(classify)?;
        stmt.query_row(params_from_iter(params.iter()), |r| r.get(0))
            .map_err(classify)
    }

    fn count_by(
        &mut self,
        table: Table,
        column: &'static str,
        filter: &[Cond],
    ) -> Result<Vec<(Value, i64)>> {
        let def = table.def();
        let ty = super::column_def(def, column).map_or(ColumnType::Text, |c| c.ty);
        let mut params = Vec::new();
        let filter = render_filter(filter, &mut params);
        let sql = format!(
            "SELECT {column}, count(*) FROM {}{} GROUP BY {column} ORDER BY {column}",
            def.name, filter
        );
        let mut stmt = self.conn.prepare_cached(&sql).map_err(classify)?;
        let mut rows = stmt
            .query(params_from_iter(params.iter()))
            .map_err(classify)?;
        let mut out = Vec::new();
        while let Some(row) = rows.next().map_err(classify)? {
            let key = match ty {
                ColumnType::Int => row
                    .get::<_, Option<i64>>(0)
                    .map_err(classify)?
                    .map_or(Value::Null, Value::Int),
                ColumnType::Text => row
                    .get::<_, Option<String>>(0)
                    .map_err(classify)?
                    .map_or(Value::Null, Value::Text),
            };
            out.push((key, row.get::<_, i64>(1).map_err(classify)?));
        }
        Ok(out)
    }

    fn max(&mut self, table: Table, column: &'static str, filter: &[Cond]) -> Result<Option<i64>> {
        let def = table.def();
        let mut params = Vec::new();
        let filter = render_filter(filter, &mut params);
        let sql = format!("SELECT max({column}) FROM {}{}", def.name, filter);
        let mut stmt = self.conn.prepare_cached(&sql).map_err(classify)?;
        stmt.query_row(params_from_iter(params.iter()), |r| r.get(0))
            .map_err(classify)
    }

    fn insert(&mut self, row: &Row) -> Result<()> {
        let def = row.table().def();
        let marks: Vec<String> = (1..=def.columns.len()).map(|i| format!("?{i}")).collect();
        let sql = format!(
            "INSERT INTO {} ({}) VALUES ({})",
            def.name,
            Self::columns(def),
            marks.join(", ")
        );
        self.execute(&sql, row.values()).map(drop)
    }

    fn update(&mut self, row: &Row) -> Result<bool> {
        let def = row.table().def();
        let mut params: Vec<Value> = Vec::new();
        let mut sets = Vec::new();
        for (column, value) in def.columns.iter().zip(row.values()) {
            if def.key.contains(&column.name) {
                continue;
            }
            params.push(value.clone());
            sets.push(format!("{} = ?{}", column.name, params.len()));
        }
        let filter = render_filter(&key_filter(def, &row.key()), &mut params);
        let sql = format!("UPDATE {} SET {}{}", def.name, sets.join(", "), filter);
        Ok(self.execute(&sql, &params)? > 0)
    }

    fn delete(&mut self, table: Table, key: &[Value]) -> Result<bool> {
        let def = table.def();
        let mut params = Vec::new();
        let filter = render_filter(&key_filter(def, key), &mut params);
        let sql = format!("DELETE FROM {}{}", def.name, filter);
        Ok(self.execute(&sql, &params)? > 0)
    }

    fn delete_where(&mut self, table: Table, filter: &[Cond]) -> Result<u64> {
        let def = table.def();
        let mut params = Vec::new();
        let filter = render_filter(filter, &mut params);
        let sql = format!("DELETE FROM {}{}", def.name, filter);
        Ok(self.execute(&sql, &params)? as u64)
    }

    fn add(
        &mut self,
        table: Table,
        key: &[Value],
        column: &'static str,
        delta: i64,
    ) -> Result<Option<i64>> {
        let def = table.def();
        let mut params = vec![Value::Int(delta)];
        let filter = render_filter(&key_filter(def, key), &mut params);
        let sql = format!(
            "UPDATE {} SET {column} = {column} + ?1{} RETURNING {column}",
            def.name, filter
        );
        let mut stmt = self.conn.prepare_cached(&sql).map_err(classify)?;
        let mut rows = stmt
            .query(params_from_iter(params.iter()))
            .map_err(classify)?;
        match rows.next().map_err(classify)? {
            Some(row) => Ok(Some(row.get(0).map_err(classify)?)),
            None => Ok(None),
        }
    }
}

#[cfg(test)]
#[path = "sqlite.test.rs"]
mod tests;
