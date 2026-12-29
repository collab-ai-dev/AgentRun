//! The PostgreSQL backend, for production: any number of store replicas serve one database.
//!
//! A read is `REPEATABLE READ READ ONLY` (one snapshot); a write is `READ COMMITTED` with explicit
//! row locks. Text columns are `TEXT COLLATE "C"`, so text orders by bytes. The stamp of a write
//! is its transaction ID above the offset the layout's row holds, and a reader's horizon is one
//! below the `xmin` of its snapshot, above the same offset.
//!
//! The feed epoch is the layout row's, with the server's timeline: a standby that took over and a
//! server restored to a point in time are of a new timeline, so a failover that lost commits is a
//! new history without anybody saying so. A copy loaded by its rows is not: its stamps are above
//! the new server's transaction IDs, and a store refuses it until an operator draws a new epoch.

use std::fmt;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ahash::AHashMap;
use parking_lot::Mutex;
use postgres::config::{Host, SslMode};
use postgres::error::SqlState;
use postgres::types::{IsNull, ToSql, Type, WasNull, WrongType, to_sql_checked};
use postgres::{Client, Config, GenericClient, NoTls, Statement};

use super::postgres_tls::PostgresTls;
use super::sql::{
    Dialect, Engine, Param, Taken, create_statements, drawn_epoch, highest_stamp, inserted,
};
use super::{Access, Clock, Horizon, Purpose, Row, Tx, Value, in_time, start_of};
use crate::call::Counted;
use crate::error::{
    BackendSnafu, CommitUnknownSnafu, ConfigSnafu, ContendedSnafu, InvariantSnafu,
    LayoutMismatchSnafu, Refusal, Result, StampsAheadSnafu, StoreError, TimedOutSnafu,
    TooFewConnectionsSnafu, UnavailableSnafu, WrongDatabaseSnafu, refusal,
};
use crate::metrics::METRICS;
use crate::schema::{Column, ColumnType, LAYOUT, Table};

/// Statements one connection keeps prepared.
const STATEMENT_CACHE: usize = 1024;
/// The connect timeout.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
/// A statement's bound.
const STATEMENT_TIMEOUT_MS: u64 = 10_000;
/// A row wait's bound.
const LOCK_TIMEOUT_MS: u64 = 5_000;
/// A transaction's bound at the server, for one whose client sends nothing more. A call ends before.
const TRANSACTION_TIMEOUT_MS: u64 = 15_000;
/// The first server that bounds a transaction.
const BOUNDS_TRANSACTIONS: i64 = 170_000;
/// The code of a transaction the server ended at its bound.
const TRANSACTION_TIMEOUT: &str = "25P04";
/// How long an operator's change of the layout's row waits for the writes in flight.
const REPAIR_WAIT_MS: u64 = 60_000;
/// The rows one round trip of a read of a whole table brings.
const WHOLE_READ_ROWS: usize = 1_000;
/// The timeline of a server that does not say its own.
const NO_TIMELINE: &str = "0";
/// The connections a replica opens beside those of its call threads: the one that asks whether the
/// database answers.
const BESIDE_CALLS: i64 = 1;

/// How the store reaches its database.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Transport {
    /// TLS checked against a CA file.
    Tls { ca_file: std::path::PathBuf },
    /// Cleartext to a loopback host only.
    LoopbackCleartext,
    /// Cleartext to a proxy that carries TLS for the store.
    TrustedProxy,
}

/// How the name of a schema starts that a test run makes and drops: no other schema is ever dropped.
pub const SCRATCH_PREFIX: &str = "agentrun_scratch_";

/// What a PostgreSQL database is opened with.
#[derive(Clone)]
pub struct PostgresSettings {
    /// The connection string, as read from a file only its owner can read.
    pub url: String,
    /// The transport.
    pub transport: Transport,
    /// The schema every table lives in.
    pub schema: String,
    /// Calls that run at once in one replica: the connections one replica opens at most.
    pub call_threads: usize,
    /// The replicas that serve the database.
    pub replicas: usize,
    /// The connections left to the server's other users.
    pub reserve_connections: usize,
}

impl fmt::Debug for PostgresSettings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PostgresSettings")
            .field("transport", &self.transport)
            .field("schema", &self.schema)
            .field("call_threads", &self.call_threads)
            .field("replicas", &self.replicas)
            .field("reserve_connections", &self.reserve_connections)
            .finish_non_exhaustive()
    }
}

struct Connection {
    client: Client,
    statements: AHashMap<String, Statement>,
    /// The timeline of the server at the other end, which no session outlives.
    timeline: String,
    _open: Counted,
}

