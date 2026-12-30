//! The statements of a shard's tables.

use agentrun_identity::{OperationId, RosterSequence, SandboxId, SemanticDigest, Tenancy};
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::backend::{
    SqlResult, enum_col, opt_text_col, seq_col, seq_text, text_col, u64_col, u64_param,
};
use crate::body::ShardBody;
use crate::record::{
    CancelEnd, CancelRecord, NativeAdmission, NativeMarks, NetworkResource, NetworkState,
    NodeState, RestoreAttempt, RestoreRefusal,
};

/// A sandbox row as stored: its columns parsed, its body still encoded.
#[derive(Debug)]
pub(crate) struct StoredRow {
    pub(crate) sandbox_id: SandboxId,
    pub(crate) placement_operation_id: Option<OperationId>,
    pub(crate) take_operation_id: Option<OperationId>,
    pub(crate) state: NodeState,
    pub(crate) updated_at_ms: i64,
    pub(crate) seq: Option<RosterSequence>,
    pub(crate) body: Vec<u8>,
}

/// The columns of a sandbox row to write.
#[derive(Debug)]
pub(crate) struct RowColumns<'a> {
    pub(crate) sandbox_id: &'a SandboxId,
    pub(crate) placement_operation_id: Option<&'a OperationId>,
    pub(crate) take_operation_id: Option<&'a OperationId>,
    pub(crate) state: NodeState,
    pub(crate) updated_at_ms: i64,
    pub(crate) seq: Option<RosterSequence>,
    /// When the control plane is told of the ended run; none where it need not be.
    pub(crate) owed_at_ms: Option<i64>,
    pub(crate) body: &'a [u8],
}

const ROW_COLUMNS: &str =
    "sandbox_id, placement_operation_id, take_operation_id, state, updated_at, seq, body";

fn stored_row(row: &Row<'_>) -> SqlResult<StoredRow> {
    Ok(StoredRow {
        sandbox_id: text_col(row, 0, "sandbox_id", SandboxId::parse)?,
        placement_operation_id: opt_text_col(row, 1, "placement_operation_id", OperationId::parse)?,
        take_operation_id: opt_text_col(row, 2, "take_operation_id", OperationId::parse)?,
        state: enum_col(row, 3, "state", NodeState::parse)?,
        updated_at_ms: row.get(4)?,
        seq: seq_col(row, 5)?,
        body: row.get(6)?,
    })
}

/// Writes a sandbox row, replacing the row of its sandbox.
pub(crate) fn put_row(conn: &Connection, row: &RowColumns<'_>) -> SqlResult<()> {
    conn.prepare_cached(&format!(
        "INSERT INTO sandboxes ({ROW_COLUMNS}, owed_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT (sandbox_id) DO UPDATE SET
             placement_operation_id = excluded.placement_operation_id,
             take_operation_id = excluded.take_operation_id,
             state = excluded.state,
             updated_at = excluded.updated_at,
             seq = excluded.seq,
             body = excluded.body,
             owed_at = excluded.owed_at"
    ))?
    .execute(params![
        row.sandbox_id.to_string(),
        row.placement_operation_id.map(ToString::to_string),
        row.take_operation_id.map(ToString::to_string),
        row.state.as_str(),
        row.updated_at_ms,
        seq_text(row.seq),
        row.body,
        row.owed_at_ms,
    ])?;
    Ok(())
}

/// Writes a step of a row that the table holds with the same creating and taking operation;
/// whether it held one. No index of a live row names what this sets.
pub(crate) fn step_row(conn: &Connection, row: &RowColumns<'_>) -> SqlResult<bool> {
    let stepped = conn
        .prepare_cached(
            "UPDATE sandboxes SET state = ?2, updated_at = ?3, seq = ?4, body = ?5, owed_at = ?6
             WHERE sandbox_id = ?1",
        )?
        .execute(params![
            row.sandbox_id.to_string(),
            row.state.as_str(),
            row.updated_at_ms,
            seq_text(row.seq),
            row.body,
            row.owed_at_ms,
        ])?;
    Ok(stepped > 0)
}

