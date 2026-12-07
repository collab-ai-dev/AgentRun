//! Durable cluster operations: create and exact replay, fenced milestones, leases, failures, and
//! the pending feed the admin worker's coordinators read.

use std::collections::HashMap;

use agentrun_internal_api::models::{
    HandoffOutcome, InternalError, InternalOperationView, MigrationFailureRequest,
    OperationCreateRequest, OperationEvent, OperationEventBatch, OperationFailureRequest,
    OperationKind, OperationLease, OperationLeaseRequest, OperationPhase, OperationStatus,
    OperationUpdateRequest, SandboxProgress,
};
use serde_json::Value as Json;

use super::{artifacts, from_json, to_json};
use crate::backend::{Cond, Lock, Row, Select, Tx, Value};
use crate::error::{Refusal, Result, refuse};
use crate::schema::Table;

/// A create's answer: whether it made the operation.
#[derive(Clone, Debug, PartialEq)]
pub struct Created {
    pub view: InternalOperationView,
    pub created: bool,
}

/// Whether a status ends the operation.
pub fn terminal(status: OperationStatus) -> bool {
    matches!(status, OperationStatus::Completed | OperationStatus::Failed)
}

fn kind_text(kind: OperationKind) -> Result<String> {
    let json = to_json("operation kind", &kind)?;
    Ok(json.trim_matches('"').to_owned())
}

/// One stored operation: its view and its lease columns.
#[derive(Clone, Debug)]
pub struct Stored {
    pub view: InternalOperationView,
    pub lease_holder: Option<String>,
    pub lease_fence: i64,
    pub lease_until: i64,
    pub stamp: i64,
}

fn stored_of(row: &Row) -> Result<Stored> {
    let mut view: InternalOperationView = from_json("operation", row.text("body")?)?;
    view.revision = u64::try_from(row.int("revision")?).unwrap_or(0);
    view.updated_at = row.int("updated_at")?;
    Ok(Stored {
        view,
        lease_holder: row.opt_text("lease_holder")?.map(str::to_owned),
        lease_fence: row.int("lease_fence")?,
        lease_until: row.int("lease_until")?,
        stamp: row.int("stamp")?,
    })
}

fn row_of(stored: &Stored, ended_at: Option<i64>) -> Result<Row> {
    let v = &stored.view;
    Row::new(
        Table::Operations,
        vec![
            Value::text(v.operation_id.to_string()),
            Value::text(&v.tenant_id),
            Value::text(kind_text(v.kind)?),
            Value::text(&v.idempotency_key),
            Value::text(&v.request_digest),
            Value::opt_text(v.sandbox_id.clone()),
            Value::Int(i64::try_from(v.revision).unwrap_or(i64::MAX)),
            Value::from(!terminal(v.status)),
            Value::opt_int(v.deadline),
            Value::opt_text(stored.lease_holder.clone()),
            Value::Int(stored.lease_fence),
            Value::Int(stored.lease_until),
            Value::Int(stored.stamp),
            Value::Int(v.created_at),
            Value::Int(v.updated_at),
            Value::opt_int(ended_at),
            Value::text(to_json("operation", v)?),
        ],
    )
}

/// One operation, locked as asked.
pub fn load(
    tx: &mut dyn Tx,
    operation_id: &agentrun_identity::Uuid,
    lock: Lock,
) -> Result<Option<Stored>> {
    tx.get(
        Table::Operations,
        &[Value::text(operation_id.to_string())],
        lock,
    )?
    .as_ref()
    .map(stored_of)
    .transpose()
}

/// Writes a change of an operation: moves its revision and its stamp, and ends it when its status
/// is terminal. An operation that ends keeps no sealed source of a toolkit build.
pub fn save_change(tx: &mut dyn Tx, stored: &mut Stored) -> Result<()> {
    let now = tx.now_ms()?;
    stored.view.revision = stored.view.revision.saturating_add(1);
    stored.view.updated_at = now;
    stored.stamp = tx.stamp()?;
    let ended = terminal(stored.view.status).then_some(now);
    if ended.is_some() {
        erase_sealed(&mut stored.view);
    }
    tx.update(&row_of(stored, ended)?)?;
    Ok(())
}

/// Drops the sealed source a toolkit build's plan keeps: nothing sends the build once its
/// operation has ended.
pub fn erase_sealed(view: &mut InternalOperationView) {
    if let Some(build) = view
        .coordinator_plan
        .as_mut()
        .and_then(|plan| plan.toolkit_build.as_mut())
    {
        build.sealed_source = None;
    }
}

