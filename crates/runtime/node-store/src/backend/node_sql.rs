//! The statements of the node database's tables.

use agentrun_identity::{ArtifactId, ExecutionId, NodeId, NodeTag, OperationId, SandboxId};
use rusqlite::types::ValueRef;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::backend::{SqlResult, enum_col, opt_text_col, schema, text_col, u64_col, u64_param};
use crate::body::JsonBody;
use crate::record::{
    ArchiveClass, ArchiveRow, ArtifactRow, ClaimTable, CondemnationRow, CustodyCheckpointRow,
    CustodyRow, EncodeOwner, FailureReportRow, KeptCopyRow, MemoryEncodeRow, MountAttachmentRow,
    MountPinRow, MountSessionRow, NodeIdentityRow, PublicationIntentRow, ReplicaRow, RootfsCutRow,
    RootfsHeadRow, RootfsObjectRow, StoredClaim, TemplateRow,
};

fn body(row: &Row<'_>, index: usize) -> SqlResult<JsonBody> {
    Ok(JsonBody::from_stored(row.get(index)?))
}

fn collect<T>(
    conn: &Connection,
    sql: &str,
    params: impl rusqlite::Params,
    map: impl FnMut(&Row<'_>) -> SqlResult<T>,
) -> SqlResult<Vec<T>> {
    let mut statement = conn.prepare_cached(sql)?;
    let rows = statement.query_map(params, map)?;
    rows.collect()
}

fn changed(conn: &Connection, sql: &str, params: impl rusqlite::Params) -> SqlResult<bool> {
    Ok(conn.prepare_cached(sql)?.execute(params)? > 0)
}

/// Forgets every sandbox record, as the first open of another incarnation does.
pub(crate) fn forget_sandboxes(conn: &Connection) -> SqlResult<()> {
    conn.execute_batch(schema::FORGET_SANDBOXES)
}

/// Forgets every file the node held, as the first open after a host reboot does at `now_ms`:
/// a publication that is not stored ends, and one that is keeps its row.
pub(crate) fn forget_files(conn: &Connection, now_ms: i64) -> SqlResult<()> {
    conn.execute_batch(schema::FORGET_FILES)?;
    conn.execute(schema::END_PUBLICATIONS, [now_ms])?;
    conn.execute(schema::PUBLICATIONS_NOT_HELD, [])?;
    Ok(())
}

// ---------------------------------------------------------------- artifacts

const ARTIFACT: &str = "SELECT artifact_id, kind, created_at, body FROM artifacts";

fn artifact(row: &Row<'_>) -> SqlResult<ArtifactRow> {
    Ok(ArtifactRow {
        artifact_id: text_col(row, 0, "artifact_id", ArtifactId::parse)?,
        kind: row.get(1)?,
        created_at_ms: row.get(2)?,
        body: body(row, 3)?,
    })
}

pub(crate) fn put_artifact(conn: &Connection, row: &ArtifactRow) -> SqlResult<()> {
    conn.prepare_cached(
        "INSERT INTO artifacts (artifact_id, kind, created_at, body) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (artifact_id) DO UPDATE SET
             kind = excluded.kind, created_at = excluded.created_at, body = excluded.body",
    )?
    .execute(params![
        row.artifact_id.to_string(),
        row.kind,
        row.created_at_ms,
        row.body.as_bytes()
    ])?;
    Ok(())
}

pub(crate) fn get_artifact(conn: &Connection, id: &ArtifactId) -> SqlResult<Option<ArtifactRow>> {
    conn.prepare_cached(&format!("{ARTIFACT} WHERE artifact_id = ?1"))?
        .query_row([id.to_string()], artifact)
        .optional()
}

pub(crate) fn artifacts(conn: &Connection) -> SqlResult<Vec<ArtifactRow>> {
    collect(
        conn,
        &format!("{ARTIFACT} ORDER BY artifact_id"),
        [],
        artifact,
    )
}

/// Every row that claims a checkpoint directory, as it is stored: each artifact, then each
/// publication job in none of the phases `ended`.
pub(crate) fn claims(conn: &Connection, ended: &[&str]) -> SqlResult<Vec<StoredClaim>> {
    let mut claims = Vec::new();
    for table in ClaimTable::ALL {
        let state = match table {
            ClaimTable::Artifacts => "kind",
            ClaimTable::PublicationIntents => "phase",
        };
        let name = table.as_str();
        let mut statement = conn.prepare_cached(&format!(
            "SELECT artifact_id, {state}, body FROM {name} ORDER BY artifact_id"
        ))?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            let bytes = |index| -> SqlResult<Vec<u8>> {
                Ok(match row.get_ref(index)? {
                    ValueRef::Text(bytes) | ValueRef::Blob(bytes) => bytes.to_vec(),
                    ValueRef::Integer(number) => number.to_string().into_bytes(),
                    ValueRef::Real(number) => number.to_string().into_bytes(),
                    ValueRef::Null => Vec::new(),
                })
            };
            let text = |index| bytes(index).map(|text| String::from_utf8_lossy(&text).into_owned());
            let state = text(1)?;
            if table == ClaimTable::PublicationIntents && ended.contains(&state.as_str()) {
                continue;
            }
            claims.push(StoredClaim {
                table,
                key: text(0)?,
                state,
                body: bytes(2)?,
            });
        }
    }
    Ok(claims)
}

/// Removes a claim while its row holds the body that was read.
pub(crate) fn delete_claim(conn: &Connection, claim: &StoredClaim) -> SqlResult<bool> {
    changed(
        conn,
        &format!(
            "DELETE FROM {} WHERE artifact_id = ?1 AND CAST(body AS BLOB) = ?2",
            claim.table.as_str()
        ),
        params![claim.key, claim.body],
    )
}

pub(crate) fn delete_artifact(conn: &Connection, id: &ArtifactId) -> SqlResult<bool> {
    changed(
        conn,
        "DELETE FROM artifacts WHERE artifact_id = ?1",
        [id.to_string()],
    )
}

// ---------------------------------------------------------------- templates

const TEMPLATE: &str = "SELECT name, registered_at, body FROM templates";

