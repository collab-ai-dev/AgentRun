//! The statements of the diagnostics store: one database apart from the node stores, written by
//! one thread, read by the public range read.

use std::path::Path;

use rusqlite::{Connection, OpenFlags, Transaction, params};

use super::SqlResult;

/// The diagnostics store's schema. A change of a table or an index fails the layout test until
/// the store's layout number moves.
pub(crate) const DIAGNOSTICS_SCHEMA: &str = "
CREATE TABLE guest_samples (
    sandbox_id TEXT NOT NULL,
    execution_id TEXT NOT NULL,
    tenant_id TEXT NOT NULL,
    guest_ms INTEGER NOT NULL,
    seq INTEGER NOT NULL,
    event INTEGER NOT NULL,
    stored_ms INTEGER NOT NULL,
    instance TEXT NOT NULL,
    body BLOB NOT NULL,
    UNIQUE (sandbox_id, guest_ms, execution_id, seq)
);
CREATE INDEX guest_samples_stored ON guest_samples (stored_ms);

CREATE TABLE sentry_reports (
    id INTEGER PRIMARY KEY,
    sandbox_id TEXT NOT NULL,
    tenant_id TEXT NOT NULL,
    stored_ms INTEGER NOT NULL,
    body BLOB NOT NULL
);
CREATE INDEX sentry_reports_sandbox ON sentry_reports (sandbox_id, stored_ms);
CREATE INDEX sentry_reports_stored ON sentry_reports (stored_ms);
";

/// The journal size limit of the diagnostics store: 16 MiB.
const JOURNAL_LIMIT: i64 = 16 << 20;

/// Opens a connection of the diagnostics store (WAL, `synchronous=OFF`, a 16 MiB journal) and
/// answers its layout number: 0 for a file with no table yet.
pub(crate) fn open(path: &Path) -> SqlResult<(Connection, i64)> {
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    conn.query_row("SELECT count(*) FROM sqlite_master", [], |row| {
        row.get::<_, i64>(0)
    })?;
    conn.query_row("PRAGMA journal_mode = WAL", [], |row| {
        row.get::<_, String>(0)
    })?;
    conn.execute_batch(&format!(
        "PRAGMA synchronous = OFF; PRAGMA journal_size_limit = {JOURNAL_LIMIT};"
    ))?;
    let layout: i64 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    Ok((conn, layout))
}

/// Whether the store holds any table.
pub(crate) fn populated(conn: &Connection) -> SqlResult<bool> {
    let tables: i64 = conn.query_row(
        "SELECT count(*) FROM sqlite_master WHERE type = 'table'",
        [],
        |row| row.get(0),
    )?;
    Ok(tables > 0)
}

/// Creates the schema of an empty store and stamps its layout.
pub(crate) fn create(conn: &Connection, layout: i64) -> SqlResult<()> {
    conn.execute_batch(&format!(
        "BEGIN; {DIAGNOSTICS_SCHEMA} PRAGMA user_version = {layout}; COMMIT;"
    ))
}

/// One sample as the writer inserts it.
pub(crate) struct SampleInsert<'a> {
    pub(crate) sandbox_id: &'a str,
    pub(crate) execution_id: &'a str,
    pub(crate) tenant_id: &'a str,
    pub(crate) guest_ms: i64,
    pub(crate) seq: i64,
    pub(crate) event: bool,
    pub(crate) stored_ms: i64,
    pub(crate) instance: &'a str,
    pub(crate) body: &'a [u8],
}