/// Creates an operation, or answers the one this key already made. A replay with another request
/// digest is an idempotency conflict.
pub fn create(tx: &mut dyn Tx, request: &OperationCreateRequest) -> Result<Created> {
    if let Some(stored) = load(tx, &request.operation_id, Lock::Update)? {
        let v = &stored.view;
        if v.tenant_id != request.tenant_id
            || v.idempotency_key != request.idempotency_key
            || v.kind != request.kind
        {
            return refuse(
                Refusal::IdempotencyConflict,
                "the operation ID names another tenant, key or kind",
            );
        }
        if v.request_digest != request.request_digest {
            return refuse(
                Refusal::IdempotencyConflict,
                "the key was used with another request",
            );
        }
        return Ok(Created {
            view: stored.view,
            created: false,
        });
    }
    let now = tx.now_ms()?;
    let stamp = tx.stamp()?;
    let view = InternalOperationView {
        operation_id: request.operation_id,
        tenant_id: request.tenant_id.clone(),
        idempotency_key: request.idempotency_key.clone(),
        request_digest: request.request_digest.clone(),
        sandbox_id: request.sandbox_id.clone(),
        kind: request.kind,
        status: OperationStatus::Accepted,
        phase: OperationPhase::Validating,
        revision: 1,
        requested_completion: request.requested_completion,
        coordinator_plan: request.coordinator_plan.clone(),
        artifact_stage: request.artifact_stage.clone(),
        artifact_progress: None,
        sandbox_progress: None,
        children: request.children.clone(),
        result: None,
        error: None,
        deadline: request.deadline,
        created_at: now,
        updated_at: now,
    };
    let stored = Stored {
        view,
        lease_holder: None,
        lease_fence: 0,
        lease_until: 0,
        stamp,
    };
    tx.insert(&row_of(&stored, None)?)?;
    if let Some(stage) = &request.artifact_stage {
        if stage.operation_id != request.operation_id || stage.tenant_id != request.tenant_id {
            return refuse(
                Refusal::InvalidRequest,
                "the staged artifact names another operation or tenant",
            );
        }
        artifacts::stage(tx, stage)?;
    }
    Ok(Created {
        view: stored.view,
        created: true,
    })
}

/// Reads one operation.
pub fn get(
    tx: &mut dyn Tx,
    operation_id: &agentrun_identity::Uuid,
) -> Result<InternalOperationView> {
    match load(tx, operation_id, Lock::None)? {
        Some(stored) => Ok(stored.view),
        None => refuse(Refusal::NotFound, format!("no operation {operation_id}")),
    }
}

fn same_milestone(view: &InternalOperationView, update: &OperationUpdateRequest) -> bool {
    view.status == update.status
        && view.phase == update.phase
        && view.artifact_progress == update.artifact_progress
        && view.sandbox_progress == update.sandbox_progress
        && view.children == update.children
        && view.result == update.result
        && view.error == update.error
}

/// Applies a milestone fenced by the operation's revision and its coordinator's lease.
pub fn update(
    tx: &mut dyn Tx,
    operation_id: &agentrun_identity::Uuid,
    update: &OperationUpdateRequest,
) -> Result<InternalOperationView> {
    let Some(mut stored) = load(tx, operation_id, Lock::Update)? else {
        return refuse(Refusal::NotFound, format!("no operation {operation_id}"));
    };
    let fence = i64::try_from(update.lease_fence).unwrap_or(-1);
    let holds = stored.lease_holder.as_deref() == Some(update.holder.as_str())
        && stored.lease_fence == fence;
    // A milestone whose answer was lost: the operation already stands where it moved it.
    if holds
        && stored.view.revision == update.expected_revision.saturating_add(1)
        && same_milestone(&stored.view, update)
    {
        return Ok(stored.view);
    }
    if terminal(stored.view.status) {
        return refuse(Refusal::LifecycleConflict, "the operation has ended");
    }
    let now = tx.now_ms()?;
    if !holds || stored.lease_until <= now {
        return refuse(
            Refusal::LifecycleConflict,
            "the caller does not hold the operation's lease",
        );
    }
    if stored.view.revision != update.expected_revision {
        return refuse(
            Refusal::LifecycleConflict,
            format!(
                "the operation is at revision {}, not {}",
                stored.view.revision, update.expected_revision
            ),
        );
    }
    if stored.view.kind == OperationKind::Migrate
        && update.status == OperationStatus::Failed
        && super::handoffs::committed(tx, &stored.view)?
    {
        return refuse(
            Refusal::LifecycleConflict,
            "the migration's handoff has committed",
        );
    }
    let v = &mut stored.view;
    v.status = update.status;
    v.phase = update.phase;
    v.artifact_progress = update.artifact_progress.clone();
    v.sandbox_progress = update.sandbox_progress;
    v.children = update.children.clone();
    v.result = update.result.clone();
    v.error = update.error.clone();
    save_change(tx, &mut stored)?;
    Ok(stored.view)
}