fn template(row: &Row<'_>) -> SqlResult<TemplateRow> {
    Ok(TemplateRow {
        name: row.get(0)?,
        registered_at_ms: row.get(1)?,
        body: body(row, 2)?,
    })
}

pub(crate) fn put_template(conn: &Connection, row: &TemplateRow) -> SqlResult<()> {
    conn.prepare_cached(
        "INSERT INTO templates (name, registered_at, body) VALUES (?1, ?2, ?3)
         ON CONFLICT (name) DO UPDATE SET
             registered_at = excluded.registered_at, body = excluded.body",
    )?
    .execute(params![row.name, row.registered_at_ms, row.body.as_bytes()])?;
    Ok(())
}

pub(crate) fn get_template(conn: &Connection, name: &str) -> SqlResult<Option<TemplateRow>> {
    conn.prepare_cached(&format!("{TEMPLATE} WHERE name = ?1"))?
        .query_row([name], template)
        .optional()
}

pub(crate) fn templates(conn: &Connection) -> SqlResult<Vec<TemplateRow>> {
    collect(conn, &format!("{TEMPLATE} ORDER BY name"), [], template)
}

pub(crate) fn delete_template(conn: &Connection, name: &str) -> SqlResult<bool> {
    changed(conn, "DELETE FROM templates WHERE name = ?1", [name])
}

// ---------------------------------------------------------------- node identity

const IDENTITY: &str = "SELECT node_id, node_tag, accepted FROM node_identity";

fn identity(row: &Row<'_>) -> SqlResult<NodeIdentityRow> {
    Ok(NodeIdentityRow {
        node_id: text_col(row, 0, "node_id", NodeId::parse)?,
        node_tag: text_col(row, 1, "node_tag", NodeTag::parse)?,
        accepted: row.get(2)?,
    })
}

pub(crate) fn put_identity(conn: &Connection, row: &NodeIdentityRow) -> SqlResult<()> {
    conn.prepare_cached(
        "INSERT INTO node_identity (node_id, node_tag, accepted) VALUES (?1, ?2, ?3)
         ON CONFLICT (node_id) DO UPDATE SET
             node_tag = excluded.node_tag, accepted = excluded.accepted",
    )?
    .execute(params![
        row.node_id.to_string(),
        row.node_tag.to_string(),
        row.accepted
    ])?;
    Ok(())
}

pub(crate) fn get_identity(conn: &Connection, id: &NodeId) -> SqlResult<Option<NodeIdentityRow>> {
    conn.prepare_cached(&format!("{IDENTITY} WHERE node_id = ?1"))?
        .query_row([id.to_string()], identity)
        .optional()
}

pub(crate) fn identities(conn: &Connection) -> SqlResult<Vec<NodeIdentityRow>> {
    collect(conn, &format!("{IDENTITY} ORDER BY node_id"), [], identity)
}

// ---------------------------------------------------------------- archives

const ARCHIVE: &str =
    "SELECT sandbox_id, artifact_id, stage, attempt, next_at, body, class FROM archives";

fn archive(row: &Row<'_>) -> SqlResult<ArchiveRow> {
    Ok(ArchiveRow {
        sandbox_id: text_col(row, 0, "sandbox_id", SandboxId::parse)?,
        artifact_id: text_col(row, 1, "artifact_id", ArtifactId::parse)?,
        stage: row.get(2)?,
        attempt: row.get(3)?,
        next_at_ms: row.get(4)?,
        body: body(row, 5)?,
        class: ArchiveClass::of_number(row.get(6)?),
    })
}

pub(crate) fn put_archive(conn: &Connection, row: &ArchiveRow) -> SqlResult<()> {
    conn.prepare_cached(
        "INSERT INTO archives (sandbox_id, artifact_id, stage, attempt, next_at, body, class)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT (sandbox_id) DO UPDATE SET
             artifact_id = excluded.artifact_id, stage = excluded.stage,
             attempt = excluded.attempt, next_at = excluded.next_at, body = excluded.body,
             class = excluded.class",
    )?
    .execute(params![
        row.sandbox_id.to_string(),
        row.artifact_id.to_string(),
        row.stage,
        row.attempt,
        row.next_at_ms,
        row.body.as_bytes(),
        row.class.number()
    ])?;
    Ok(())
}

pub(crate) fn get_archive(conn: &Connection, id: &SandboxId) -> SqlResult<Option<ArchiveRow>> {
    conn.prepare_cached(&format!("{ARCHIVE} WHERE sandbox_id = ?1"))?
        .query_row([id.to_string()], archive)
        .optional()
}

pub(crate) fn archives_due(
    conn: &Connection,
    class: ArchiveClass,
    now_ms: i64,
    limit: usize,
) -> SqlResult<Vec<ArchiveRow>> {
    collect(
        conn,
        &format!("{ARCHIVE} WHERE class = ?1 AND next_at <= ?2 ORDER BY next_at LIMIT ?3"),
        params![class.number(), now_ms, limit as i64],
        archive,
    )
}

pub(crate) fn next_archive_due(conn: &Connection, now_ms: i64) -> SqlResult<Option<i64>> {
    let mut next = None;
    for class in ArchiveClass::ALL {
        // One seek of the index a class.
        let due: Option<i64> = conn
            .prepare_cached("SELECT MIN(next_at) FROM archives WHERE class = ?1 AND next_at > ?2")?
            .query_row(params![class.number(), now_ms], |row| row.get(0))?;
        next = match (next, due) {
            (Some(next), Some(due)) => Some(std::cmp::min::<i64>(next, due)),
            (next, due) => next.or(due),
        };
    }
    Ok(next)
}

pub(crate) fn archives_of_artifact(
    conn: &Connection,
    id: &ArtifactId,
) -> SqlResult<Vec<ArchiveRow>> {
    collect(
        conn,
        &format!("{ARCHIVE} WHERE artifact_id = ?1"),
        [id.to_string()],
        archive,
    )
}

pub(crate) fn archives(conn: &Connection) -> SqlResult<Vec<ArchiveRow>> {
    collect(conn, &format!("{ARCHIVE} ORDER BY sandbox_id"), [], archive)
}

