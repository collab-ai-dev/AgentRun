//! The PostgreSQL backend, for production: any number of store replicas serve one database.
//!
//! A read is `REPEATABLE READ READ ONLY` (one snapshot); a write is `READ COMMITTED` with explicit
//! row locks. Text columns are `TEXT COLLATE "C"`, so text orders by bytes. The stamp of a write
//! is its transaction ID, and a reader's horizon is one below the `xmin` of its snapshot.

use std::fmt;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use ahash::AHashMap;
use parking_lot::Mutex;
use postgres::config::{Host, SslMode};
use postgres::error::SqlState;
use postgres::types::{IsNull, ToSql, Type, to_sql_checked};
use postgres::{Client, Config, NoTls, Statement};

use super::postgres_tls::PostgresTls;
use super::{Access, Clock, Cond, Lock, Order, Row, Select, Tx, Value};
use crate::error::{
    BackendSnafu, CommitUnknownSnafu, ConfigSnafu, ContendedSnafu, LayoutMismatchSnafu, Result,
    StoreError, TimedOutSnafu, TooFewConnectionsSnafu, UnavailableSnafu,
};
use crate::schema::{ColumnType, LAYOUT, Partial, Table, TableDef};

/// Statements one connection keeps prepared.
const STATEMENT_CACHE: usize = 1024;
/// The connect timeout.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
/// A statement's bound.
const STATEMENT_TIMEOUT_MS: u64 = 10_000;
/// A row wait's bound.
const LOCK_TIMEOUT_MS: u64 = 5_000;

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
}

impl fmt::Debug for PostgresSettings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PostgresSettings")
            .field("transport", &self.transport)
            .field("schema", &self.schema)
            .field("call_threads", &self.call_threads)
            .field("replicas", &self.replicas)
            .finish_non_exhaustive()
    }
}

struct Connection {
    client: Client,
    statements: AHashMap<String, Statement>,
}