/// Up to `limit` ended runs that the control plane is told of by `now_ms`, longest due first.
pub(crate) fn owed_ends(
    conn: &Connection,
    now_ms: i64,
    limit: usize,
) -> SqlResult<Vec<(i64, SandboxId)>> {
    let mut statement = conn.prepare_cached(
        "SELECT owed_at, sandbox_id FROM sandboxes
         WHERE owed_at IS NOT NULL AND owed_at <= ?1 ORDER BY owed_at, sandbox_id LIMIT ?2",
    )?;
    let rows = statement.query_map(params![now_ms, limit as i64], |row| {
        Ok((
            row.get(0)?,
            text_col(row, 1, "sandbox_id", SandboxId::parse)?,
        ))
    })?;
    rows.collect()
}

/// Removes a sandbox row.
pub(crate) fn delete_row(conn: &Connection, sandbox: &SandboxId) -> SqlResult<bool> {
    Ok(conn
        .prepare_cached("DELETE FROM sandboxes WHERE sandbox_id = ?1")?
        .execute([sandbox.to_string()])?
        > 0)
}

/// A sandbox row by its key.
pub(crate) fn get_row(conn: &Connection, sandbox: &SandboxId) -> SqlResult<Option<StoredRow>> {
    conn.prepare_cached(&format!(
        "SELECT {ROW_COLUMNS} FROM sandboxes WHERE sandbox_id = ?1"
    ))?
    .query_row([sandbox.to_string()], stored_row)
    .optional()
}

/// The sandbox row a create's placement operation made.
pub(crate) fn row_by_placement(
    conn: &Connection,
    operation: &OperationId,
) -> SqlResult<Option<StoredRow>> {
    conn.prepare_cached(&format!(
        "SELECT {ROW_COLUMNS} FROM sandboxes WHERE placement_operation_id = ?1"
    ))?
    .query_row([operation.to_string()], stored_row)
    .optional()
}

/// The sandbox row a take's operation took.
pub(crate) fn row_by_take(
    conn: &Connection,
    operation: &OperationId,
) -> SqlResult<Option<StoredRow>> {
    conn.prepare_cached(&format!(
        "SELECT {ROW_COLUMNS} FROM sandboxes WHERE take_operation_id = ?1"
    ))?
    .query_row([operation.to_string()], stored_row)
    .optional()
}

/// Every row that has not ended: what the store holds decoded.
pub(crate) fn live_rows(conn: &Connection) -> SqlResult<Vec<StoredRow>> {
    let mut statement = conn.prepare(&format!(
        "SELECT {ROW_COLUMNS} FROM sandboxes WHERE state <> 'terminal_local'"
    ))?;
    let rows = statement.query_map([], stored_row)?;
    rows.collect()
}

/// The count of rows of each stored state.
pub(crate) fn count_rows(conn: &Connection) -> SqlResult<i64> {
    conn.query_row("SELECT count(*) FROM sandboxes", [], |row| row.get(0))
}

/// Up to `limit` ended rows last changed before `cutoff_ms`, oldest first, after the page
/// cursor `after` (a row's time and ID). A row whose end the control plane has yet to hear of is
/// not among them.
pub(crate) fn ended_rows_page(
    conn: &Connection,
    cutoff_ms: i64,
    after: Option<&(i64, SandboxId)>,
    limit: usize,
) -> SqlResult<Vec<(i64, SandboxId)>> {
    let (after_ms, after_id) = match after {
        Some((at, id)) => (*at, id.to_string()),
        None => (i64::MIN, String::new()),
    };
    let mut statement = conn.prepare_cached(
        "SELECT updated_at, sandbox_id FROM sandboxes
         WHERE state = 'terminal_local' AND updated_at < ?1 AND owed_at IS NULL
           AND (updated_at > ?2 OR (updated_at = ?2 AND sandbox_id > ?3))
         ORDER BY updated_at, sandbox_id LIMIT ?4",
    )?;
    let rows = statement.query_map(
        params![cutoff_ms, after_ms, after_id, limit as i64],
        |row| {
            Ok((
                row.get(0)?,
                text_col(row, 1, "sandbox_id", SandboxId::parse)?,
            ))
        },
    )?;
    rows.collect()
}