pub(crate) fn delete_archive(conn: &Connection, id: &SandboxId) -> SqlResult<bool> {
    changed(
        conn,
        "DELETE FROM archives WHERE sandbox_id = ?1",
        [id.to_string()],
    )
}

/// Removes a sandbox's archive only while it still archives `artifact`.
pub(crate) fn delete_archive_of(
    conn: &Connection,
    sandbox: &SandboxId,
    artifact: &ArtifactId,
) -> SqlResult<bool> {
    changed(
        conn,
        "DELETE FROM archives WHERE sandbox_id = ?1 AND artifact_id = ?2",
        params![sandbox.to_string(), artifact.to_string()],
    )
}

// ---------------------------------------------------------------- memory encodes

const ENCODE: &str = "SELECT artifact_id, sandbox_id, owner, body FROM memory_encodes";

fn encode(row: &Row<'_>) -> SqlResult<MemoryEncodeRow> {
    Ok(MemoryEncodeRow {
        artifact_id: text_col(row, 0, "artifact_id", ArtifactId::parse)?,
        sandbox_id: text_col(row, 1, "sandbox_id", SandboxId::parse)?,
        owner: enum_col(row, 2, "owner", EncodeOwner::parse)?,
        body: body(row, 3)?,
    })
}

pub(crate) fn put_encode(conn: &Connection, row: &MemoryEncodeRow) -> SqlResult<()> {
    conn.prepare_cached(
        "INSERT INTO memory_encodes (artifact_id, sandbox_id, owner, body) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (artifact_id) DO UPDATE SET
             sandbox_id = excluded.sandbox_id, owner = excluded.owner, body = excluded.body",
    )?
    .execute(params![
        row.artifact_id.to_string(),
        row.sandbox_id.to_string(),
        row.owner.as_str(),
        row.body.as_bytes()
    ])?;
    Ok(())
}

pub(crate) fn get_encode(conn: &Connection, id: &ArtifactId) -> SqlResult<Option<MemoryEncodeRow>> {
    conn.prepare_cached(&format!("{ENCODE} WHERE artifact_id = ?1"))?
        .query_row([id.to_string()], encode)
        .optional()
}

pub(crate) fn pausing_encode(
    conn: &Connection,
    sandbox: &SandboxId,
) -> SqlResult<Option<MemoryEncodeRow>> {
    conn.prepare_cached(&format!(
        "{ENCODE} WHERE sandbox_id = ?1 AND owner = 'pause'"
    ))?
    .query_row([sandbox.to_string()], encode)
    .optional()
}

pub(crate) fn encodes(conn: &Connection) -> SqlResult<Vec<MemoryEncodeRow>> {
    collect(conn, &format!("{ENCODE} ORDER BY artifact_id"), [], encode)
}

pub(crate) fn delete_encode(conn: &Connection, id: &ArtifactId) -> SqlResult<bool> {
    changed(
        conn,
        "DELETE FROM memory_encodes WHERE artifact_id = ?1",
        [id.to_string()],
    )
}

/// Removes a pause's encode only while that sandbox's pause still owns it.
pub(crate) fn delete_pausing_encode(
    conn: &Connection,
    artifact: &ArtifactId,
    sandbox: &SandboxId,
) -> SqlResult<bool> {
    changed(
        conn,
        "DELETE FROM memory_encodes WHERE artifact_id = ?1 AND sandbox_id = ?2 AND owner = 'pause'",
        params![artifact.to_string(), sandbox.to_string()],
    )
}

// ---------------------------------------------------------------- kept copies

const KEPT: &str = "SELECT artifact_id, kept_at, ask_at, body FROM kept_copies";

fn kept(row: &Row<'_>) -> SqlResult<KeptCopyRow> {
    Ok(KeptCopyRow {
        artifact_id: text_col(row, 0, "artifact_id", ArtifactId::parse)?,
        kept_at_ms: row.get(1)?,
        ask_at_ms: row.get(2)?,
        body: body(row, 3)?,
    })
}

pub(crate) fn put_kept(conn: &Connection, row: &KeptCopyRow) -> SqlResult<()> {
    conn.prepare_cached(
        "INSERT INTO kept_copies (artifact_id, kept_at, ask_at, body) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (artifact_id) DO UPDATE SET
             kept_at = excluded.kept_at, ask_at = excluded.ask_at, body = excluded.body",
    )?
    .execute(params![
        row.artifact_id.to_string(),
        row.kept_at_ms,
        row.ask_at_ms,
        row.body.as_bytes()
    ])?;
    Ok(())
}

pub(crate) fn get_kept(conn: &Connection, id: &ArtifactId) -> SqlResult<Option<KeptCopyRow>> {
    conn.prepare_cached(&format!("{KEPT} WHERE artifact_id = ?1"))?
        .query_row([id.to_string()], kept)
        .optional()
}

pub(crate) fn kept_before(
    conn: &Connection,
    cutoff_ms: i64,
    limit: usize,
) -> SqlResult<Vec<KeptCopyRow>> {
    collect(
        conn,
        &format!("{KEPT} WHERE ask_at IS NULL AND kept_at < ?1 ORDER BY kept_at LIMIT ?2"),
        params![cutoff_ms, limit as i64],
        kept,
    )
}

pub(crate) fn kept_to_ask(
    conn: &Connection,
    now_ms: i64,
    limit: usize,
) -> SqlResult<Vec<KeptCopyRow>> {
    collect(
        conn,
        &format!("{KEPT} WHERE ask_at <= ?1 ORDER BY ask_at LIMIT ?2"),
        params![now_ms, limit as i64],
        kept,
    )
}

pub(crate) fn kept_for_others(conn: &Connection) -> SqlResult<u64> {
    let count: i64 = conn
        .prepare_cached("SELECT COUNT(*) FROM kept_copies WHERE ask_at IS NOT NULL")?
        .query_row([], |row| row.get(0))?;
    Ok(u64::try_from(count).unwrap_or(0))
}

pub(crate) fn delete_kept(conn: &Connection, id: &ArtifactId) -> SqlResult<bool> {
    changed(
        conn,
        "DELETE FROM kept_copies WHERE artifact_id = ?1",
        [id.to_string()],
    )
}

