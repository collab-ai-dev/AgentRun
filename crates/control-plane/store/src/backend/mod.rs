//! The one transaction interface both backends implement: typed rows of the declared tables, row
//! locks, the clock, the stamp and the horizon. Every table, fence, validation and transition is
//! written once over [`Tx`]; the text of every statement is rendered in one place, [`sql`], and run
//! by [`sqlite`] and [`postgres`].

use std::sync::Arc;
use std::time::Instant;

use crate::error::{InvariantSnafu, Result, TimedOutSnafu};
use crate::schema::{ColumnType, Table};

pub mod postgres;
mod postgres_tls;
mod sql;
pub mod sqlite;

/// One value of a column.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Value {
    Null,
    Int(i64),
    Text(String),
}

impl Value {
    /// A text value.
    pub fn text(text: impl Into<String>) -> Self {
        Value::Text(text.into())
    }

    /// A text value, or null.
    pub fn opt_text(text: Option<impl Into<String>>) -> Self {
        text.map_or(Value::Null, |t| Value::Text(t.into()))
    }

    /// An integer value, or null.
    pub fn opt_int(value: Option<i64>) -> Self {
        value.map_or(Value::Null, Value::Int)
    }
}

impl From<i64> for Value {
    fn from(value: i64) -> Self {
        Value::Int(value)
    }
}

impl From<bool> for Value {
    fn from(value: bool) -> Self {
        Value::Int(i64::from(value))
    }
}

impl From<&str> for Value {
    fn from(value: &str) -> Self {
        Value::Text(value.to_owned())
    }
}

impl From<String> for Value {
    fn from(value: String) -> Self {
        Value::Text(value)
    }
}

impl From<&String> for Value {
    fn from(value: &String) -> Self {
        Value::Text(value.clone())
    }
}

/// One row of a table: its values in the table's column order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    table: Table,
    values: Vec<Value>,
}

impl Row {
    /// A row of `table` from its values in column order.
    pub fn new(table: Table, values: Vec<Value>) -> Result<Self> {
        let def = table.def();
        if values.len() != def.columns.len() {
            return InvariantSnafu {
                what: def.name,
                detail: format!("{} values for {} columns", values.len(), def.columns.len()),
            }
            .fail();
        }
        Ok(Row { table, values })
    }

    /// The row's table.
    pub fn table(&self) -> Table {
        self.table
    }

    /// The values in column order.
    pub fn values(&self) -> &[Value] {
        &self.values
    }

    /// The values of the key's columns.
    pub fn key(&self) -> Vec<Value> {
        self.table
            .def()
            .key_positions()
            .filter_map(|i| self.values.get(i).cloned())
            .collect()
    }

    pub(crate) fn at(&self, column: &str) -> Result<&Value> {
        let def = self.table.def();
        def.position(column)
            .and_then(|i| self.values.get(i))
            .ok_or_else(|| {
                InvariantSnafu {
                    what: def.name,
                    detail: format!("no column {column}"),
                }
                .build()
            })
    }

    /// An integer column.
    pub fn int(&self, column: &str) -> Result<i64> {
        match self.at(column)? {
            Value::Int(v) => Ok(*v),
            other => self.mistyped(column, other),
        }
    }

    /// An integer column that may be null.
    pub fn opt_int(&self, column: &str) -> Result<Option<i64>> {
        match self.at(column)? {
            Value::Int(v) => Ok(Some(*v)),
            Value::Null => Ok(None),
            other => self.mistyped(column, other),
        }
    }

    /// An integer column that counts: a damaged one is not read as none, which lets go of what
    /// is still held.
    pub fn count(&self, column: &str) -> Result<u64> {
        let value = self.int(column)?;
        u64::try_from(value).or_else(|_| self.mistyped(column, &Value::Int(value)))
    }

    /// An integer column that is 0 or 1.
    pub fn flag(&self, column: &str) -> Result<bool> {
        match self.at(column)? {
            Value::Int(0) => Ok(false),
            Value::Int(1) => Ok(true),
            other => self.mistyped(column, other),
        }
    }

    /// A text column.
    pub fn text(&self, column: &str) -> Result<&str> {
        match self.at(column)? {
            Value::Text(v) => Ok(v),
            other => self.mistyped(column, other),
        }
    }

    /// A text column that may be null.
    pub fn opt_text(&self, column: &str) -> Result<Option<&str>> {
        match self.at(column)? {
            Value::Text(v) => Ok(Some(v)),
            Value::Null => Ok(None),
            other => self.mistyped(column, other),
        }
    }