/// Removes an ended row last changed before `cutoff_ms`; a row that changed since is kept.
pub(crate) fn delete_ended_row(
    conn: &Connection,
    sandbox: &SandboxId,
    cutoff_ms: i64,
) -> SqlResult<bool> {
    Ok(conn
        .prepare_cached(
            "DELETE FROM sandboxes
             WHERE sandbox_id = ?1 AND state = 'terminal_local' AND updated_at < ?2
               AND owed_at IS NULL",
        )?
        .execute(params![sandbox.to_string(), cutoff_ms])?
        > 0)
}

/// An operation as stored: its columns parsed, its body still encoded.
#[derive(Debug)]
pub(crate) struct StoredOperation {
    pub(crate) operation_id: OperationId,
    pub(crate) request_operation_id: Option<OperationId>,
    pub(crate) completed_at_ms: Option<i64>,
    pub(crate) seq: Option<RosterSequence>,
    pub(crate) body: Vec<u8>,
}

/// The columns of an operation to write.
#[derive(Debug)]
pub(crate) struct OperationColumns<'a> {
    pub(crate) operation_id: &'a OperationId,
    pub(crate) request_operation_id: Option<&'a OperationId>,
    pub(crate) completed_at_ms: Option<i64>,
    pub(crate) seq: Option<RosterSequence>,
    pub(crate) body: &'a [u8],
}

const OPERATION_COLUMNS: &str = "operation_id, request_operation_id, completed_at, seq, body";

fn stored_operation(row: &Row<'_>) -> SqlResult<StoredOperation> {
    Ok(StoredOperation {
        operation_id: text_col(row, 0, "operation_id", OperationId::parse)?,
        request_operation_id: opt_text_col(row, 1, "request_operation_id", OperationId::parse)?,
        completed_at_ms: row.get(2)?,
        seq: seq_col(row, 3)?,
        body: row.get(4)?,
    })
}

/// Writes an operation, replacing the record of its ID.
pub(crate) fn put_operation(conn: &Connection, op: &OperationColumns<'_>) -> SqlResult<()> {
    conn.prepare_cached(&format!(
        "INSERT INTO operations ({OPERATION_COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (operation_id) DO UPDATE SET
             request_operation_id = excluded.request_operation_id,
             completed_at = excluded.completed_at,
             seq = excluded.seq,
             body = excluded.body"
    ))?
    .execute(params![
        op.operation_id.to_string(),
        op.request_operation_id.map(ToString::to_string),
        op.completed_at_ms,
        op.seq.map(|seq| seq_text(Some(seq))),
        op.body,
    ])?;
    Ok(())
}

/// Rewrites an operation that the table holds with the same request and the same completion, or
/// none; whether it held one. No index names what this sets.
pub(crate) fn step_operation(conn: &Connection, op: &OperationColumns<'_>) -> SqlResult<bool> {
    let stepped = conn
        .prepare_cached(
            "UPDATE operations SET seq = ?4, body = ?5
             WHERE operation_id = ?1 AND request_operation_id IS ?2 AND completed_at IS ?3",
        )?
        .execute(params![
            op.operation_id.to_string(),
            op.request_operation_id.map(ToString::to_string),
            op.completed_at_ms,
            op.seq.map(|seq| seq_text(Some(seq))),
            op.body,
        ])?;
    Ok(stepped > 0)
}

/// An operation by its ID.
pub(crate) fn get_operation(
    conn: &Connection,
    operation: &OperationId,
) -> SqlResult<Option<StoredOperation>> {
    conn.prepare_cached(&format!(
        "SELECT {OPERATION_COLUMNS} FROM operations WHERE operation_id = ?1"
    ))?
    .query_row([operation.to_string()], stored_operation)
    .optional()
}

/// Every operation still in flight.
pub(crate) fn operations_in_flight(conn: &Connection) -> SqlResult<Vec<StoredOperation>> {
    let mut statement = conn.prepare_cached(&format!(
        "SELECT {OPERATION_COLUMNS} FROM operations WHERE completed_at IS NULL"
    ))?;
    let rows = statement.query_map([], stored_operation)?;
    rows.collect()
}