// ---------------------------------------------------------------- failure reports

const FAILURE: &str = "SELECT operation_id, due_at, body FROM failure_reports";

fn failure(row: &Row<'_>) -> SqlResult<FailureReportRow> {
    Ok(FailureReportRow {
        operation_id: text_col(row, 0, "operation_id", OperationId::parse)?,
        due_at_ms: row.get(1)?,
        body: body(row, 2)?,
    })
}

pub(crate) fn put_failure(conn: &Connection, row: &FailureReportRow) -> SqlResult<()> {
    conn.prepare_cached(
        "INSERT INTO failure_reports (operation_id, due_at, body) VALUES (?1, ?2, ?3)
         ON CONFLICT (operation_id) DO UPDATE SET
             due_at = excluded.due_at, body = excluded.body",
    )?
    .execute(params![
        row.operation_id.to_string(),
        row.due_at_ms,
        row.body.as_bytes()
    ])?;
    Ok(())
}

pub(crate) fn get_failure(
    conn: &Connection,
    id: &OperationId,
) -> SqlResult<Option<FailureReportRow>> {
    conn.prepare_cached(&format!("{FAILURE} WHERE operation_id = ?1"))?
        .query_row([id.to_string()], failure)
        .optional()
}

pub(crate) fn failures_due(
    conn: &Connection,
    now_ms: i64,
    limit: usize,
) -> SqlResult<Vec<FailureReportRow>> {
    collect(
        conn,
        &format!("{FAILURE} WHERE due_at <= ?1 ORDER BY due_at LIMIT ?2"),
        params![now_ms, limit as i64],
        failure,
    )
}

pub(crate) fn next_failure(conn: &Connection) -> SqlResult<Option<i64>> {
    conn.prepare_cached("SELECT MIN(due_at) FROM failure_reports")?
        .query_row([], |row| row.get(0))
}

pub(crate) fn delete_failure(conn: &Connection, id: &OperationId) -> SqlResult<bool> {
    changed(
        conn,
        "DELETE FROM failure_reports WHERE operation_id = ?1",
        [id.to_string()],
    )
}

// ---------------------------------------------------------------- publication intents

const INTENT: &str =
    "SELECT artifact_id, phase, updated_at, ended_at, body FROM publication_intents";

fn intent(row: &Row<'_>) -> SqlResult<PublicationIntentRow> {
    Ok(PublicationIntentRow {
        artifact_id: text_col(row, 0, "artifact_id", ArtifactId::parse)?,
        phase: row.get(1)?,
        updated_at_ms: row.get(2)?,
        ended_at_ms: row.get(3)?,
        body: body(row, 4)?,
    })
}

pub(crate) fn insert_intent(conn: &Connection, row: &PublicationIntentRow) -> SqlResult<()> {
    conn.prepare_cached(
        "INSERT INTO publication_intents (artifact_id, phase, updated_at, ended_at, body)
         VALUES (?1, ?2, ?3, ?4, ?5)",
    )?
    .execute(params![
        row.artifact_id.to_string(),
        row.phase,
        row.updated_at_ms,
        row.ended_at_ms,
        row.body.as_bytes()
    ])?;
    Ok(())
}

/// Moves an intent from `expected_phase` to the row's phase and body; false when the stored
/// phase is another.
pub(crate) fn swap_intent(
    conn: &Connection,
    expected_phase: &str,
    row: &PublicationIntentRow,
) -> SqlResult<bool> {
    changed(
        conn,
        "UPDATE publication_intents
         SET phase = ?3, updated_at = ?4, ended_at = ?5, body = ?6
         WHERE artifact_id = ?1 AND phase = ?2",
        params![
            row.artifact_id.to_string(),
            expected_phase,
            row.phase,
            row.updated_at_ms,
            row.ended_at_ms,
            row.body.as_bytes()
        ],
    )
}

pub(crate) fn get_intent(
    conn: &Connection,
    id: &ArtifactId,
) -> SqlResult<Option<PublicationIntentRow>> {
    conn.prepare_cached(&format!("{INTENT} WHERE artifact_id = ?1"))?
        .query_row([id.to_string()], intent)
        .optional()
}

pub(crate) fn intents_in_phase(
    conn: &Connection,
    phase: &str,
) -> SqlResult<Vec<PublicationIntentRow>> {
    collect(
        conn,
        &format!("{INTENT} WHERE phase = ?1 ORDER BY artifact_id"),
        [phase],
        intent,
    )
}

/// Calls `each` with the intents in a phase, one row in memory at a time, until it answers that
/// it wants no more.
pub(crate) fn each_intent_in_phase(
    conn: &Connection,
    phase: &str,
    mut each: impl FnMut(PublicationIntentRow) -> bool,
) -> SqlResult<()> {
    let mut statement =
        conn.prepare_cached(&format!("{INTENT} WHERE phase = ?1 ORDER BY artifact_id"))?;
    for row in statement.query_map([phase], intent)? {
        if !each(row?) {
            break;
        }
    }
    Ok(())
}

/// As [`each_intent_in_phase`], over every intent.
pub(crate) fn every_intent(
    conn: &Connection,
    mut each: impl FnMut(PublicationIntentRow) -> bool,
) -> SqlResult<()> {
    let mut statement = conn.prepare_cached(&format!("{INTENT} ORDER BY artifact_id"))?;
    for row in statement.query_map([], intent)? {
        if !each(row?) {
            break;
        }
    }
    Ok(())
}

pub(crate) fn delete_intent(conn: &Connection, id: &ArtifactId) -> SqlResult<bool> {
    changed(
        conn,
        "DELETE FROM publication_intents WHERE artifact_id = ?1",
        [id.to_string()],
    )
}

// ---------------------------------------------------------------- rootfs cuts, heads, objects

const CUT: &str = "SELECT operation_id, sandbox_id, phase, body FROM rootfs_cuts";

fn cut(row: &Row<'_>) -> SqlResult<RootfsCutRow> {
    Ok(RootfsCutRow {
        operation_id: text_col(row, 0, "operation_id", OperationId::parse)?,
        sandbox_id: text_col(row, 1, "sandbox_id", SandboxId::parse)?,
        phase: row.get(2)?,
        body: body(row, 3)?,
    })
}