/// A connection that no transaction uses.
struct Idle {
    conn: Connection,
    _idle: Counted,
}

impl Idle {
    fn new(conn: Connection) -> Self {
        Idle {
            conn,
            _idle: Counted::one(METRICS.connections_idle.with(())),
        }
    }
}

/// An open PostgreSQL database.
pub struct PostgresDatabase {
    config: Config,
    settings: PostgresSettings,
    purpose: Purpose,
    idle: Mutex<Vec<Idle>>,
    /// Whether the server bounds a transaction itself.
    bounds_transactions: bool,
    /// The connector of the `tls` transport; cleartext where `None`.
    tls: Option<PostgresTls>,
    /// The clock a transaction reads its time from; the database server's where `None`.
    clock: Option<Arc<dyn Clock>>,
}

impl Drop for PostgresDatabase {
    fn drop(&mut self) {
        // Closing a synchronous client blocks on a runtime of its own, which a thread that drives
        // async tasks may not do: there, the idle connections close on a plain thread.
        let idle = std::mem::take(&mut *self.idle.lock());
        if idle.is_empty() || tokio::runtime::Handle::try_current().is_err() {
            return;
        }
        let closing = std::thread::Builder::new()
            .name("store-pg-close".to_owned())
            .spawn(move || drop(idle));
        if let Ok(closing) = closing {
            let _ = closing.join();
        }
    }
}

impl fmt::Debug for PostgresDatabase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PostgresDatabase")
            .field("settings", &self.settings)
            .finish_non_exhaustive()
    }
}

/// An error with each of its causes: the driver's own text names only the kind of failure.
fn describe(error: &postgres::Error) -> String {
    let mut reason = error.to_string();
    let mut cause = std::error::Error::source(error);
    while let Some(next) = cause {
        reason.push_str(": ");
        reason.push_str(&next.to_string());
        cause = next.source();
    }
    reason
}

/// Whether the answer to a COMMIT says that the transaction was rolled back. Only these codes
/// prove it: a server that stops can end a session with a code of its own after it committed.
fn rolled_back(error: &postgres::Error) -> bool {
    error.code().is_some_and(|code| {
        *code == SqlState::T_R_SERIALIZATION_FAILURE
            || *code == SqlState::T_R_DEADLOCK_DETECTED
            || *code == SqlState::QUERY_CANCELED
            || *code == SqlState::LOCK_NOT_AVAILABLE
            || code.code().starts_with("23")
    })
}

fn classify(error: postgres::Error) -> StoreError {
    let reason = describe(&error);
    classed(&error, reason)
}

/// The error of a statement, which it names.
fn during(sql: &str) -> impl Fn(postgres::Error) -> StoreError {
    move |error| {
        let reason = format!("{}, in {}", describe(&error), start_of(sql));
        classed(&error, reason)
    }
}

/// Whether the driver could not take a value as what its column or parameter is: a defect, which
/// another try meets again.
fn unreadable(error: &postgres::Error) -> bool {
    let mut cause = std::error::Error::source(error);
    while let Some(next) = cause {
        if next.is::<WrongType>() || next.is::<WasNull>() || next.is::<std::str::Utf8Error>() {
            return true;
        }
        cause = next.source();
    }
    false
}

fn classed(error: &postgres::Error, reason: String) -> StoreError {
    let Some(code) = error.code() else {
        if !error.is_closed() && unreadable(error) {
            return InvariantSnafu {
                what: "row",
                detail: reason,
            }
            .build();
        }
        return UnavailableSnafu { reason }.build();
    };
    if *code == SqlState::T_R_DEADLOCK_DETECTED
        || *code == SqlState::T_R_SERIALIZATION_FAILURE
        || *code == SqlState::UNIQUE_VIOLATION
    {
        return ContendedSnafu { reason }.build();
    }
    if *code == SqlState::QUERY_CANCELED
        || *code == SqlState::LOCK_NOT_AVAILABLE
        || code.code() == TRANSACTION_TIMEOUT
    {
        return TimedOutSnafu { reason }.build();
    }
    // A text of the request: PostgreSQL stores none with a NUL character.
    if *code == SqlState::CHARACTER_NOT_IN_REPERTOIRE {
        return refusal(Refusal::InvalidRequest, "a text holds a NUL character");
    }
    let class = &code.code()[..2];
    if class == "08"
        || *code == SqlState::ADMIN_SHUTDOWN
        || *code == SqlState::CRASH_SHUTDOWN
        || *code == SqlState::CANNOT_CONNECT_NOW
        || *code == SqlState::READ_ONLY_SQL_TRANSACTION
        || *code == SqlState::TOO_MANY_CONNECTIONS
    {
        return UnavailableSnafu { reason }.build();
    }
    BackendSnafu { reason }.build()
}