/// The attempts of a client's request operation.
pub(crate) fn operations_by_request(
    conn: &Connection,
    request: &OperationId,
) -> SqlResult<Vec<StoredOperation>> {
    let mut statement = conn.prepare_cached(&format!(
        "SELECT {OPERATION_COLUMNS} FROM operations WHERE request_operation_id = ?1"
    ))?;
    let rows = statement.query_map([request.to_string()], stored_operation)?;
    rows.collect()
}

/// Whether an operation finished before `cutoff_ms`.
pub(crate) fn any_finished_operation_before(conn: &Connection, cutoff_ms: i64) -> SqlResult<bool> {
    conn.prepare_cached("SELECT 1 FROM operations WHERE completed_at < ?1 LIMIT 1")?
        .query_row([cutoff_ms], |_| Ok(()))
        .optional()
        .map(|found| found.is_some())
}

/// Removes up to `limit` operations finished before `cutoff_ms`.
pub(crate) fn delete_finished_operations(
    conn: &Connection,
    cutoff_ms: i64,
    limit: usize,
) -> SqlResult<usize> {
    conn.prepare_cached(
        "DELETE FROM operations WHERE operation_id IN (
             SELECT operation_id FROM operations WHERE completed_at < ?1
             ORDER BY completed_at LIMIT ?2)",
    )?
    .execute(params![cutoff_ms, limit as i64])
}

/// Removes an operation.
pub(crate) fn delete_operation(conn: &Connection, operation: &OperationId) -> SqlResult<bool> {
    Ok(conn
        .prepare_cached("DELETE FROM operations WHERE operation_id = ?1")?
        .execute([operation.to_string()])?
        > 0)
}

/// Writes a restore refusal, replacing the sandbox's.
pub(crate) fn put_restore_refusal(conn: &Connection, refusal: &RestoreRefusal) -> SqlResult<()> {
    conn.prepare_cached(
        "INSERT INTO restore_refusals (sandbox_id, tenancy, keep_until) VALUES (?1, ?2, ?3)
         ON CONFLICT (sandbox_id) DO UPDATE SET
             tenancy = excluded.tenancy, keep_until = excluded.keep_until",
    )?
    .execute(params![
        refusal.sandbox_id.to_string(),
        u64_param(refusal.tenancy.0)?,
        refusal.keep_until_ms,
    ])?;
    Ok(())
}

/// The restore refusal of a sandbox.
pub(crate) fn get_restore_refusal(
    conn: &Connection,
    sandbox: &SandboxId,
) -> SqlResult<Option<RestoreRefusal>> {
    conn.prepare_cached(
        "SELECT sandbox_id, tenancy, keep_until FROM restore_refusals WHERE sandbox_id = ?1",
    )?
    .query_row([sandbox.to_string()], |row| {
        Ok(RestoreRefusal {
            sandbox_id: text_col(row, 0, "sandbox_id", SandboxId::parse)?,
            tenancy: Tenancy(u64_col(row, 1, "tenancy")?),
            keep_until_ms: row.get(2)?,
        })
    })
    .optional()
}

/// Removes the restore refusal of a sandbox.
pub(crate) fn delete_restore_refusal(conn: &Connection, sandbox: &SandboxId) -> SqlResult<bool> {
    Ok(conn
        .prepare_cached("DELETE FROM restore_refusals WHERE sandbox_id = ?1")?
        .execute([sandbox.to_string()])?
        > 0)
}

/// Writes a restore attempt, replacing the sandbox's.
pub(crate) fn put_restore_attempt(conn: &Connection, attempt: &RestoreAttempt) -> SqlResult<()> {
    conn.prepare_cached(
        "INSERT INTO restore_attempts (sandbox_id, tenancy, digest, keep_until, failure)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (sandbox_id) DO UPDATE SET
             tenancy = excluded.tenancy, digest = excluded.digest,
             keep_until = excluded.keep_until, failure = excluded.failure",
    )?
    .execute(params![
        attempt.sandbox_id.to_string(),
        u64_param(attempt.tenancy.0)?,
        attempt.digest.to_string(),
        attempt.keep_until_ms,
        attempt.failure,
    ])?;
    Ok(())
}