/// An open PostgreSQL database.
pub struct PostgresDatabase {
    config: Config,
    settings: PostgresSettings,
    idle: Mutex<Vec<Connection>>,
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

fn classify(error: postgres::Error) -> StoreError {
    let reason = describe(&error);
    if error.is_closed() {
        return UnavailableSnafu { reason }.build();
    }
    let Some(code) = error.code() else {
        return UnavailableSnafu { reason }.build();
    };
    if *code == SqlState::T_R_DEADLOCK_DETECTED
        || *code == SqlState::T_R_SERIALIZATION_FAILURE
        || *code == SqlState::UNIQUE_VIOLATION
    {
        return ContendedSnafu { reason }.build();
    }
    if *code == SqlState::QUERY_CANCELED || *code == SqlState::LOCK_NOT_AVAILABLE {
        return TimedOutSnafu { reason }.build();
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

fn sql_type(ty: ColumnType) -> &'static str {
    match ty {
        ColumnType::Int => "BIGINT",
        ColumnType::Text => "TEXT COLLATE \"C\"",
    }
}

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
    let mut out = vec![format!("CREATE TABLE {} ({})", def.name, parts.join(", "))];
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

fn render_filter(filter: &[Cond], params: &mut Vec<Value>) -> String {
    if filter.is_empty() {
        return String::new();
    }
    let mut parts = Vec::with_capacity(filter.len());
    for cond in filter {
        let bind = |v: &Value, params: &mut Vec<Value>| {
            params.push(v.clone());
            format!("${}", params.len())
        };
        let part = match cond {
            Cond::Eq(c, v) => format!("{c} = {}", bind(v, params)),
            Cond::Ne(c, v) => format!("{c} <> {}", bind(v, params)),
            Cond::Lt(c, v) => format!("{c} < {}", bind(v, params)),
            Cond::Le(c, v) => format!("{c} <= {}", bind(v, params)),
            Cond::Gt(c, v) => format!("{c} > {}", bind(v, params)),
            Cond::Ge(c, v) => format!("{c} >= {}", bind(v, params)),
            Cond::In(_, vs) if vs.is_empty() => "FALSE".to_owned(),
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

fn lock_clause(access: Access, lock: Lock) -> &'static str {
    match (access, lock) {
        (Access::Read, _) | (_, Lock::None) => "",
        (Access::Write, Lock::Share) => " FOR SHARE",
        (Access::Write, Lock::Update) => " FOR NO KEY UPDATE",
        (Access::Write, Lock::UpdateSkipLocked) => " FOR UPDATE SKIP LOCKED",
    }
}

fn columns(def: &TableDef) -> String {
    def.columns
        .iter()
        .map(|c| c.name)
        .collect::<Vec<_>>()
        .join(", ")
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

impl PostgresDatabase {
    /// Opens the database: reaches it over the transport, checks it fits the replicas, and holds
    /// the layout.
    pub fn open(settings: PostgresSettings) -> Result<Self> {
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
        config
            .connect_timeout(CONNECT_TIMEOUT)
            .keepalives(true)
            .keepalives_idle(Duration::from_secs(10))
            .keepalives_interval(Duration::from_secs(2))
            .keepalives_retries(3)
            .options(&format!(
                "-c statement_timeout={STATEMENT_TIMEOUT_MS} -c lock_timeout={LOCK_TIMEOUT_MS} -c idle_in_transaction_session_timeout={} -c search_path={}",
                STATEMENT_TIMEOUT_MS * 3,
                settings.schema
            ));
        let db = PostgresDatabase {
            config,
            settings,
            idle: Mutex::new(Vec::new()),
            tls,
            clock: None,
        };
        let mut conn = db.connect()?;
        db.fit(&mut conn)?;
        db.declare(&mut conn)?;
        db.idle.lock().push(conn);
        Ok(db)
    }

    fn connect(&self) -> Result<Connection> {
        let client = match &self.tls {
            Some(tls) => self.config.connect(tls.clone()),
            None => self.config.connect(NoTls),
        }
        .map_err(classify)?;
        Ok(Connection {
            client,
            statements: AHashMap::new(),
        })
    }

    fn fit(&self, conn: &mut Connection) -> Result<()> {
        let row = conn
            .client
            .query_one(
                "SELECT current_setting('max_connections')::bigint - current_setting('superuser_reserved_connections')::bigint",
                &[],
            )
            .map_err(classify)?;
        let available: i64 = row.try_get(0).map_err(classify)?;
        let replicas = i64::try_from(self.settings.replicas).unwrap_or(i64::MAX);
        let threads = i64::try_from(self.settings.call_threads).unwrap_or(i64::MAX);
        let needed = replicas.saturating_mul(threads);
        if available < needed {
            return TooFewConnectionsSnafu {
                available,
                needed,
                replicas,
                threads,
            }
            .fail();
        }
        Ok(())
    }

    fn declare(&self, conn: &mut Connection) -> Result<()> {
        let schema = self.settings.schema.clone();
        let mut tx = conn.client.transaction().map_err(classify)?;
        tx.execute(
            "SELECT pg_advisory_xact_lock($1)",
            &[&layout_lock_key(&schema)],
        )
        .map_err(classify)?;
        tx.batch_execute(&format!("CREATE SCHEMA IF NOT EXISTS {schema}"))
            .map_err(classify)?;
        let existing: Vec<String> = tx
            .query(
                "SELECT table_name::text FROM information_schema.tables WHERE table_schema = $1",
                &[&schema],
            )
            .map_err(classify)?
            .iter()
            .map(|r| r.try_get::<_, String>(0))
            .collect::<std::result::Result<_, _>>()
            .map_err(classify)?;
        let layout_table = Table::StoreLayout.def().name;
        if !existing.is_empty() {
            if !existing.iter().any(|t| t == layout_table) {
                return LayoutMismatchSnafu {
                    found: "none".to_owned(),
                    expected: LAYOUT,
                }
                .fail();
            }
            let found: Option<i64> = tx
                .query_one("SELECT max(layout) FROM store_layout", &[])
                .map_err(classify)?
                .try_get(0)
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
            if def.sqlite_only || existing.iter().any(|t| t == def.name) {
                continue;
            }
            for statement in create_statements(def) {
                tx.batch_execute(&statement).map_err(classify)?;
            }
        }
        if existing.is_empty() {
            tx.execute("INSERT INTO store_layout (layout) VALUES ($1)", &[&LAYOUT])
                .map_err(classify)?;
        }
        tx.commit().map_err(classify)
    }

    /// Reads each transaction's time from `clock` instead of the database server's clock, as the
    /// SQLite backend does: a test sets the time the store's rules see.
    pub fn with_clock(mut self, clock: Arc<dyn Clock>) -> Self {
        self.clock = Some(clock);
        self
    }

    /// Drops every idle connection.
    pub fn drop_idle(&self) {
        self.idle.lock().clear();
    }

    /// Runs `body` as one transaction on a connection of the pool.
    pub fn transaction(
        &self,
        access: Access,
        body: &mut dyn FnMut(&mut dyn Tx) -> Result<()>,
    ) -> Result<()> {
        let pooled = self.idle.lock().pop();
        let mut conn = match pooled {
            Some(conn) if !conn.client.is_closed() => conn,
            _ => self.connect()?,
        };
        let begin = match access {
            Access::Read => "BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY",
            Access::Write => "BEGIN ISOLATION LEVEL READ COMMITTED",
        };
        conn.client.batch_execute(begin).map_err(classify)?;
        let result = {
            let mut tx = PostgresTx {
                conn: &mut conn,
                access,
                clock: self.clock.as_deref(),
                now: None,
                stamp: None,
            };
            body(&mut tx)
        };
        let outcome = match result {
            Ok(()) => match conn.client.batch_execute("COMMIT") {
                Ok(()) => Ok(()),
                Err(error) if error.code().is_some() && !error.is_closed() => Err(classify(error)),
                Err(error) => CommitUnknownSnafu {
                    reason: error.to_string(),
                }
                .fail(),
            },
            Err(error) => {
                if !conn.client.is_closed() {
                    let _ = conn.client.batch_execute("ROLLBACK");
                }
                Err(error)
            }
        };
        if !conn.client.is_closed() {
            let mut idle = self.idle.lock();
            if idle.len() < self.settings.call_threads {
                idle.push(conn);
            }
        }
        outcome
    }
}

struct PostgresTx<'c> {
    conn: &'c mut Connection,
    access: Access,
    clock: Option<&'c dyn Clock>,
    now: Option<i64>,
    stamp: Option<i64>,
}

impl PostgresTx<'_> {
    fn statement(&mut self, sql: &str) -> Result<Statement> {
        if let Some(statement) = self.conn.statements.get(sql) {
            return Ok(statement.clone());
        }
        let statement = self.conn.client.prepare(sql).map_err(classify)?;
        if self.conn.statements.len() >= STATEMENT_CACHE {
            self.conn.statements.clear();
        }
        self.conn
            .statements
            .insert(sql.to_owned(), statement.clone());
        Ok(statement)
    }

    fn rows(&mut self, sql: &str, params: &[Value]) -> Result<Vec<postgres::Row>> {
        let statement = self.statement(sql)?;
        let refs: Vec<&(dyn ToSql + Sync)> =
            params.iter().map(|v| v as &(dyn ToSql + Sync)).collect();
        self.conn.client.query(&statement, &refs).map_err(classify)
    }

    fn execute(&mut self, sql: &str, params: &[Value]) -> Result<u64> {
        let statement = self.statement(sql)?;
        let refs: Vec<&(dyn ToSql + Sync)> =
            params.iter().map(|v| v as &(dyn ToSql + Sync)).collect();
        self.conn
            .client
            .execute(&statement, &refs)
            .map_err(classify)
    }

    fn query(&mut self, table: Table, sql: &str, params: &[Value]) -> Result<Vec<Row>> {
        let def = table.def();
        let rows = self.rows(sql, params)?;
        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            let mut values = Vec::with_capacity(def.columns.len());
            for (i, column) in def.columns.iter().enumerate() {
                let value = match column.ty {
                    ColumnType::Int => row
                        .try_get::<_, Option<i64>>(i)
                        .map_err(classify)?
                        .map_or(Value::Null, Value::Int),
                    ColumnType::Text => row
                        .try_get::<_, Option<String>>(i)
                        .map_err(classify)?
                        .map_or(Value::Null, Value::Text),
                };
                values.push(value);
            }
            out.push(Row::new(table, values)?);
        }
        Ok(out)
    }

    fn scalar(&mut self, sql: &str, params: &[Value]) -> Result<Option<i64>> {
        let rows = self.rows(sql, params)?;
        match rows.first() {
            Some(row) => row.try_get::<_, Option<i64>>(0).map_err(classify),
            None => Ok(None),
        }
    }
}

impl Tx for PostgresTx<'_> {
    fn access(&self) -> Access {
        self.access
    }

    fn now_ms(&mut self) -> Result<i64> {
        if let Some(now) = self.now {
            return Ok(now);
        }
        if let Some(clock) = self.clock {
            let now = clock.now_ms();
            self.now = Some(now);
            return Ok(now);
        }
        let now = self
            .scalar(
                "SELECT (extract(epoch FROM clock_timestamp()) * 1000)::bigint",
                &[],
            )?
            .unwrap_or(0);
        self.now = Some(now);
        Ok(now)
    }

    fn stamp(&mut self) -> Result<i64> {
        if let Some(stamp) = self.stamp {
            return Ok(stamp);
        }
        let stamp = self
            .scalar("SELECT pg_current_xact_id()::text::bigint", &[])?
            .unwrap_or(0);
        self.stamp = Some(stamp);
        Ok(stamp)
    }

    fn horizon(&mut self) -> Result<i64> {
        Ok(self
            .scalar(
                "SELECT pg_snapshot_xmin(pg_current_snapshot())::text::bigint - 1",
                &[],
            )?
            .unwrap_or(0))
    }

    fn get(&mut self, table: Table, key: &[Value], lock: Lock) -> Result<Option<Row>> {
        let def = table.def();
        let mut params = Vec::new();
        let filter = render_filter(&key_filter(def, key), &mut params);
        let sql = format!(
            "SELECT {} FROM {}{}{}",
            columns(def),
            def.name,
            filter,
            lock_clause(self.access, lock)
        );
        Ok(self.query(table, &sql, &params)?.into_iter().next())
    }

    fn select(&mut self, select: &Select) -> Result<Vec<Row>> {
        let def = select.table.def();
        let mut params = Vec::new();
        let filter = render_filter(&select.filter, &mut params);
        let mut sql = format!("SELECT {} FROM {}{}", columns(def), def.name, filter);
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
        sql.push_str(lock_clause(self.access, select.lock));
        self.query(select.table, &sql, &params)
    }

    fn count(&mut self, table: Table, filter: &[Cond]) -> Result<i64> {
        let def = table.def();
        let mut params = Vec::new();
        let filter = render_filter(filter, &mut params);
        let sql = format!("SELECT count(*)::bigint FROM {}{}", def.name, filter);
        Ok(self.scalar(&sql, &params)?.unwrap_or(0))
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
            "SELECT {column}, count(*)::bigint FROM {}{} GROUP BY {column} ORDER BY {column}",
            def.name, filter
        );
        let rows = self.rows(&sql, &params)?;
        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            let key = match ty {
                ColumnType::Int => row
                    .try_get::<_, Option<i64>>(0)
                    .map_err(classify)?
                    .map_or(Value::Null, Value::Int),
                ColumnType::Text => row
                    .try_get::<_, Option<String>>(0)
                    .map_err(classify)?
                    .map_or(Value::Null, Value::Text),
            };
            out.push((key, row.try_get::<_, i64>(1).map_err(classify)?));
        }
        Ok(out)
    }

    fn max(&mut self, table: Table, column: &'static str, filter: &[Cond]) -> Result<Option<i64>> {
        let def = table.def();
        let mut params = Vec::new();
        let filter = render_filter(filter, &mut params);
        let sql = format!("SELECT max({column})::bigint FROM {}{}", def.name, filter);
        self.scalar(&sql, &params)
    }

    fn insert(&mut self, row: &Row) -> Result<()> {
        let def = row.table().def();
        let marks: Vec<String> = (1..=def.columns.len()).map(|i| format!("${i}")).collect();
        let sql = format!(
            "INSERT INTO {} ({}) VALUES ({})",
            def.name,
            columns(def),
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
            sets.push(format!("{} = ${}", column.name, params.len()));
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
        self.execute(&sql, &params)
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
            "UPDATE {} SET {column} = {column} + $1{} RETURNING {column}",
            def.name, filter
        );
        self.scalar(&sql, &params)
    }
}