pub(crate) fn put_cut(conn: &Connection, row: &RootfsCutRow) -> SqlResult<()> {
    conn.prepare_cached(
        "INSERT INTO rootfs_cuts (operation_id, sandbox_id, phase, body) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (operation_id) DO UPDATE SET
             sandbox_id = excluded.sandbox_id, phase = excluded.phase, body = excluded.body",
    )?
    .execute(params![
        row.operation_id.to_string(),
        row.sandbox_id.to_string(),
        row.phase,
        row.body.as_bytes()
    ])?;
    Ok(())
}

pub(crate) fn get_cut(conn: &Connection, id: &OperationId) -> SqlResult<Option<RootfsCutRow>> {
    conn.prepare_cached(&format!("{CUT} WHERE operation_id = ?1"))?
        .query_row([id.to_string()], cut)
        .optional()
}

pub(crate) fn cuts_in_phase(conn: &Connection, phase: &str) -> SqlResult<Vec<RootfsCutRow>> {
    collect(
        conn,
        &format!("{CUT} WHERE phase = ?1 ORDER BY operation_id"),
        [phase],
        cut,
    )
}

pub(crate) fn cuts_of_sandbox(
    conn: &Connection,
    sandbox: &SandboxId,
) -> SqlResult<Vec<RootfsCutRow>> {
    collect(
        conn,
        &format!("{CUT} WHERE sandbox_id = ?1 ORDER BY operation_id"),
        [sandbox.to_string()],
        cut,
    )
}

pub(crate) fn delete_cut(conn: &Connection, id: &OperationId) -> SqlResult<bool> {
    changed(
        conn,
        "DELETE FROM rootfs_cuts WHERE operation_id = ?1",
        [id.to_string()],
    )
}

const HEAD: &str = "SELECT sandbox_id, execution_id, revision, body FROM rootfs_heads";

fn head(row: &Row<'_>) -> SqlResult<RootfsHeadRow> {
    Ok(RootfsHeadRow {
        sandbox_id: text_col(row, 0, "sandbox_id", SandboxId::parse)?,
        execution_id: text_col(row, 1, "execution_id", ExecutionId::parse)?,
        revision: u64_col(row, 2, "revision")?,
        body: body(row, 3)?,
    })
}

/// Writes a head where the sandbox has none; false where it has one.
pub(crate) fn insert_head(conn: &Connection, row: &RootfsHeadRow) -> SqlResult<bool> {
    changed(
        conn,
        "INSERT INTO rootfs_heads (sandbox_id, execution_id, revision, body)
         VALUES (?1, ?2, ?3, ?4) ON CONFLICT (sandbox_id) DO NOTHING",
        params![
            row.sandbox_id.to_string(),
            row.execution_id.to_string(),
            u64_param(row.revision)?,
            row.body.as_bytes()
        ],
    )
}

/// Moves a head from `expected` (execution, revision) to the row; false when the stored head is
/// another.
pub(crate) fn swap_head(
    conn: &Connection,
    expected: (&ExecutionId, u64),
    row: &RootfsHeadRow,
) -> SqlResult<bool> {
    changed(
        conn,
        "UPDATE rootfs_heads SET execution_id = ?4, revision = ?5, body = ?6
         WHERE sandbox_id = ?1 AND execution_id = ?2 AND revision = ?3",
        params![
            row.sandbox_id.to_string(),
            expected.0.to_string(),
            u64_param(expected.1)?,
            row.execution_id.to_string(),
            u64_param(row.revision)?,
            row.body.as_bytes()
        ],
    )
}

pub(crate) fn get_head(conn: &Connection, id: &SandboxId) -> SqlResult<Option<RootfsHeadRow>> {
    conn.prepare_cached(&format!("{HEAD} WHERE sandbox_id = ?1"))?
        .query_row([id.to_string()], head)
        .optional()
}

pub(crate) fn heads(conn: &Connection) -> SqlResult<Vec<RootfsHeadRow>> {
    collect(conn, &format!("{HEAD} ORDER BY sandbox_id"), [], head)
}

pub(crate) fn delete_head(conn: &Connection, id: &SandboxId) -> SqlResult<bool> {
    changed(
        conn,
        "DELETE FROM rootfs_heads WHERE sandbox_id = ?1",
        [id.to_string()],
    )
}

const OBJECT: &str = "SELECT digest, recorded_at, body FROM rootfs_objects";

fn object(row: &Row<'_>) -> SqlResult<RootfsObjectRow> {
    Ok(RootfsObjectRow {
        digest: row.get(0)?,
        recorded_at_ms: row.get(1)?,
        body: body(row, 2)?,
    })
}

pub(crate) fn put_object(conn: &Connection, row: &RootfsObjectRow) -> SqlResult<()> {
    conn.prepare_cached(
        "INSERT INTO rootfs_objects (digest, recorded_at, body) VALUES (?1, ?2, ?3)
         ON CONFLICT (digest) DO UPDATE SET
             recorded_at = excluded.recorded_at, body = excluded.body",
    )?
    .execute(params![row.digest, row.recorded_at_ms, row.body.as_bytes()])?;
    Ok(())
}

pub(crate) fn get_object(conn: &Connection, digest: &str) -> SqlResult<Option<RootfsObjectRow>> {
    conn.prepare_cached(&format!("{OBJECT} WHERE digest = ?1"))?
        .query_row([digest], object)
        .optional()
}

pub(crate) fn objects_before(
    conn: &Connection,
    cutoff_ms: i64,
    limit: usize,
) -> SqlResult<Vec<RootfsObjectRow>> {
    collect(
        conn,
        &format!("{OBJECT} WHERE recorded_at < ?1 ORDER BY recorded_at LIMIT ?2"),
        params![cutoff_ms, limit as i64],
        object,
    )
}

pub(crate) fn delete_object(conn: &Connection, digest: &str) -> SqlResult<bool> {
    changed(
        conn,
        "DELETE FROM rootfs_objects WHERE digest = ?1",
        [digest],
    )
}