/// The restore attempt of a sandbox.
pub(crate) fn get_restore_attempt(
    conn: &Connection,
    sandbox: &SandboxId,
) -> SqlResult<Option<RestoreAttempt>> {
    conn.prepare_cached(
        "SELECT sandbox_id, tenancy, digest, keep_until, failure
         FROM restore_attempts WHERE sandbox_id = ?1",
    )?
    .query_row([sandbox.to_string()], |row| {
        Ok(RestoreAttempt {
            sandbox_id: text_col(row, 0, "sandbox_id", SandboxId::parse)?,
            tenancy: Tenancy(u64_col(row, 1, "tenancy")?),
            digest: text_col(row, 2, "digest", SemanticDigest::parse)?,
            keep_until_ms: row.get(3)?,
            failure: row.get(4)?,
        })
    })
    .optional()
}

/// Removes the restore attempt of a sandbox.
pub(crate) fn delete_restore_attempt(conn: &Connection, sandbox: &SandboxId) -> SqlResult<bool> {
    Ok(conn
        .prepare_cached("DELETE FROM restore_attempts WHERE sandbox_id = ?1")?
        .execute([sandbox.to_string()])?
        > 0)
}

/// Whether a restore attempt is under way.
pub(crate) fn any_open_restore_attempt(conn: &Connection) -> SqlResult<bool> {
    conn.prepare_cached("SELECT 1 FROM restore_attempts WHERE failure IS NULL LIMIT 1")?
        .query_row([], |_| Ok(()))
        .optional()
        .map(|found| found.is_some())
}

/// Records `failure` for every restore attempt under way.
pub(crate) fn fail_open_restore_attempts(conn: &Connection, failure: &str) -> SqlResult<usize> {
    conn.prepare_cached("UPDATE restore_attempts SET failure = ?1 WHERE failure IS NULL")?
        .execute([failure])
}

/// Writes a cancel record, replacing the sandbox's.
pub(crate) fn put_cancellation(conn: &Connection, cancel: &CancelRecord) -> SqlResult<()> {
    conn.prepare_cached(
        "INSERT INTO create_cancellations (sandbox_id, placement_operation_id, keep_until, ended)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (sandbox_id) DO UPDATE SET
             placement_operation_id = excluded.placement_operation_id,
             keep_until = excluded.keep_until,
             ended = excluded.ended",
    )?
    .execute(params![
        cancel.sandbox_id.to_string(),
        cancel.placement_operation_id.map(|op| op.to_string()),
        cancel.keep_until_ms,
        cancel.ended.map(CancelEnd::as_str),
    ])?;
    Ok(())
}

const CANCEL_COLUMNS: &str = "sandbox_id, placement_operation_id, keep_until, ended";

fn cancel_record(row: &Row<'_>) -> SqlResult<CancelRecord> {
    let ended: Option<String> = row.get(3)?;
    let ended = match ended {
        Some(text) => {
            Some(CancelEnd::parse(&text).ok_or_else(|| crate::backend::bad(3, "ended", &text))?)
        }
        None => None,
    };
    Ok(CancelRecord {
        sandbox_id: text_col(row, 0, "sandbox_id", SandboxId::parse)?,
        placement_operation_id: opt_text_col(row, 1, "placement_operation_id", OperationId::parse)?,
        keep_until_ms: row.get(2)?,
        ended,
    })
}

/// The cancel record of a sandbox.
pub(crate) fn get_cancellation(
    conn: &Connection,
    sandbox: &SandboxId,
) -> SqlResult<Option<CancelRecord>> {
    conn.prepare_cached(&format!(
        "SELECT {CANCEL_COLUMNS} FROM create_cancellations WHERE sandbox_id = ?1"
    ))?
    .query_row([sandbox.to_string()], cancel_record)
    .optional()
}

/// The cancel record that names a placement operation.
pub(crate) fn cancellation_by_placement(
    conn: &Connection,
    operation: &OperationId,
) -> SqlResult<Option<CancelRecord>> {
    conn.prepare_cached(&format!(
        "SELECT {CANCEL_COLUMNS} FROM create_cancellations
         WHERE placement_operation_id = ?1 LIMIT 1"
    ))?
    .query_row([operation.to_string()], cancel_record)
    .optional()
}