impl ToSql for Param {
    fn to_sql(
        &self,
        ty: &Type,
        out: &mut bytes::BytesMut,
    ) -> std::result::Result<IsNull, Box<dyn std::error::Error + Sync + Send>> {
        match self {
            Param::One(value) => value.to_sql(ty, out),
            Param::List(values) => values.to_sql(ty, out),
        }
    }

    fn accepts(ty: &Type) -> bool {
        <Value as ToSql>::accepts(ty) || <Vec<Value> as ToSql>::accepts(ty)
    }

    to_sql_checked!();
}

impl ToSql for Value {
    fn to_sql(
        &self,
        ty: &Type,
        out: &mut bytes::BytesMut,
    ) -> std::result::Result<IsNull, Box<dyn std::error::Error + Sync + Send>> {
        match self {
            Value::Null => Ok(IsNull::Yes),
            Value::Int(v) => v.to_sql(ty, out),
            Value::Text(v) => v.to_sql(ty, out),
        }
    }

    fn accepts(ty: &Type) -> bool {
        <i64 as ToSql>::accepts(ty) || <String as ToSql>::accepts(ty)
    }

    to_sql_checked!();
}

fn is_loopback(host: &Host) -> bool {
    match host {
        Host::Unix(_) => true,
        Host::Tcp(name) => {
            name == "localhost" || name.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
        }
    }
}

fn check_schema(schema: &str) -> Result<()> {
    let ok = !schema.is_empty()
        && schema.len() <= 63
        && schema
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_lowercase() || b == b'_')
        && schema
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
    if ok {
        Ok(())
    } else {
        ConfigSnafu {
            reason: format!(
                "the schema {schema:?} is not 1 to 63 of [a-z0-9_], starting with a letter or _"
            ),
        }
        .fail()
    }
}