// ---------------------------------------------------------------- mount ledgers

const SESSION: &str = "SELECT session_id, opened_at, body FROM mount_sessions";

fn session(row: &Row<'_>) -> SqlResult<MountSessionRow> {
    Ok(MountSessionRow {
        session_id: row.get(0)?,
        opened_at_ms: row.get(1)?,
        body: body(row, 2)?,
    })
}

pub(crate) fn put_session(conn: &Connection, row: &MountSessionRow) -> SqlResult<()> {
    conn.prepare_cached(
        "INSERT INTO mount_sessions (session_id, opened_at, body) VALUES (?1, ?2, ?3)
         ON CONFLICT (session_id) DO UPDATE SET
             opened_at = excluded.opened_at, body = excluded.body",
    )?
    .execute(params![
        row.session_id,
        row.opened_at_ms,
        row.body.as_bytes()
    ])?;
    Ok(())
}

pub(crate) fn get_session(conn: &Connection, id: &str) -> SqlResult<Option<MountSessionRow>> {
    conn.prepare_cached(&format!("{SESSION} WHERE session_id = ?1"))?
        .query_row([id], session)
        .optional()
}

pub(crate) fn sessions(conn: &Connection) -> SqlResult<Vec<MountSessionRow>> {
    collect(conn, &format!("{SESSION} ORDER BY session_id"), [], session)
}

pub(crate) fn delete_session(conn: &Connection, id: &str) -> SqlResult<bool> {
    changed(
        conn,
        "DELETE FROM mount_sessions WHERE session_id = ?1",
        [id],
    )
}

const ATTACHMENT: &str = "SELECT sandbox_id, mount_name, session_id, body FROM mount_attachments";

fn attachment(row: &Row<'_>) -> SqlResult<MountAttachmentRow> {
    Ok(MountAttachmentRow {
        sandbox_id: text_col(row, 0, "sandbox_id", SandboxId::parse)?,
        mount_name: row.get(1)?,
        session_id: row.get(2)?,
        body: body(row, 3)?,
    })
}

pub(crate) fn put_attachment(conn: &Connection, row: &MountAttachmentRow) -> SqlResult<()> {
    conn.prepare_cached(
        "INSERT INTO mount_attachments (sandbox_id, mount_name, session_id, body)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (sandbox_id, mount_name) DO UPDATE SET
             session_id = excluded.session_id, body = excluded.body",
    )?
    .execute(params![
        row.sandbox_id.to_string(),
        row.mount_name,
        row.session_id,
        row.body.as_bytes()
    ])?;
    Ok(())
}

pub(crate) fn get_attachment(
    conn: &Connection,
    sandbox: &SandboxId,
    mount: &str,
) -> SqlResult<Option<MountAttachmentRow>> {
    conn.prepare_cached(&format!(
        "{ATTACHMENT} WHERE sandbox_id = ?1 AND mount_name = ?2"
    ))?
    .query_row(params![sandbox.to_string(), mount], attachment)
    .optional()
}

pub(crate) fn attachments(conn: &Connection) -> SqlResult<Vec<MountAttachmentRow>> {
    collect(
        conn,
        &format!("{ATTACHMENT} ORDER BY sandbox_id, mount_name"),
        [],
        attachment,
    )
}

pub(crate) fn attachments_of_sandbox(
    conn: &Connection,
    sandbox: &SandboxId,
) -> SqlResult<Vec<MountAttachmentRow>> {
    collect(
        conn,
        &format!("{ATTACHMENT} WHERE sandbox_id = ?1 ORDER BY mount_name"),
        [sandbox.to_string()],
        attachment,
    )
}

pub(crate) fn attachments_of_session(
    conn: &Connection,
    session: &str,
) -> SqlResult<Vec<MountAttachmentRow>> {
    collect(
        conn,
        &format!("{ATTACHMENT} WHERE session_id = ?1 ORDER BY sandbox_id, mount_name"),
        [session],
        attachment,
    )
}

/// Whether a sandbox still holds a mount: an attachment or a pin.
pub(crate) fn holds_mounts(conn: &Connection, sandbox: &SandboxId) -> SqlResult<bool> {
    let text = sandbox.to_string();
    let attached = conn
        .prepare_cached("SELECT 1 FROM mount_attachments WHERE sandbox_id = ?1 LIMIT 1")?
        .query_row([&text], |_| Ok(()))
        .optional()?;
    if attached.is_some() {
        return Ok(true);
    }
    conn.prepare_cached("SELECT 1 FROM mount_pins WHERE sandbox_id = ?1 LIMIT 1")?
        .query_row([&text], |_| Ok(()))
        .optional()
        .map(|found| found.is_some())
}

pub(crate) fn delete_attachment(
    conn: &Connection,
    sandbox: &SandboxId,
    mount: &str,
) -> SqlResult<bool> {
    changed(
        conn,
        "DELETE FROM mount_attachments WHERE sandbox_id = ?1 AND mount_name = ?2",
        params![sandbox.to_string(), mount],
    )
}

const PIN: &str = "SELECT sandbox_id, mount_name, digest, pinned_at FROM mount_pins";

fn pin(row: &Row<'_>) -> SqlResult<MountPinRow> {
    Ok(MountPinRow {
        sandbox_id: text_col(row, 0, "sandbox_id", SandboxId::parse)?,
        mount_name: row.get(1)?,
        digest: row.get(2)?,
        pinned_at_ms: row.get(3)?,
    })
}

pub(crate) fn put_pin(conn: &Connection, row: &MountPinRow) -> SqlResult<()> {
    conn.prepare_cached(
        "INSERT INTO mount_pins (sandbox_id, mount_name, digest, pinned_at) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (sandbox_id, mount_name, digest) DO UPDATE SET pinned_at = excluded.pinned_at",
    )?
    .execute(params![
        row.sandbox_id.to_string(),
        row.mount_name,
        row.digest,
        row.pinned_at_ms
    ])?;
    Ok(())
}