/// Removes the cancel record of a sandbox.
pub(crate) fn delete_cancellation(conn: &Connection, sandbox: &SandboxId) -> SqlResult<bool> {
    Ok(conn
        .prepare_cached("DELETE FROM create_cancellations WHERE sandbox_id = ?1")?
        .execute([sandbox.to_string()])?
        > 0)
}

/// Whether a refusal, a restore attempt or a cancellation is kept only until before `now_ms`.
pub(crate) fn any_expired_refusal(conn: &Connection, now_ms: i64) -> SqlResult<bool> {
    let refusal = conn
        .prepare_cached("SELECT 1 FROM restore_refusals WHERE keep_until < ?1 LIMIT 1")?
        .query_row([now_ms], |_| Ok(()))
        .optional()?;
    if refusal.is_some() {
        return Ok(true);
    }
    let attempt = conn
        .prepare_cached("SELECT 1 FROM restore_attempts WHERE keep_until < ?1 LIMIT 1")?
        .query_row([now_ms], |_| Ok(()))
        .optional()?;
    if attempt.is_some() {
        return Ok(true);
    }
    conn.prepare_cached("SELECT 1 FROM create_cancellations WHERE keep_until < ?1 LIMIT 1")?
        .query_row([now_ms], |_| Ok(()))
        .optional()
        .map(|found| found.is_some())
}

/// Removes up to `limit` refusals, restore attempts and cancellations each, kept until before
/// `now_ms`.
pub(crate) fn delete_expired_refusals(
    conn: &Connection,
    now_ms: i64,
    limit: usize,
) -> SqlResult<usize> {
    let refusals = conn
        .prepare_cached(
            "DELETE FROM restore_refusals WHERE sandbox_id IN (
                 SELECT sandbox_id FROM restore_refusals WHERE keep_until < ?1 LIMIT ?2)",
        )?
        .execute(params![now_ms, limit as i64])?;
    let attempts = conn
        .prepare_cached(
            "DELETE FROM restore_attempts WHERE sandbox_id IN (
                 SELECT sandbox_id FROM restore_attempts WHERE keep_until < ?1 LIMIT ?2)",
        )?
        .execute(params![now_ms, limit as i64])?;
    let cancellations = conn
        .prepare_cached(
            "DELETE FROM create_cancellations WHERE sandbox_id IN (
                 SELECT sandbox_id FROM create_cancellations WHERE keep_until < ?1 LIMIT ?2)",
        )?
        .execute(params![now_ms, limit as i64])?;
    Ok(refusals + attempts + cancellations)
}

/// Writes a network journal entry, replacing the sandbox's.
pub(crate) fn put_network(conn: &Connection, network: &NetworkResource) -> SqlResult<()> {
    conn.prepare_cached(
        "INSERT INTO network_resources (sandbox_id, state, generation, body) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (sandbox_id) DO UPDATE SET
             state = excluded.state, generation = excluded.generation, body = excluded.body",
    )?
    .execute(params![
        network.sandbox_id.to_string(),
        network.state.as_str(),
        u64_param(network.generation)?,
        network.body.as_bytes(),
    ])?;
    Ok(())
}

fn network_resource(row: &Row<'_>) -> SqlResult<NetworkResource> {
    Ok(NetworkResource {
        sandbox_id: text_col(row, 0, "sandbox_id", SandboxId::parse)?,
        state: enum_col(row, 1, "state", NetworkState::parse)?,
        generation: u64_col(row, 2, "generation")?,
        body: ShardBody::from_stored(row.get(3)?),
    })
}

/// The network journal entry of a sandbox.
pub(crate) fn get_network(
    conn: &Connection,
    sandbox: &SandboxId,
) -> SqlResult<Option<NetworkResource>> {
    conn.prepare_cached(
        "SELECT sandbox_id, state, generation, body FROM network_resources WHERE sandbox_id = ?1",
    )?
    .query_row([sandbox.to_string()], network_resource)
    .optional()
}

/// Every network journal entry.
pub(crate) fn all_networks(conn: &Connection) -> SqlResult<Vec<NetworkResource>> {
    let mut statement = conn.prepare_cached(
        "SELECT sandbox_id, state, generation, body FROM network_resources ORDER BY sandbox_id",
    )?;
    let rows = statement.query_map([], network_resource)?;
    rows.collect()
}