/// The advisory lock key of a schema's layout.
fn layout_lock_key(schema: &str) -> i64 {
    // FNV-1a over the schema name, under a fixed prefix.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in b"agentrun-store-layout:"
        .iter()
        .chain(schema.as_bytes().iter())
    {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    i64::from_ne_bytes(hash.to_ne_bytes())
}

/// What the server's list of sessions calls this process.
fn application_name() -> String {
    match std::env::var("HOSTNAME") {
        Ok(host) if !host.is_empty() => format!("agentrun-store/{host}"),
        _ => "agentrun-store".to_owned(),
    }
}

/// Has the server end a transaction of this connection at its bound.
fn bound_transactions(client: &mut Client) -> Result<()> {
    client
        .batch_execute(&format!(
            "SET transaction_timeout = {TRANSACTION_TIMEOUT_MS}"
        ))
        .map_err(classify)
}

/// The timeline of the server's log. A server whose log cannot be asked about answers none, and a
/// failover of it is told by `new-epoch` alone.
fn timeline_of(client: &mut Client, purpose: Purpose) -> Result<String> {
    let asked = client
        .query_one(
            "SELECT substr(pg_walfile_name(pg_current_wal_lsn()), 1, 8)",
            &[],
        )
        .and_then(|row| row.try_get(0));
    match asked {
        Ok(timeline) => Ok(timeline),
        Err(error) => match error.code() {
            // A standby takes no writes, and only a copy is read from one.
            Some(code) if *code == SqlState::OBJECT_NOT_IN_PREREQUISITE_STATE => {
                if purpose != Purpose::Read {
                    let reason = format!("a standby: {}", describe(&error));
                    return UnavailableSnafu { reason }.fail();
                }
                Ok(NO_TIMELINE.to_owned())
            }
            Some(code)
                if *code == SqlState::FEATURE_NOT_SUPPORTED
                    || *code == SqlState::INSUFFICIENT_PRIVILEGE
                    || *code == SqlState::UNDEFINED_FUNCTION =>
            {
                Ok(NO_TIMELINE.to_owned())
            }
            _ => Err(classify(error)),
        },
    }
}

/// Refuses a database whose rows hold stamps at or above the next transaction's.
fn check_stamps_of(client: &mut Client) -> Result<()> {
    let sql = format!(
        "SELECT coalesce(({}), 0), stamp_offset + pg_snapshot_xmax(pg_current_snapshot())::text::bigint FROM store_layout",
        highest_stamp()
    );
    let row = client.query_one(&sql, &[]).map_err(during(&sql))?;
    let stored: i64 = row.try_get(0).map_err(during(&sql))?;
    let next: i64 = row.try_get(1).map_err(during(&sql))?;
    if stored >= next {
        let reached = next - 1;
        return StampsAheadSnafu { stored, reached }.fail();
    }
    Ok(())
}

/// The tables of `schema`, which are of this build's layout.
fn tables_of(client: &mut impl GenericClient, schema: &str) -> Result<Vec<String>> {
    let existing: Vec<String> = client
        .query(
            "SELECT table_name::text FROM information_schema.tables WHERE table_schema = $1",
            &[&schema],
        )
        .map_err(classify)?
        .iter()
        .map(|r| r.try_get(0))
        .collect::<std::result::Result<_, _>>()
        .map_err(classify)?;
    if existing.is_empty() {
        return Ok(existing);
    }
    let layout_table = Table::StoreLayout.def().name;
    let mut found: Option<i64> = None;
    if existing.iter().any(|t| t == layout_table) {
        found = client
            .query_one("SELECT max(layout) FROM store_layout", &[])
            .and_then(|row| row.try_get(0))
            .map_err(classify)?;
    }
    if found != Some(LAYOUT) {
        return LayoutMismatchSnafu {
            found: found.map_or_else(|| "none".to_owned(), |f| f.to_string()),
            expected: LAYOUT,
        }
        .fail();
    }
    Ok(existing)
}

/// Declares in the caller's transaction what `schema` lacks of the layout, one process at a time.
/// Answers the tables that were there.
fn declare_in(client: &mut impl GenericClient, schema: &str) -> Result<Vec<String>> {
    client
        .execute(
            "SELECT pg_advisory_xact_lock($1)",
            &[&layout_lock_key(schema)],
        )
        .map_err(classify)?;
    client
        .batch_execute(&format!("CREATE SCHEMA IF NOT EXISTS {schema}"))
        .map_err(classify)?;
    let existing = tables_of(client, schema)?;
    for table in Table::ALL {
        let def = table.def();
        if def.sqlite_only || existing.iter().any(|t| t == def.name) {
            continue;
        }
        for statement in create_statements(Dialect::Postgres, def) {
            client.batch_execute(&statement).map_err(classify)?;
        }
    }
    if existing.is_empty() {
        client
            .execute(
                "INSERT INTO store_layout (layout, epoch, stamp_offset) VALUES ($1, $2, 0)",
                &[&LAYOUT, &drawn_epoch()],
            )
            .map_err(classify)?;
    }
    Ok(existing)
}

impl PostgresDatabase {
    /// Opens the database for a store that serves it: reaches it over the transport, checks it fits
    /// the replicas, declares what the layout lacks, and checks that its rows are of its history.
    pub fn open(settings: PostgresSettings) -> Result<Self> {
        Self::open_for(settings, Purpose::Serve)
    }

    /// Opens the database for `purpose`. Only a store that serves declares a layout.
    pub fn open_for(settings: PostgresSettings, purpose: Purpose) -> Result<Self> {
        let mut db = Self::reach(settings, purpose)?;
        let mut conn = db.dial()?;
        if purpose == Purpose::Serve {
            db.fit(&mut conn)?;
            db.declare(&mut conn)?;
            if !db.bounds_transactions {
                tracing::warn!("PostgreSQL before 17 does not bound a transaction by itself");
            }
        } else if tables_of(&mut conn.client, &db.settings.schema)?.is_empty() {
            let what = format!("the schema {} holds no store", db.settings.schema);
            return WrongDatabaseSnafu { what }.fail();
        }
        db.settle(&mut conn)?;
        db.idle.lock().push(Idle::new(conn));
        Ok(db)
    }

    /// Declares the layout in the schema of `settings`, which holds no table, and runs `body` in
    /// the same transaction. Foreign keys are checked at its end: a row may name one loaded after
    /// it.
    pub fn fill(
        settings: PostgresSettings,
        body: &mut dyn FnMut(&mut dyn Tx) -> Result<()>,
    ) -> Result<()> {
        let db = Self::reach(settings, Purpose::Repair)?;
        let mut conn = db.dial()?;
        let schema = &db.settings.schema;
        let mut empty = |client: &mut Client| {
            if !declare_in(client, schema)?.is_empty() {
                let what =
                    format!("the schema {schema} holds tables: a restore needs an empty one");
                return WrongDatabaseSnafu { what }.fail();
            }
            client
                .batch_execute("SET CONSTRAINTS ALL DEFERRED")
                .map_err(classify)
        };
        db.run(&mut conn, Access::Write, None, &mut empty, body)
    }

    /// The database behind `settings`, not reached yet.
    fn reach(settings: PostgresSettings, purpose: Purpose) -> Result<Self> {
        check_schema(&settings.schema)?;
        let mut config: Config = settings.url.parse().map_err(|e: postgres::Error| {
            ConfigSnafu {
                reason: format!("the connection string does not parse: {e}"),
            }
            .build()
        })?;
        let tls = match &settings.transport {
            Transport::Tls { ca_file } => {
                if config
                    .get_hosts()
                    .iter()
                    .any(|h| matches!(h, Host::Unix(_)))
                {
                    return ConfigSnafu {
                        reason: "the tls transport names a Unix socket host".to_owned(),
                    }
                    .fail();
                }
                if config.get_ssl_mode() == SslMode::Disable {
                    return ConfigSnafu {
                        reason:
                            "the connection string sets sslmode=disable, and the transport is tls"
                                .to_owned(),
                    }
                    .fail();
                }
                // Never a cleartext fallback: a server that refuses TLS is not reached.
                config.ssl_mode(SslMode::Require);
                Some(PostgresTls::from_ca_file(ca_file)?)
            }
            Transport::LoopbackCleartext => {
                if config.get_hosts().is_empty() || !config.get_hosts().iter().all(is_loopback) {
                    return ConfigSnafu {
                        reason: "loopback-cleartext names a host that is not loopback".to_owned(),
                    }
                    .fail();
                }
                None
            }
            Transport::TrustedProxy => None,
        };
        // A copy of the largest table is one read, and takes the time it takes.
        let (statement, wait) = match purpose {
            Purpose::Serve => (STATEMENT_TIMEOUT_MS, LOCK_TIMEOUT_MS),
            Purpose::Read | Purpose::Repair => (0, REPAIR_WAIT_MS),
        };
        config
            .connect_timeout(CONNECT_TIMEOUT)
            .keepalives(true)
            .keepalives_idle(Duration::from_secs(10))
            .keepalives_interval(Duration::from_secs(2))
            .keepalives_retries(3)
            .options(&format!(
                "-c statement_timeout={statement} -c lock_timeout={wait} -c idle_in_transaction_session_timeout={} -c search_path={}",
                statement * 3,
                settings.schema
            ));
        if config.get_application_name().is_none() {
            config.application_name(&application_name());
        }
        Ok(PostgresDatabase {
            config,
            settings,
            purpose,
            idle: Mutex::new(Vec::new()),
            bounds_transactions: false,
            tls,
            clock: None,
        })
    }

    /// A session of the store. Each new one reads which history it is in: a failover under a
    /// running store ends every session there was.
    fn connect(&self) -> Result<Connection> {
        let mut conn = self.dial()?;
        self.settle(&mut conn)?;
        Ok(conn)
    }

    fn settle(&self, conn: &mut Connection) -> Result<()> {
        if self.bounds_transactions {
            bound_transactions(&mut conn.client)?;
        }
        conn.timeline = timeline_of(&mut conn.client, self.purpose)?;
        match self.purpose {
            Purpose::Serve => check_stamps_of(&mut conn.client),
            Purpose::Read | Purpose::Repair => Ok(()),
        }
    }

    /// Refuses a database whose rows hold stamps its counter has not come to.
    pub fn check_stamps(&self) -> Result<()> {
        check_stamps_of(&mut self.connect()?.client)
    }

    /// The write transactions open longest, in every database of the server. The server shows one
    /// of another user's only by its process, unless this user may read all of its statistics; what
    /// a transaction runs is not read, for it may hold what its application keeps secret.
    pub fn oldest_transactions(&self) -> Result<Vec<String>> {
        let sql = "SELECT format('process %s, application %s, database %s, open %s s', pid, coalesce(nullif(application_name, ''), 'unknown'), coalesce(datname, 'unknown'), coalesce(extract(epoch FROM now() - xact_start)::bigint::text, 'unknown')) FROM pg_stat_activity WHERE pid <> pg_backend_pid() AND (backend_xid IS NOT NULL OR xact_start IS NOT NULL OR (state IS NULL AND backend_type IS NULL)) ORDER BY backend_xid IS NULL, xact_start NULLS LAST LIMIT 5";
        let rows = self.connect()?.client.query(sql, &[]);
        rows.map_err(during(sql))?
            .iter()
            .map(|row| row.try_get(0).map_err(during(sql)))
            .collect()
    }

    fn dial(&self) -> Result<Connection> {
        let client = match &self.tls {
            Some(tls) => self.config.connect(tls.clone()),
            None => self.config.connect(NoTls),
        }
        .map_err(classify)?;
        Ok(Connection {
            client,
            statements: AHashMap::new(),
            timeline: NO_TIMELINE.to_owned(),
            _open: Counted::one(METRICS.connections_open.with(())),
        })
    }

    /// Reads what the server is, and refuses one whose connections the replicas and its other users
    /// would run out of.
    fn fit(&mut self, conn: &mut Connection) -> Result<()> {
        let row = conn
            .client
            .query_one(
                "SELECT current_setting('max_connections')::bigint - current_setting('superuser_reserved_connections')::bigint, current_setting('server_version_num')::bigint",
                &[],
            )
            .map_err(classify)?;
        let available: i64 = row.try_get(0).map_err(classify)?;
        let version: i64 = row.try_get(1).map_err(classify)?;
        self.bounds_transactions = version >= BOUNDS_TRANSACTIONS;
        let replicas = i64::try_from(self.settings.replicas).unwrap_or(i64::MAX);
        let threads = i64::try_from(self.settings.call_threads).unwrap_or(i64::MAX);
        let reserved = i64::try_from(self.settings.reserve_connections).unwrap_or(i64::MAX);
        let needed = replicas
            .saturating_mul(threads.saturating_add(BESIDE_CALLS))
            .saturating_add(reserved);
        if available < needed {
            return TooFewConnectionsSnafu {
                available,
                needed,
                replicas,
                threads,
                reserved,
            }
            .fail();
        }
        Ok(())
    }

    fn declare(&self, conn: &mut Connection) -> Result<()> {
        let mut tx = conn.client.transaction().map_err(classify)?;
        declare_in(&mut tx, &self.settings.schema)?;
        tx.commit().map_err(classify)
    }

    /// Drops the schema of `settings` with all it holds. Only one whose name starts with
    /// [`SCRATCH_PREFIX`]: a schema that a test run made for itself.
    pub fn drop_scratch(settings: PostgresSettings) -> Result<()> {
        if !settings.schema.starts_with(SCRATCH_PREFIX) {
            let what = format!("the schema {} is no test run's own", settings.schema);
            return WrongDatabaseSnafu { what }.fail();
        }
        let db = Self::reach(settings, Purpose::Repair)?;
        let sql = format!("DROP SCHEMA IF EXISTS {} CASCADE", db.settings.schema);
        db.dial()?.client.batch_execute(&sql).map_err(during(&sql))
    }

    /// Reads each transaction's time from `clock` instead of the database server's clock, as the
    /// SQLite backend does: a test sets the time the store's rules see.
    pub fn with_clock(mut self, clock: Arc<dyn Clock>) -> Self {
        self.clock = Some(clock);
        self
    }

    /// Drops every idle connection. Each is closed with the pool open to other calls.
    pub fn drop_idle(&self) {
        let idle = std::mem::take(&mut *self.idle.lock());
        drop(idle);
    }

    /// Runs `body` as one transaction on a connection of the pool. It sends no statement after
    /// `deadline`.
    pub fn transaction_by(
        &self,
        access: Access,
        deadline: Option<Instant>,
        body: &mut dyn FnMut(&mut dyn Tx) -> Result<()>,
    ) -> Result<()> {
        let pooled = self.idle.lock().pop();
        let mut conn = match pooled {
            Some(idle) if !idle.conn.client.is_closed() => idle.conn,
            _ => self.connect()?,
        };
        let outcome = self.run(&mut conn, access, deadline, &mut |_| Ok(()), body);
        if !conn.client.is_closed() {
            let mut idle = self.idle.lock();
            if idle.len() < self.settings.call_threads {
                idle.push(Idle::new(conn));
            }
        }
        outcome
    }

    /// Runs `first` and then `body` as one transaction of `conn`.
    fn run(
        &self,
        conn: &mut Connection,
        access: Access,
        deadline: Option<Instant>,
        first: &mut dyn FnMut(&mut Client) -> Result<()>,
        body: &mut dyn FnMut(&mut dyn Tx) -> Result<()>,
    ) -> Result<()> {
        let begin = match access {
            Access::Read => "BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY",
            Access::Write => "BEGIN ISOLATION LEVEL READ COMMITTED",
        };
        conn.client.batch_execute(begin).map_err(classify)?;
        let result = first(&mut conn.client).and_then(|()| {
            let mut tx = PostgresTx {
                conn: &mut *conn,
                access,
                clock: self.clock.as_deref(),
                now: None,
                stamp: None,
                deadline,
                statements: 0,
            };
            body(&mut tx)
        });
        match result {
            Ok(()) => match conn.client.batch_execute("COMMIT") {
                Ok(()) => Ok(()),
                // A read wrote nothing: whether its end was heard changes nothing.
                Err(error) if access == Access::Read || rolled_back(&error) => Err(classify(error)),
                Err(error) => CommitUnknownSnafu {
                    reason: describe(&error),
                }
                .fail(),
            },
            Err(error) => {
                if !conn.client.is_closed() {
                    let _ = conn.client.batch_execute("ROLLBACK");
                }
                Err(error)
            }
        }
    }
}

struct PostgresTx<'c> {
    conn: &'c mut Connection,
    access: Access,
    clock: Option<&'c dyn Clock>,
    now: Option<i64>,
    stamp: Option<i64>,
    deadline: Option<Instant>,
    statements: u64,
}