pub(crate) fn pins_of_sandbox(
    conn: &Connection,
    sandbox: &SandboxId,
) -> SqlResult<Vec<MountPinRow>> {
    collect(
        conn,
        &format!("{PIN} WHERE sandbox_id = ?1 ORDER BY mount_name, digest"),
        [sandbox.to_string()],
        pin,
    )
}

pub(crate) fn delete_pin(
    conn: &Connection,
    sandbox: &SandboxId,
    mount: &str,
    digest: &str,
) -> SqlResult<bool> {
    changed(
        conn,
        "DELETE FROM mount_pins WHERE sandbox_id = ?1 AND mount_name = ?2 AND digest = ?3",
        params![sandbox.to_string(), mount, digest],
    )
}

// ---------------------------------------------------------------- replicas

const REPLICA: &str = "SELECT sandbox_id, tenancy, round, held_artifact, flight_artifact, next_at,
     committed_at, body FROM replicas";

fn replica(row: &Row<'_>) -> SqlResult<ReplicaRow> {
    Ok(ReplicaRow {
        sandbox_id: text_col(row, 0, "sandbox_id", SandboxId::parse)?,
        tenancy: u64_col(row, 1, "tenancy")?,
        round: u64_col(row, 2, "round")?,
        held_artifact: opt_text_col(row, 3, "held_artifact", ArtifactId::parse)?,
        flight_artifact: opt_text_col(row, 4, "flight_artifact", ArtifactId::parse)?,
        next_at_ms: row.get(5)?,
        committed_at_ms: row.get(6)?,
        body: body(row, 7)?,
    })
}

pub(crate) fn put_replica(conn: &Connection, row: &ReplicaRow) -> SqlResult<()> {
    conn.prepare_cached(
        "INSERT INTO replicas (sandbox_id, tenancy, round, held_artifact, flight_artifact,
             next_at, committed_at, body)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT (sandbox_id) DO UPDATE SET
             tenancy = excluded.tenancy, round = excluded.round,
             held_artifact = excluded.held_artifact, flight_artifact = excluded.flight_artifact,
             next_at = excluded.next_at, committed_at = excluded.committed_at,
             body = excluded.body",
    )?
    .execute(params![
        row.sandbox_id.to_string(),
        u64_param(row.tenancy)?,
        u64_param(row.round)?,
        row.held_artifact.map(|id| id.to_string()),
        row.flight_artifact.map(|id| id.to_string()),
        row.next_at_ms,
        row.committed_at_ms,
        row.body.as_bytes()
    ])?;
    Ok(())
}

pub(crate) fn get_replica(conn: &Connection, id: &SandboxId) -> SqlResult<Option<ReplicaRow>> {
    conn.prepare_cached(&format!("{REPLICA} WHERE sandbox_id = ?1"))?
        .query_row([id.to_string()], replica)
        .optional()
}

pub(crate) fn replicas_due(
    conn: &Connection,
    now_ms: i64,
    limit: usize,
) -> SqlResult<Vec<ReplicaRow>> {
    collect(
        conn,
        &format!("{REPLICA} WHERE next_at <= ?1 ORDER BY next_at LIMIT ?2"),
        params![now_ms, limit as i64],
        replica,
    )
}

/// Whether a replica holds an artifact or has it in flight: the collection of artifacts asks
/// before it drops a row.
pub(crate) fn replica_holds(conn: &Connection, id: &ArtifactId) -> SqlResult<bool> {
    let text = id.to_string();
    let held = conn
        .prepare_cached("SELECT 1 FROM replicas WHERE held_artifact = ?1 LIMIT 1")?
        .query_row([&text], |_| Ok(()))
        .optional()?;
    if held.is_some() {
        return Ok(true);
    }
    conn.prepare_cached("SELECT 1 FROM replicas WHERE flight_artifact = ?1 LIMIT 1")?
        .query_row([&text], |_| Ok(()))
        .optional()
        .map(|found| found.is_some())
}

pub(crate) fn delete_replica(conn: &Connection, id: &SandboxId) -> SqlResult<bool> {
    changed(
        conn,
        "DELETE FROM replicas WHERE sandbox_id = ?1",
        [id.to_string()],
    )
}

// ---------------------------------------------------------------- condemnations

const CONDEMNATION: &str =
    "SELECT origin_id, condemnation_id, acknowledged, body FROM condemnations";

fn condemnation(row: &Row<'_>) -> SqlResult<CondemnationRow> {
    Ok(CondemnationRow {
        origin_id: row.get(0)?,
        condemnation_id: u64_col(row, 1, "condemnation_id")?,
        acknowledged: row.get(2)?,
        body: body(row, 3)?,
    })
}

pub(crate) fn put_condemnation(conn: &Connection, row: &CondemnationRow) -> SqlResult<()> {
    conn.prepare_cached(
        "INSERT INTO condemnations (origin_id, condemnation_id, acknowledged, body)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (origin_id, condemnation_id) DO UPDATE SET
             acknowledged = excluded.acknowledged, body = excluded.body",
    )?
    .execute(params![
        row.origin_id,
        u64_param(row.condemnation_id)?,
        row.acknowledged,
        row.body.as_bytes()
    ])?;
    Ok(())
}

pub(crate) fn get_condemnation(
    conn: &Connection,
    origin: &str,
    id: u64,
) -> SqlResult<Option<CondemnationRow>> {
    conn.prepare_cached(&format!(
        "{CONDEMNATION} WHERE origin_id = ?1 AND condemnation_id = ?2"
    ))?
    .query_row(params![origin, u64_param(id)?], condemnation)
    .optional()
}

pub(crate) fn condemnations(conn: &Connection) -> SqlResult<Vec<CondemnationRow>> {
    collect(
        conn,
        &format!("{CONDEMNATION} ORDER BY origin_id, condemnation_id"),
        [],
        condemnation,
    )
}

pub(crate) fn delete_condemnations_through(
    conn: &Connection,
    origin: &str,
    id: u64,
) -> SqlResult<usize> {
    conn.prepare_cached("DELETE FROM condemnations WHERE origin_id = ?1 AND condemnation_id <= ?2")?
        .execute(params![origin, u64_param(id)?])
}

// ---------------------------------------------------------------- custody