/// Removes the network journal entry of a sandbox.
pub(crate) fn delete_network(conn: &Connection, sandbox: &SandboxId) -> SqlResult<bool> {
    Ok(conn
        .prepare_cached("DELETE FROM network_resources WHERE sandbox_id = ?1")?
        .execute([sandbox.to_string()])?
        > 0)
}

/// Writes a native admission, replacing the sandbox's.
pub(crate) fn put_admission(conn: &Connection, admission: &NativeAdmission) -> SqlResult<()> {
    conn.prepare_cached(
        "INSERT INTO native_admissions (sandbox_id, generation, mark, phase, body)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (sandbox_id) DO UPDATE SET
             generation = excluded.generation, mark = excluded.mark,
             phase = excluded.phase, body = excluded.body",
    )?
    .execute(params![
        admission.sandbox_id.to_string(),
        u64_param(admission.generation)?,
        u64_param(admission.mark)?,
        admission.phase,
        admission.body.as_bytes(),
    ])?;
    Ok(())
}

fn native_admission(row: &Row<'_>) -> SqlResult<NativeAdmission> {
    Ok(NativeAdmission {
        sandbox_id: text_col(row, 0, "sandbox_id", SandboxId::parse)?,
        generation: u64_col(row, 1, "generation")?,
        mark: u64_col(row, 2, "mark")?,
        phase: row.get(3)?,
        body: ShardBody::from_stored(row.get(4)?),
    })
}

/// The native admission of a sandbox.
pub(crate) fn get_admission(
    conn: &Connection,
    sandbox: &SandboxId,
) -> SqlResult<Option<NativeAdmission>> {
    conn.prepare_cached(
        "SELECT sandbox_id, generation, mark, phase, body FROM native_admissions
         WHERE sandbox_id = ?1",
    )?
    .query_row([sandbox.to_string()], native_admission)
    .optional()
}

/// Every native admission.
pub(crate) fn all_admissions(conn: &Connection) -> SqlResult<Vec<NativeAdmission>> {
    let mut statement = conn.prepare_cached(
        "SELECT sandbox_id, generation, mark, phase, body FROM native_admissions
         ORDER BY sandbox_id",
    )?;
    let rows = statement.query_map([], native_admission)?;
    rows.collect()
}

/// Removes the native admission of a sandbox.
pub(crate) fn delete_admission(conn: &Connection, sandbox: &SandboxId) -> SqlResult<bool> {
    Ok(conn
        .prepare_cached("DELETE FROM native_admissions WHERE sandbox_id = ?1")?
        .execute([sandbox.to_string()])?
        > 0)
}

fn retiring_text(retiring: &[u64]) -> String {
    retiring
        .iter()
        .map(u64::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

/// Writes the mark epoch's row.
pub(crate) fn put_marks(conn: &Connection, marks: &NativeMarks) -> SqlResult<()> {
    conn.prepare_cached(
        "INSERT INTO native_marks (id, epoch, boot_id, high_water, retiring)
         VALUES (1, ?1, ?2, ?3, ?4)
         ON CONFLICT (id) DO UPDATE SET
             epoch = excluded.epoch, boot_id = excluded.boot_id,
             high_water = excluded.high_water, retiring = excluded.retiring",
    )?
    .execute(params![
        u64_param(marks.epoch)?,
        marks.boot_id,
        u64_param(marks.high_water)?,
        retiring_text(&marks.retiring),
    ])?;
    Ok(())
}

/// The mark epoch's row.
pub(crate) fn get_marks(conn: &Connection) -> SqlResult<Option<NativeMarks>> {
    conn.prepare_cached(
        "SELECT epoch, boot_id, high_water, retiring FROM native_marks WHERE id = 1",
    )?
    .query_row([], |row| {
        let retiring = text_col(row, 3, "retiring", |text: &str| {
            if text.is_empty() {
                Ok(Vec::new())
            } else {
                text.split(',').map(str::parse::<u64>).collect()
            }
        })?;
        Ok(NativeMarks {
            epoch: u64_col(row, 0, "epoch")?,
            boot_id: row.get(1)?,
            high_water: u64_col(row, 2, "high_water")?,
            retiring,
        })
    })
    .optional()
}