impl PostgresTx<'_> {
    /// The statement of `sql`, where the transaction may still send one.
    fn sends(&mut self, sql: &str) -> Result<Statement> {
        in_time(self.deadline, sql)?;
        let statement = self.statement(sql)?;
        self.statements += 1;
        Ok(statement)
    }

    fn statement(&mut self, sql: &str) -> Result<Statement> {
        if let Some(statement) = self.conn.statements.get(sql) {
            return Ok(statement.clone());
        }
        let statement = self.conn.client.prepare(sql).map_err(during(sql))?;
        if self.conn.statements.len() >= STATEMENT_CACHE {
            self.conn.statements.clear();
        }
        self.conn
            .statements
            .insert(sql.to_owned(), statement.clone());
        Ok(statement)
    }

    fn one(&mut self, sql: &str) -> Result<i64> {
        let rows = self.rows(sql, &[], &[ColumnType::Int])?;
        match rows.first().and_then(|row| row.first()) {
            Some(Value::Int(v)) => Ok(*v),
            _ => BackendSnafu {
                reason: format!("{sql} answered no number"),
            }
            .fail(),
        }
    }
}

/// The names of columns, the lists that spell them, and each column of `rows` as one list.
fn as_lists<'c>(
    columns: impl Iterator<Item = (usize, &'c Column)>,
    rows: &[Row],
) -> (String, String, Vec<Param>) {
    let (mut names, mut arrays, mut params) = (Vec::new(), Vec::new(), Vec::new());
    for (i, column) in columns {
        let ty = match column.ty {
            ColumnType::Text => "text",
            ColumnType::Int | ColumnType::Serial => "bigint",
        };
        names.push(column.name);
        arrays.push(format!("${}::{ty}[]", names.len()));
        let values = rows.iter().map(|row| row.values().get(i).cloned());
        params.push(Param::List(
            values.map(|v| v.unwrap_or(Value::Null)).collect(),
        ));
    }
    (names.join(", "), arrays.join(", "), params)
}