    /// Replaces one column's value.
    pub fn set(&mut self, column: &str, value: impl Into<Value>) -> Result<()> {
        let def = self.table.def();
        let Some(i) = def.position(column) else {
            return InvariantSnafu {
                what: def.name,
                detail: format!("no column {column}"),
            }
            .fail();
        };
        if let Some(slot) = self.values.get_mut(i) {
            *slot = value.into();
        }
        Ok(())
    }

    fn mistyped<T>(&self, column: &str, value: &Value) -> Result<T> {
        InvariantSnafu {
            what: self.table.def().name,
            detail: format!("column {column} holds {value:?}"),
        }
        .fail()
    }
}

/// How a statement locks the rows it reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lock {
    /// No lock: a read, or a row whose decision is not this transaction's.
    None,
    /// A fence checked without changing it (`FOR SHARE`).
    Share,
    /// A row the decision depends on (`FOR NO KEY UPDATE`).
    Update,
    /// Bounded collection that never waits on another writer (`FOR UPDATE SKIP LOCKED`).
    UpdateSkipLocked,
}

/// The values of one column of the rows a filter matches.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Of {
    pub table: Table,
    pub column: &'static str,
    pub filter: Vec<Cond>,
}

/// A comparison of one column.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cond {
    Eq(&'static str, Value),
    Ne(&'static str, Value),
    Lt(&'static str, Value),
    Le(&'static str, Value),
    Gt(&'static str, Value),
    Ge(&'static str, Value),
    /// One of a list, bound as one value: the statement is the same for every length.
    In(&'static str, Vec<Value>),
    /// One of another table's values.
    Within(&'static str, Of),
    IsNull(&'static str),
    NotNull(&'static str),
    /// The rows after this one in the order of these columns: where the last page of a list ended.
    After(&'static [&'static str], Vec<Value>),
    /// The rows before this one in the order of these columns: the same for a list that goes down.
    Before(&'static [&'static str], Vec<Value>),
}

/// The order of one column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    Asc,
    Desc,
}

/// A read of rows of one table.
#[derive(Clone, Debug)]
pub struct Select {
    pub table: Table,
    pub filter: Vec<Cond>,
    pub order: Vec<(&'static str, Order)>,
    pub limit: Option<i64>,
    pub lock: Lock,
}

impl Select {
    /// Every row of `table`, unordered.
    pub fn from(table: Table) -> Self {
        Select {
            table,
            filter: Vec::new(),
            order: Vec::new(),
            limit: None,
            lock: Lock::None,
        }
    }

    /// Adds a condition.
    pub fn when(mut self, cond: Cond) -> Self {
        self.filter.push(cond);
        self
    }

    /// Orders by a column, ascending.
    pub fn asc(mut self, column: &'static str) -> Self {
        self.order.push((column, Order::Asc));
        self
    }

    /// Orders by a column, descending.
    pub fn desc(mut self, column: &'static str) -> Self {
        self.order.push((column, Order::Desc));
        self
    }

    /// Reads at most `limit` rows.
    pub fn limit(mut self, limit: i64) -> Self {
        self.limit = Some(limit);
        self
    }

    /// Locks the rows read.
    pub fn lock(mut self, lock: Lock) -> Self {
        self.lock = lock;
        self
    }
}

/// What a transaction may do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// One snapshot, no writes.
    Read,
    /// Writes with explicit row locks.
    Write,
}

/// What a database is opened for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    /// A store serves it: an empty database is given the layout.
    Serve,
    /// It is read beside the store that serves it. Nothing is made where nothing is.
    Read,
    /// An operator changes what no call changes.
    Repair,
}

/// How far a feed may be read, and in which history.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Horizon {
    /// The history the stamps are of. A database loaded from a copy, and one that went on after a
    /// failover, have another: a stamp of the old history says nothing in the new one.
    pub epoch: String,
    /// The highest stamp at or below which every transaction has ended.
    pub stamp: i64,
}

/// One transaction of a store call. Every method runs inside it; nothing it does is seen outside
/// before the commit.
pub trait Tx {
    /// What the transaction may do.
    fn access(&self) -> Access;

    /// The statements this transaction has sent: each is a round trip to a networked database.
    fn statements(&self) -> u64;

    /// The store's clock in Unix milliseconds, read once per transaction: the first call reads it
    /// (after the caller's locks are held), and later calls answer the same time.
    fn now_ms(&mut self) -> Result<i64>;

    /// The stamp of this (write) transaction.
    fn stamp(&mut self) -> Result<i64>;

    /// The horizon of this transaction's snapshot.
    fn horizon(&mut self) -> Result<Horizon>;

    /// Starts a new history: draws an epoch, and lifts the next stamps above every stored one, so
    /// a feed answers each row that is there and none of them again. It waits for every write in
    /// flight to end.
    fn new_epoch(&mut self) -> Result<String>;

    /// Hands every row of a table to `visit`, in the order of its key and a few at a time,
    /// whatever its size.
    fn each(&mut self, table: Table, visit: &mut dyn FnMut(&Row) -> Result<()>) -> Result<()>;

    /// Writes the rows of a copy as they are, the columns the database numbers included. One whose
    /// key the layout made at its declaration replaces it.
    fn load(&mut self, table: Table, rows: &[Row]) -> Result<()>;

    /// One row by its key.
    fn get(&mut self, table: Table, key: &[Value], lock: Lock) -> Result<Option<Row>>;

    /// The rows a select names.
    fn select(&mut self, select: &Select) -> Result<Vec<Row>>;

    /// One column of the rows a select names, a value for each row.
    fn pluck(&mut self, select: &Select, column: &'static str) -> Result<Vec<Value>>;

    /// The different values of one column among the matching rows.
    fn distinct(
        &mut self,
        table: Table,
        column: &'static str,
        filter: &[Cond],
    ) -> Result<Vec<Value>>;

    /// The same where the column is the first one of an index that the filter may use: one step in
    /// the index for each value, however many rows hold it.
    fn distinct_by_steps(
        &mut self,
        table: Table,
        column: &'static str,
        filter: &[Cond],
    ) -> Result<Vec<Value>>;

    /// Those of `values` that some row holds in `column`, but no row that one of `but` matches as
    /// well. Each value is looked up by itself: one that many rows hold costs what one row costs.
    fn held_without(
        &mut self,
        table: Table,
        column: &'static str,
        values: &[Value],
        but: &[Vec<Cond>],
    ) -> Result<Vec<Value>>;

    /// How many rows match.
    fn count(&mut self, table: Table, filter: &[Cond]) -> Result<i64>;

    /// How many rows match, by the values of one column, in that column's order.
    fn count_by(
        &mut self,
        table: Table,
        column: &'static str,
        filter: &[Cond],
    ) -> Result<Vec<(Value, i64)>>;

    /// The largest value of an integer column among the matching rows.
    fn max(&mut self, table: Table, column: &'static str, filter: &[Cond]) -> Result<Option<i64>>;

    /// Inserts a row; a key inserted first by another transaction is `contended`.
    fn insert(&mut self, row: &Row) -> Result<()>;

    /// Inserts a row unless one of its key or of a unique index is there; whether it was
    /// inserted. A column the database numbers is left to it, whatever the row holds.
    fn insert_new(&mut self, row: &Row) -> Result<bool>;

    /// [`Tx::insert_new`] of many rows of one table; how many were inserted. The rows are inserted
    /// in the order given: writers that meet on their keys sort them, and never wait in a circle.
    fn insert_all(&mut self, table: Table, rows: &[Row]) -> Result<u64>;

    /// Writes these rows of one table, each in place of the one with its key where there is one,
    /// in the order given and in one statement. A caller holds the lock of each row that is there.
    fn replace_all(&mut self, table: Table, rows: &[Row]) -> Result<()>;

    /// Replaces the row with the same key; whether one was there.
    fn update(&mut self, row: &Row) -> Result<bool>;

    /// Sets columns of the matching rows; how many rows.
    fn update_where(
        &mut self,
        table: Table,
        filter: &[Cond],
        sets: &[(&'static str, Value)],
    ) -> Result<u64>;

    /// Sets `column` of the row whose `key` column is each value to the number beside it, where the
    /// row holds a lower one; how many rows moved.
    fn raise(
        &mut self,
        table: Table,
        key: &'static str,
        column: &'static str,
        to: &[(Value, i64)],
    ) -> Result<u64>;

    /// Deletes the row with this key; whether one was there.
    fn delete(&mut self, table: Table, key: &[Value]) -> Result<bool>;

    /// Deletes the matching rows; how many.
    fn delete_where(&mut self, table: Table, filter: &[Cond]) -> Result<u64>;

    /// Adds `delta` to an integer column in place; the new value, or `None` with no row.
    fn add(
        &mut self,
        table: Table,
        key: &[Value],
        column: &'static str,
        delta: i64,
    ) -> Result<Option<i64>>;

    /// Adds `delta` to an integer column of the matching rows in place; how many rows.
    fn add_where(
        &mut self,
        table: Table,
        filter: &[Cond],
        column: &'static str,
        delta: i64,
    ) -> Result<u64>;
}

/// The start of a statement, on one line, for an error. The text holds placeholders and no value.
fn start_of(sql: &str) -> String {
    const SHOWN: usize = 96;
    let line = sql.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.char_indices().nth(SHOWN) {
        Some((end, _)) => format!("{}…", &line[..end]),
        None => line,
    }
}

/// Refuses a statement once `deadline` passed.
fn in_time(deadline: Option<Instant>, sql: &str) -> Result<()> {
    if deadline.is_none_or(|by| Instant::now() < by) {
        return Ok(());
    }
    TimedOutSnafu {
        reason: format!("the call's deadline passed before {}", start_of(sql)),
    }
    .fail()
}

/// A source of the store's time, for the backend that has no clock of its own.
pub trait Clock: Send + Sync + std::fmt::Debug {
    /// Unix milliseconds.
    fn now_ms(&self) -> i64;
}

/// The process's clock.
#[derive(Debug, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_ms(&self) -> i64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
            .unwrap_or(0)
    }
}

/// A clock a test sets.
#[derive(Debug)]
pub struct ManualClock {
    now: std::sync::atomic::AtomicI64,
}

impl ManualClock {
    /// A clock at `now_ms`.
    pub fn new(now_ms: i64) -> Self {
        ManualClock {
            now: std::sync::atomic::AtomicI64::new(now_ms),
        }
    }

    /// Moves the clock to `now_ms`.
    pub fn set(&self, now_ms: i64) {
        self.now.store(now_ms, std::sync::atomic::Ordering::SeqCst);
    }

    /// Moves the clock forward by `ms`.
    pub fn advance(&self, ms: i64) {
        self.now.fetch_add(ms, std::sync::atomic::Ordering::SeqCst);
    }
}

impl Clock for ManualClock {
    fn now_ms(&self) -> i64 {
        self.now.load(std::sync::atomic::Ordering::SeqCst)
    }
}

/// An open database of either backend.
#[derive(Debug)]
pub enum Database {
    Sqlite(sqlite::SqliteDatabase),
    Postgres(Box<postgres::PostgresDatabase>),
}

impl Database {
    /// Runs `body` as one transaction of `access`: commits when it answers `Ok`, rolls back
    /// otherwise.
    pub fn transaction(
        &self,
        access: Access,
        body: &mut dyn FnMut(&mut dyn Tx) -> Result<()>,
    ) -> Result<()> {
        self.transaction_by(access, None, body)
    }

    /// [`Database::transaction`] that sends no statement after `deadline`: its body then meets
    /// `timed_out`, and the transaction rolls back.
    pub fn transaction_by(
        &self,
        access: Access,
        deadline: Option<Instant>,
        body: &mut dyn FnMut(&mut dyn Tx) -> Result<()>,
    ) -> Result<()> {
        match self {
            Database::Sqlite(db) => db.transaction_by(access, deadline, body),
            Database::Postgres(db) => db.transaction_by(access, deadline, body),
        }
    }

    /// Drops every idle connection: a call that found the database unavailable runs again on a
    /// fresh one.
    pub fn drop_idle(&self) {
        match self {
            Database::Sqlite(_) => {}
            Database::Postgres(db) => db.drop_idle(),
        }
    }

    /// The backend's own checks of the database's storage: SQLite's integrity and foreign-key
    /// checks. PostgreSQL holds every foreign key as a constraint and owns its storage's recovery,
    /// so it answers none.
    pub fn storage_problems(&self) -> Result<Vec<String>> {
        match self {
            Database::Sqlite(db) => db.integrity(),
            Database::Postgres(_) => Ok(Vec::new()),
        }
    }

    /// Refuses a database whose rows hold stamps that its own counter has not come to.
    pub fn check_stamps(&self) -> Result<()> {
        match self {
            Database::Sqlite(db) => db.check_stamps(),
            Database::Postgres(db) => db.check_stamps(),
        }
    }

    /// The write transactions open longest on the server, for an operator to end: who has each and
    /// since when. SQLite has one writer and names none.
    pub fn oldest_transactions(&self) -> Result<Vec<String>> {
        match self {
            Database::Sqlite(_) => Ok(Vec::new()),
            Database::Postgres(db) => db.oldest_transactions(),
        }
    }

    /// The backend's name.
    pub fn backend(&self) -> &'static str {
        match self {
            Database::Sqlite(_) => "sqlite",
            Database::Postgres(_) => "postgres",
        }
    }
}

/// A shared database.
pub type SharedDatabase = Arc<Database>;

/// The type of a declared column.
fn column_type(table: Table, name: &str) -> ColumnType {
    let columns = table.def().columns;
    columns
        .iter()
        .find(|c| c.name == name)
        .map_or(ColumnType::Text, |c| c.ty)
}

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;