/// Ends an operation nothing coordinates with the error it ended on.
pub fn fail(
    tx: &mut dyn Tx,
    operation_id: &agentrun_identity::Uuid,
    request: &OperationFailureRequest,
) -> Result<InternalOperationView> {
    let Some(mut stored) = load(tx, operation_id, Lock::Update)? else {
        return refuse(Refusal::NotFound, format!("no operation {operation_id}"));
    };
    if terminal(stored.view.status) {
        return Ok(stored.view);
    }
    if stored.view.kind == OperationKind::Migrate && super::handoffs::committed(tx, &stored.view)? {
        return refuse(
            Refusal::LifecycleConflict,
            "the migration's handoff has committed",
        );
    }
    stored.view.status = OperationStatus::Failed;
    stored.view.error = Some(request.error.clone());
    save_change(tx, &mut stored)?;
    Ok(stored.view)
}

/// The result a migration's end records: why, where the sandbox is, and the message.
pub fn migration_result(
    reason: Option<&str>,
    outcome: Option<HandoffOutcome>,
    message: &str,
) -> Result<HashMap<String, Json>> {
    let mut result = HashMap::new();
    if let Some(reason) = reason {
        result.insert("reason".to_owned(), Json::String(reason.to_owned()));
    }
    let outcome = match outcome {
        Some(o) => serde_json::to_value(o).unwrap_or(Json::Null),
        None => Json::Null,
    };
    result.insert("outcome".to_owned(), outcome);
    result.insert("message".to_owned(), Json::String(message.to_owned()));
    Ok(result)
}

/// Ends a migration that did not move its sandbox. Refused once its handoff has committed.
pub fn fail_migration(
    tx: &mut dyn Tx,
    operation_id: &agentrun_identity::Uuid,
    request: &MigrationFailureRequest,
) -> Result<InternalOperationView> {
    let Some(mut stored) = load(tx, operation_id, Lock::Update)? else {
        return refuse(Refusal::NotFound, format!("no operation {operation_id}"));
    };
    if stored.view.kind != OperationKind::Migrate {
        return refuse(Refusal::InvalidRequest, "the operation is not a migration");
    }
    if terminal(stored.view.status) {
        return Ok(stored.view);
    }
    if super::handoffs::committed(tx, &stored.view)? {
        return refuse(
            Refusal::LifecycleConflict,
            "the migration's handoff has committed",
        );
    }
    let reason = serde_json::to_value(request.reason)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned));
    stored.view.status = OperationStatus::Failed;
    stored.view.result = Some(migration_result(
        reason.as_deref(),
        request.outcome,
        &request.message,
    )?);
    save_change(tx, &mut stored)?;
    Ok(stored.view)
}

/// Acquires or renews a coordinator's lease on an operation.
pub fn lease(
    tx: &mut dyn Tx,
    operation_id: &agentrun_identity::Uuid,
    request: &OperationLeaseRequest,
) -> Result<OperationLease> {
    let Some(mut stored) = load(tx, operation_id, Lock::Update)? else {
        return refuse(Refusal::NotFound, format!("no operation {operation_id}"));
    };
    if terminal(stored.view.status) {
        return refuse(Refusal::LifecycleConflict, "the operation has ended");
    }
    let now = tx.now_ms()?;
    let until = now.saturating_add(
        i64::try_from(request.ttl_secs)
            .unwrap_or(i64::MAX)
            .saturating_mul(1000),
    );
    let held = stored.lease_until > now;
    let incumbent = stored.lease_holder.as_deref() == Some(request.holder.as_str());
    if held && !incumbent {
        return Ok(OperationLease {
            operation_id: *operation_id,
            holder: stored.lease_holder.clone().unwrap_or_default(),
            fence: u64::try_from(stored.lease_fence).unwrap_or(0),
            lease_until: stored.lease_until,
        });
    }
    if held && incumbent {
        stored.lease_until = until.max(stored.lease_until);
    } else {
        stored.lease_holder = Some(request.holder.clone());
        stored.lease_fence = stored.lease_fence.saturating_add(1);
        stored.lease_until = until;
    }
    let ended = None;
    tx.update(&row_of(&stored, ended)?)?;
    Ok(OperationLease {
        operation_id: *operation_id,
        holder: request.holder.clone(),
        fence: u64::try_from(stored.lease_fence).unwrap_or(0),
        lease_until: stored.lease_until,
    })
}