fn bound(params: &[Param]) -> Vec<&(dyn ToSql + Sync)> {
    params.iter().map(|p| p as &(dyn ToSql + Sync)).collect()
}

impl Engine for PostgresTx<'_> {
    fn dialect(&self) -> Dialect {
        Dialect::Postgres
    }

    fn access(&self) -> Access {
        self.access
    }

    fn now_ms(&mut self) -> Result<i64> {
        if let Some(now) = self.now {
            return Ok(now);
        }
        let now = match self.clock {
            Some(clock) => clock.now_ms(),
            None => self.one("SELECT (extract(epoch FROM clock_timestamp()) * 1000)::bigint")?,
        };
        self.now = Some(now);
        Ok(now)
    }

    fn stamp(&mut self) -> Result<i64> {
        if let Some(stamp) = self.stamp {
            return Ok(stamp);
        }
        let stamp =
            self.one("SELECT pg_current_xact_id()::text::bigint + stamp_offset FROM store_layout")?;
        self.stamp = Some(stamp);
        Ok(stamp)
    }

    fn horizon(&mut self) -> Result<Horizon> {
        let sql = "SELECT epoch, pg_snapshot_xmin(pg_current_snapshot())::text::bigint - 1 + stamp_offset FROM store_layout";
        let rows = self.rows(sql, &[], &[ColumnType::Text, ColumnType::Int])?;
        match rows.first().map(Vec::as_slice) {
            Some([Value::Text(epoch), Value::Int(stamp)]) => Ok(Horizon {
                epoch: format!("{epoch}-{}", self.conn.timeline),
                stamp: *stamp,
            }),
            _ => InvariantSnafu {
                what: "store_layout",
                detail: "it holds no row",
            }
            .fail(),
        }
    }

    fn new_epoch(&mut self) -> Result<String> {
        // A write that took a stamp read this row, and its commit is waited for: none of the old
        // offset follows one of the new.
        let alone = "LOCK TABLE store_layout IN ACCESS EXCLUSIVE MODE";
        self.conn
            .client
            .batch_execute(alone)
            .map_err(during(alone))?;
        let epoch = drawn_epoch();
        let sql = format!(
            "UPDATE store_layout SET epoch = $1, stamp_offset = greatest(stamp_offset, coalesce(({}), 0) + 1 - pg_current_xact_id()::text::bigint)",
            highest_stamp()
        );
        self.execute(&sql, &[Param::One(Value::text(&epoch))])?;
        self.stamp = None;
        Ok(format!("{epoch}-{}", self.conn.timeline))
    }

    fn stream(
        &mut self,
        table: Table,
        sql: &str,
        types: &[ColumnType],
        visit: &mut dyn FnMut(Vec<Value>) -> Result<()>,
    ) -> Result<()> {
        let cursor = format!("whole_{}", table.def().name);
        let declare = format!("DECLARE {cursor} NO SCROLL CURSOR FOR {sql}");
        let opened = self.conn.client.batch_execute(&declare);
        opened.map_err(during(&declare))?;
        let fetch = format!("FETCH FORWARD {WHOLE_READ_ROWS} FROM {cursor}");
        loop {
            let rows = self.rows(&fetch, &[], types)?;
            let read = rows.len();
            for row in rows {
                visit(row)?;
            }
            if read < WHOLE_READ_ROWS {
                break;
            }
        }
        let close = format!("CLOSE {cursor}");
        let closed = self.conn.client.batch_execute(&close);
        closed.map_err(during(&close))
    }

    fn load_rows(&mut self, table: Table, rows: &[Row]) -> Result<()> {
        let def = table.def();
        let (names, arrays, params) = as_lists(def.columns.iter().enumerate(), rows);
        let sql = format!(
            "INSERT INTO {} ({names}) OVERRIDING SYSTEM VALUE SELECT * FROM unnest({arrays})",
            def.name
        );
        self.execute(&sql, &params)?;
        for column in def.columns.iter().filter(|c| c.ty == ColumnType::Serial) {
            let sql = format!(
                "SELECT setval(pg_get_serial_sequence('{}', '{1}'), max({1})) FROM {0}",
                def.name, column.name
            );
            self.one(&sql)?;
        }
        Ok(())
    }

    fn statements(&self) -> u64 {
        self.statements
    }

    fn execute(&mut self, sql: &str, params: &[Param]) -> Result<u64> {
        let statement = self.sends(sql)?;
        self.conn
            .client
            .execute(&statement, &bound(params))
            .map_err(during(sql))
    }

    fn rows(
        &mut self,
        sql: &str,
        params: &[Param],
        types: &[ColumnType],
    ) -> Result<Vec<Vec<Value>>> {
        let statement = self.sends(sql)?;
        let rows = self
            .conn
            .client
            .query(&statement, &bound(params))
            .map_err(during(sql))?;
        let value = |row: &postgres::Row, i: usize, ty: ColumnType| match ty {
            ColumnType::Int | ColumnType::Serial => row
                .try_get::<_, Option<i64>>(i)
                .map(|v| v.map_or(Value::Null, Value::Int)),
            ColumnType::Text => row
                .try_get::<_, Option<String>>(i)
                .map(|v| v.map_or(Value::Null, Value::Text)),
        };
        rows.iter()
            .map(|row| {
                let values = types.iter().enumerate().map(|(i, ty)| value(row, i, *ty));
                values
                    .collect::<std::result::Result<_, _>>()
                    .map_err(during(sql))
            })
            .collect()
    }

    fn insert_rows(&mut self, table: Table, rows: &[Row], taken: Taken) -> Result<u64> {
        let def = table.def();
        let (names, arrays, params) = as_lists(inserted(def), rows);
        let sql = format!(
            "INSERT INTO {} ({names}) SELECT * FROM unnest({arrays}) {}",
            def.name,
            taken.text(def)
        );
        self.execute(&sql, &params)
    }

    fn raise_rows(
        &mut self,
        table: Table,
        key: &'static str,
        column: &'static str,
        to: &[(Value, i64)],
    ) -> Result<u64> {
        let sql = format!(
            "UPDATE {} AS held SET {column} = named.high FROM unnest($1::text[], $2::bigint[]) AS \
             named (key, high) WHERE held.{key} = named.key COLLATE \"C\" AND held.{column} < named.high",
            table.def().name,
        );
        let (keys, highs) = to
            .iter()
            .map(|(key, high)| (key.clone(), Value::Int(*high)))
            .unzip();
        self.execute(&sql, &[Param::List(keys), Param::List(highs)])
    }
}