/// Inserts a sample, ignoring a duplicate; answers whether a row was added.
pub(crate) fn insert_sample(txn: &Transaction<'_>, sample: &SampleInsert<'_>) -> SqlResult<bool> {
    let added = txn
        .prepare_cached(
            "INSERT OR IGNORE INTO guest_samples \
             (sandbox_id, execution_id, tenant_id, guest_ms, seq, event, stored_ms, instance, body) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        )?
        .execute(params![
            sample.sandbox_id,
            sample.execution_id,
            sample.tenant_id,
            sample.guest_ms,
            sample.seq,
            i64::from(sample.event),
            sample.stored_ms,
            sample.instance,
            sample.body,
        ])?;
    Ok(added > 0)
}

/// Inserts a sentry report.
pub(crate) fn insert_sentry(
    txn: &Transaction<'_>,
    sandbox_id: &str,
    tenant_id: &str,
    stored_ms: i64,
    body: &[u8],
) -> SqlResult<()> {
    txn.prepare_cached(
        "INSERT INTO sentry_reports (sandbox_id, tenant_id, stored_ms, body) VALUES (?1, ?2, ?3, ?4)",
    )?
    .execute(params![sandbox_id, tenant_id, stored_ms, body])?;
    Ok(())
}

/// Keeps a sandbox's latest `keep` samples of one kind (timer or event), by the guest's time.
pub(crate) fn trim_samples(
    txn: &Transaction<'_>,
    sandbox_id: &str,
    event: bool,
    keep: i64,
) -> SqlResult<usize> {
    txn.prepare_cached(
        "DELETE FROM guest_samples WHERE sandbox_id = ?1 AND event = ?2 AND rowid NOT IN \
         (SELECT rowid FROM guest_samples WHERE sandbox_id = ?1 AND event = ?2 \
          ORDER BY guest_ms DESC, seq DESC LIMIT ?3)",
    )?
    .execute(params![sandbox_id, i64::from(event), keep])
}

/// Keeps a sandbox's latest `keep` sentry reports.
pub(crate) fn trim_sentries(
    txn: &Transaction<'_>,
    sandbox_id: &str,
    keep: i64,
) -> SqlResult<usize> {
    txn.prepare_cached(
        "DELETE FROM sentry_reports WHERE sandbox_id = ?1 AND id NOT IN \
         (SELECT id FROM sentry_reports WHERE sandbox_id = ?1 ORDER BY stored_ms DESC, id DESC LIMIT ?2)",
    )?
    .execute(params![sandbox_id, keep])
}

/// Deletes up to `most` rows of each table stored before `before_ms`; answers the rows deleted.
pub(crate) fn delete_older(conn: &Connection, before_ms: i64, most: i64) -> SqlResult<usize> {
    let samples = conn
        .prepare_cached(
            "DELETE FROM guest_samples WHERE rowid IN \
             (SELECT rowid FROM guest_samples WHERE stored_ms < ?1 LIMIT ?2)",
        )?
        .execute(params![before_ms, most])?;
    let sentries = conn
        .prepare_cached(
            "DELETE FROM sentry_reports WHERE id IN \
             (SELECT id FROM sentry_reports WHERE stored_ms < ?1 LIMIT ?2)",
        )?
        .execute(params![before_ms, most])?;
    Ok(samples + sentries)
}

/// Deletes the oldest `most` rows of each table; answers the rows deleted.
pub(crate) fn delete_oldest(conn: &Connection, most: i64) -> SqlResult<usize> {
    let samples = conn
        .prepare_cached(
            "DELETE FROM guest_samples WHERE rowid IN \
             (SELECT rowid FROM guest_samples ORDER BY stored_ms LIMIT ?1)",
        )?
        .execute(params![most])?;
    let sentries = conn
        .prepare_cached(
            "DELETE FROM sentry_reports WHERE id IN \
             (SELECT id FROM sentry_reports ORDER BY stored_ms LIMIT ?1)",
        )?
        .execute(params![most])?;
    Ok(samples + sentries)
}

/// The bytes the store's pages hold, less its free pages.
pub(crate) fn used_bytes(conn: &Connection) -> SqlResult<u64> {
    let pages: i64 = conn.query_row("PRAGMA page_count", [], |row| row.get(0))?;
    let free: i64 = conn.query_row("PRAGMA freelist_count", [], |row| row.get(0))?;
    let size: i64 = conn.query_row("PRAGMA page_size", [], |row| row.get(0))?;
    Ok(u64::try_from(pages.saturating_sub(free).saturating_mul(size)).unwrap_or(0))
}

/// A stored sample as a read finds it.
pub(crate) struct SampleRead {
    pub(crate) execution_id: String,
    pub(crate) stored_ms: i64,
    pub(crate) instance: String,
    pub(crate) body: Vec<u8>,
}

/// A sandbox's samples whose guest time is within `[from_ms, to_ms]`, by guest time and
/// sequence, at most `limit`.
pub(crate) fn read_samples(
    conn: &Connection,
    sandbox_id: &str,
    from_ms: i64,
    to_ms: i64,
    limit: i64,
) -> SqlResult<Vec<SampleRead>> {
    let mut statement = conn.prepare_cached(
        "SELECT execution_id, stored_ms, instance, body FROM guest_samples \
         WHERE sandbox_id = ?1 AND guest_ms >= ?2 AND guest_ms <= ?3 \
         ORDER BY guest_ms, seq LIMIT ?4",
    )?;
    let rows = statement.query_map(params![sandbox_id, from_ms, to_ms, limit], |row| {
        Ok(SampleRead {
            execution_id: row.get(0)?,
            stored_ms: row.get(1)?,
            instance: row.get(2)?,
            body: row.get(3)?,
        })
    })?;
    rows.collect()
}

/// A sandbox's sentry reports stored within `[from_ms, to_ms]`, oldest first, at most `limit`.
pub(crate) fn read_sentries(
    conn: &Connection,
    sandbox_id: &str,
    from_ms: i64,
    to_ms: i64,
    limit: i64,
) -> SqlResult<Vec<(i64, Vec<u8>)>> {
    let mut statement = conn.prepare_cached(
        "SELECT stored_ms, body FROM sentry_reports \
         WHERE sandbox_id = ?1 AND stored_ms >= ?2 AND stored_ms <= ?3 \
         ORDER BY stored_ms, id LIMIT ?4",
    )?;
    let rows = statement.query_map(params![sandbox_id, from_ms, to_ms, limit], |row| {
        Ok((row.get(0)?, row.get(1)?))
    })?;
    rows.collect()
}

/// Whether the store holds anything of a sandbox.
pub(crate) fn holds(conn: &Connection, sandbox_id: &str) -> SqlResult<bool> {
    let samples: i64 = conn.query_row(
        "SELECT count(*) FROM (SELECT 1 FROM guest_samples WHERE sandbox_id = ?1 LIMIT 1)",
        params![sandbox_id],
        |row| row.get(0),
    )?;
    if samples > 0 {
        return Ok(true);
    }
    let sentries: i64 = conn.query_row(
        "SELECT count(*) FROM (SELECT 1 FROM sentry_reports WHERE sandbox_id = ?1 LIMIT 1)",
        params![sandbox_id],
        |row| row.get(0),
    )?;
    Ok(sentries > 0)
}