const CUSTODY: &str = "SELECT attempt_id, phase, updated_at, released_at, body FROM custody";

fn custody(row: &Row<'_>) -> SqlResult<CustodyRow> {
    Ok(CustodyRow {
        attempt_id: row.get(0)?,
        phase: row.get(1)?,
        updated_at_ms: row.get(2)?,
        released_at_ms: row.get(3)?,
        body: body(row, 4)?,
    })
}

pub(crate) fn put_custody(conn: &Connection, row: &CustodyRow) -> SqlResult<()> {
    conn.prepare_cached(
        "INSERT INTO custody (attempt_id, phase, updated_at, released_at, body)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (attempt_id) DO UPDATE SET
             phase = excluded.phase, updated_at = excluded.updated_at,
             released_at = excluded.released_at, body = excluded.body",
    )?
    .execute(params![
        row.attempt_id,
        row.phase,
        row.updated_at_ms,
        row.released_at_ms,
        row.body.as_bytes()
    ])?;
    Ok(())
}

pub(crate) fn get_custody(conn: &Connection, id: &str) -> SqlResult<Option<CustodyRow>> {
    conn.prepare_cached(&format!("{CUSTODY} WHERE attempt_id = ?1"))?
        .query_row([id], custody)
        .optional()
}

/// Up to `limit` custody rows not released, oldest change first, after `after` (a page).
pub(crate) fn custody_page(
    conn: &Connection,
    after: &str,
    limit: usize,
) -> SqlResult<Vec<CustodyRow>> {
    collect(
        conn,
        &format!(
            "{CUSTODY} WHERE released_at IS NULL AND attempt_id > ?1 ORDER BY attempt_id LIMIT ?2"
        ),
        params![after, limit as i64],
        custody,
    )
}

/// Up to `limit` custody rows released before `cutoff_ms`, earliest release first.
pub(crate) fn custody_released_before(
    conn: &Connection,
    cutoff_ms: i64,
    limit: usize,
) -> SqlResult<Vec<CustodyRow>> {
    collect(
        conn,
        &format!(
            "{CUSTODY} WHERE released_at IS NOT NULL AND released_at < ?1 \
             ORDER BY released_at, attempt_id LIMIT ?2"
        ),
        params![cutoff_ms, limit as i64],
        custody,
    )
}

pub(crate) fn delete_custody(conn: &Connection, id: &str) -> SqlResult<bool> {
    changed(conn, "DELETE FROM custody WHERE attempt_id = ?1", [id])
}

const CUSTODY_CHECKPOINT: &str = "SELECT artifact_id, attempt_id, body FROM custody_checkpoints";

fn custody_checkpoint(row: &Row<'_>) -> SqlResult<CustodyCheckpointRow> {
    Ok(CustodyCheckpointRow {
        artifact_id: text_col(row, 0, "artifact_id", ArtifactId::parse)?,
        attempt_id: row.get(1)?,
        body: body(row, 2)?,
    })
}

pub(crate) fn put_custody_checkpoint(
    conn: &Connection,
    row: &CustodyCheckpointRow,
) -> SqlResult<()> {
    conn.prepare_cached(
        "INSERT INTO custody_checkpoints (artifact_id, attempt_id, body) VALUES (?1, ?2, ?3)
         ON CONFLICT (artifact_id) DO UPDATE SET
             attempt_id = excluded.attempt_id, body = excluded.body",
    )?
    .execute(params![
        row.artifact_id.to_string(),
        row.attempt_id,
        row.body.as_bytes()
    ])?;
    Ok(())
}

pub(crate) fn get_custody_checkpoint(
    conn: &Connection,
    id: &ArtifactId,
) -> SqlResult<Option<CustodyCheckpointRow>> {
    conn.prepare_cached(&format!("{CUSTODY_CHECKPOINT} WHERE artifact_id = ?1"))?
        .query_row([id.to_string()], custody_checkpoint)
        .optional()
}

pub(crate) fn custody_checkpoints_of(
    conn: &Connection,
    attempt: &str,
) -> SqlResult<Vec<CustodyCheckpointRow>> {
    collect(
        conn,
        &format!("{CUSTODY_CHECKPOINT} WHERE attempt_id = ?1 ORDER BY artifact_id"),
        [attempt],
        custody_checkpoint,
    )
}

pub(crate) fn delete_custody_checkpoint(conn: &Connection, id: &ArtifactId) -> SqlResult<bool> {
    changed(
        conn,
        "DELETE FROM custody_checkpoints WHERE artifact_id = ?1",
        [id.to_string()],
    )
}

// ---------------------------------------------------------------- retention

/// Whether a node table holds a row past its retention.
pub(crate) fn any_node_history_before(conn: &Connection, cutoff_ms: i64) -> SqlResult<bool> {
    let intent = conn
        .prepare_cached("SELECT 1 FROM publication_intents WHERE ended_at < ?1 LIMIT 1")?
        .query_row([cutoff_ms], |_| Ok(()))
        .optional()?;
    if intent.is_some() {
        return Ok(true);
    }
    conn.prepare_cached("SELECT 1 FROM custody WHERE released_at < ?1 LIMIT 1")?
        .query_row([cutoff_ms], |_| Ok(()))
        .optional()
        .map(|found| found.is_some())
}

/// Removes up to `limit` ended publication intents and up to `limit` released custody rows
/// (with their checkpoints) past their retention.
pub(crate) fn delete_node_history(
    conn: &Connection,
    cutoff_ms: i64,
    limit: usize,
) -> SqlResult<usize> {
    let intents = conn
        .prepare_cached(
            "DELETE FROM publication_intents WHERE artifact_id IN (
                 SELECT artifact_id FROM publication_intents WHERE ended_at < ?1
                 ORDER BY ended_at LIMIT ?2)",
        )?
        .execute(params![cutoff_ms, limit as i64])?;
    let custody = conn
        .prepare_cached(
            "DELETE FROM custody WHERE attempt_id IN (
                 SELECT attempt_id FROM custody WHERE released_at < ?1
                 ORDER BY released_at LIMIT ?2)",
        )?
        .execute(params![cutoff_ms, limit as i64])?;
    Ok(intents + custody)
}