/// Every open operation, oldest last write first, with the horizon.
pub fn pending(tx: &mut dyn Tx, limit: i64) -> Result<OperationEventBatch> {
    let horizon = tx.horizon()?;
    let rows = tx.select(
        &Select::from(Table::Operations)
            .when(Cond::Eq("open", Value::Int(1)))
            .asc("stamp")
            .asc("operation_id")
            .limit(limit),
    )?;
    let mut events = Vec::with_capacity(rows.len());
    for row in &rows {
        let stored = stored_of(row)?;
        events.push(OperationEvent {
            global_revision: u64::try_from(stored.stamp.max(1)).unwrap_or(1),
            operation: stored.view,
        });
    }
    Ok(OperationEventBatch {
        current_revision: u64::try_from(horizon).unwrap_or(0),
        events,
    })
}

/// Completes an operation a node-driven commit ends (an archived pause): `completed` with the
/// sandbox's progress. An operation that has ended stays as it is.
pub fn complete_archive(tx: &mut dyn Tx, operation_id: &agentrun_identity::Uuid) -> Result<()> {
    let Some(mut stored) = load(tx, operation_id, Lock::Update)? else {
        return Ok(());
    };
    if terminal(stored.view.status) {
        return Ok(());
    }
    stored.view.status = OperationStatus::Completed;
    stored.view.phase = OperationPhase::Finalizing;
    stored.view.sandbox_progress = Some(SandboxProgress::ArchiveCommitted);
    save_change(tx, &mut stored)
}

/// Fails an operation whose attempt was superseded by its settlement.
pub fn supersede(
    tx: &mut dyn Tx,
    operation_id: &agentrun_identity::Uuid,
    message: &str,
) -> Result<()> {
    let Some(mut stored) = load(tx, operation_id, Lock::Update)? else {
        return Ok(());
    };
    if terminal(stored.view.status) {
        return Ok(());
    }
    stored.view.status = OperationStatus::Failed;
    stored.view.error = Some(InternalError {
        code: agentrun_internal_api::models::InternalErrorCode::OperationSuperseded,
        message: message.to_owned(),
        retryable: false,
        request_id: agentrun_identity::Uuid::default(),
    });
    save_change(tx, &mut stored)
}

/// Ends a migration with where its sandbox is.
pub fn end_migration(
    tx: &mut dyn Tx,
    operation_id: &agentrun_identity::Uuid,
    status: OperationStatus,
    reason: Option<&str>,
    outcome: HandoffOutcome,
    message: &str,
    extra: &[(&str, Json)],
) -> Result<()> {
    let Some(mut stored) = load(tx, operation_id, Lock::Update)? else {
        return Ok(());
    };
    if terminal(stored.view.status) {
        return Ok(());
    }
    let mut result = migration_result(reason, Some(outcome), message)?;
    for (k, v) in extra {
        result.insert((*k).to_owned(), v.clone());
    }
    stored.view.status = status;
    stored.view.phase = OperationPhase::Finalizing;
    stored.view.result = Some(result);
    save_change(tx, &mut stored)
}

/// How long an ended operation is kept before it is dropped (and its key may make a new one).
pub const RETENTION_MS: i64 = 604_800_000;

/// Drops operations that ended more than `retention_ms` ago, at most `limit`.
pub fn prune(tx: &mut dyn Tx, retention_ms: i64, limit: i64) -> Result<u64> {
    let now = tx.now_ms()?;
    let rows = tx.select(
        &Select::from(Table::Operations)
            .when(Cond::Eq("open", Value::Int(0)))
            .when(Cond::Lt(
                "ended_at",
                Value::Int(now.saturating_sub(retention_ms)),
            ))
            .asc("ended_at")
            .limit(limit)
            .lock(Lock::UpdateSkipLocked),
    )?;
    let mut dropped = 0;
    for row in rows {
        if tx.delete(Table::Operations, &row.key())? {
            dropped += 1;
        }
    }
    Ok(dropped)
}
