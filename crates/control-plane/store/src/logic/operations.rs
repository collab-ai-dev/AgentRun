//! Durable cluster operations: create and exact replay, fenced milestones, leases, failures, and
//! the pending feed the admin worker's coordinators read.

use std::collections::{BTreeMap, HashMap};

use agentrun_cp_rules::operation;
use agentrun_internal_api::models::{
    ArtifactProgress, ArtifactProgressState, ExpiredOperationPage, HandoffOutcome, InternalError,
    InternalErrorCode, InternalOperationView, MigrationFailureRequest, NodeInstanceKey, NodeStart,
    OperationChanges, OperationCreateRequest, OperationEvent, OperationEventBatch,
    OperationFailureRequest, OperationKind, OperationLease, OperationLeaseRequest, OperationPhase,
    OperationQuery, OperationStatus, OperationUpdateRequest, SandboxProgress, StoreTemplateWrite,
    ToolkitReadyRequest,
};
use serde_json::Value as Json;

use super::{Limits, admitted, anchors, artifacts, from_json, readable, ruled, templates, to_json};
use crate::backend::{Cond, Lock, Row, Select, Tx, Value};
use crate::error::{Refusal, Result, refuse, tell};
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

/// The kind `text` spells on the wire, if any does.
pub fn kind_named(text: &str) -> Result<Option<OperationKind>> {
    for kind in KINDS {
        if kind_text(kind)? == text {
            return Ok(Some(kind));
        }
    }
    Ok(None)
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
    view.revision = row.count("revision")?;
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
            Value::Int(v.deadline.unwrap_or(i64::MAX)),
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

/// Whether an operation of `kind` makes the checkpoint that a template version starts from.
pub(super) fn makes_startup(kind: OperationKind) -> bool {
    matches!(
        kind,
        OperationKind::TemplatePrepare | OperationKind::TemplatePublish
    )
}

/// Ends a build as completed that is to end as failed, where its version starts from its
/// checkpoint: its coordinator made both and could not say so any more (its answer was lost, it
/// died, its node left or the deadline passed), and whoever asked for the version would make it
/// again beside this one. What the build still stages is locked first, as a write that has a
/// version start from it does.
fn complete_made(tx: &mut dyn Tx, view: &mut InternalOperationView) -> Result<()> {
    let (Some(plan), Some(stage)) = (&view.coordinator_plan, &view.artifact_stage) else {
        return Ok(());
    };
    let publication = plan.template_publish.as_ref().map(|p| &p.artifact_id);
    let started = || match &plan.template_prepare_request.as_ref()?.workload.start {
        NodeStart::NodeBootRegistered(boot) => Some(&boot.registered.artifact_id),
        _ => None,
    };
    let Some(version) = publication.or_else(started) else {
        return Ok(());
    };
    let checkpoint = &stage.artifact_id;
    let Some(made) = artifacts::load(tx, checkpoint, Lock::Update, false)? else {
        return Ok(());
    };
    let Some(version) = templates::starting_from(tx, version, checkpoint)? else {
        return Ok(());
    };
    view.result = Some(operation::version_result(&version, checkpoint));
    view.artifact_progress = Some(ArtifactProgress {
        state: ArtifactProgressState::Ready,
        manifest_digest: made.record.manifest_digest,
        ready_revision: made.record.ready_revision,
        error: None,
        sealed_at: None,
    });
    view.status = OperationStatus::Completed;
    view.error = None;
    Ok(())
}

/// Writes a change of an operation: moves its revision and its stamp, and ends it when its status
/// is terminal. An operation that ends keeps no sealed source of a toolkit build, one that fails
/// leaves nothing staged, and a build that has its version never fails.
pub fn save_change(tx: &mut dyn Tx, stored: &mut Stored) -> Result<()> {
    if stored.view.status == OperationStatus::Failed && makes_startup(stored.view.kind) {
        complete_made(tx, &mut stored.view)?;
    }
    let now = tx.now_ms()?;
    stored.view.revision = stored.view.revision.saturating_add(1);
    stored.view.updated_at = now;
    stored.stamp = tx.stamp()?;
    let ended = terminal(stored.view.status).then_some(now);
    if ended.is_some() {
        erase_sealed(&mut stored.view);
    }
    tx.update(&row_of(stored, ended)?)?;
    let view = &stored.view;
    if view.status == OperationStatus::Failed
        && let Some(stage) = &view.artifact_stage
    {
        let why = view.error.as_ref();
        let why = why.map_or("the build's operation failed", |e| e.message.as_str());
        let for_starts = makes_startup(view.kind);
        artifacts::abandon(tx, &stage.artifact_id, &view.operation_id, for_starts, why)?;
    }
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

/// Whether a tenant asks for operations of `kind` itself. A migration is the cell's own work (a
/// drain moves a node's sandboxes), so no tenant's count may refuse it.
fn asked_by_tenant(kind: OperationKind) -> bool {
    match kind {
        OperationKind::Pause
        | OperationKind::Fork
        | OperationKind::TemplatePrepare
        | OperationKind::TemplatePublish
        | OperationKind::ToolkitBuild => true,
        OperationKind::Migrate => false,
    }
}

/// Every kind of operation.
pub const KINDS: [OperationKind; 6] = [
    OperationKind::Pause,
    OperationKind::Fork,
    OperationKind::TemplatePrepare,
    OperationKind::TemplatePublish,
    OperationKind::Migrate,
    OperationKind::ToolkitBuild,
];

/// Refuses a tenant that already holds `max_open` open operations it asked for: past it, one
/// tenant's stuck work would fill the coordinators' reads. The count takes no lock, so two creates
/// at once may pass it by one.
fn check_open(tx: &mut dyn Tx, tenant_id: &str, max_open: i64) -> Result<()> {
    let asked = KINDS
        .into_iter()
        .filter(|kind| asked_by_tenant(*kind))
        .map(|kind| kind_text(kind).map(Value::Text))
        .collect::<Result<Vec<_>>>()?;
    let open = tx.count(
        Table::Operations,
        &[
            Cond::Eq("open", Value::Int(1)),
            Cond::Eq("tenant_id", Value::text(tenant_id)),
            Cond::In("kind", asked),
        ],
    )?;
    if open >= max_open {
        return tell(
            Refusal::QuotaExceeded,
            format!("the tenant has {open} operations that have not ended, of at most {max_open}"),
        );
    }
    Ok(())
}

/// Creates an operation, or answers the one this key already made. A replay with another request
/// digest is an idempotency conflict; a new one past the tenant's `limits` is refused.
pub fn create(
    tx: &mut dyn Tx,
    request: &OperationCreateRequest,
    limits: &Limits,
) -> Result<Created> {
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
            return tell(
                Refusal::IdempotencyConflict,
                "the key was used with another request",
            );
        }
        return Ok(Created {
            view: stored.view,
            created: false,
        });
    }
    ruled(operation::check_create(request))?;
    if asked_by_tenant(request.kind) {
        check_open(tx, &request.tenant_id, limits.max_open_operations)?;
    }
    let plan = request.coordinator_plan.as_ref();
    if let Some(plan) = plan.and_then(|plan| plan.template_publish.as_ref()) {
        templates::check_publication(tx, &request.tenant_id, plan)?;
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
        deadline: Some(request.deadline),
        created_at: now,
        updated_at: now,
        template_write: None,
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
        artifacts::stage(tx, stage, limits.pushed)?;
    }
    Ok(Created {
        view: stored.view,
        created: true,
    })
}

/// `view` as a reader is answered it: a build that is complete names the last write of its name,
/// so nobody who hears of the end goes on from what they read of the name before it.
fn answered(tx: &mut dyn Tx, mut view: InternalOperationView) -> Result<InternalOperationView> {
    if let Some((owner, name)) = operation::version_made(&view)
        && let Some(mark) = templates::mark(tx, owner, name)?
    {
        view.template_write = Some(StoreTemplateWrite {
            owner: owner.to_owned(),
            name: name.to_owned(),
            mark: u64::try_from(mark).unwrap_or(0),
        });
    }
    Ok(view)
}

/// Reads one operation.
pub fn get(
    tx: &mut dyn Tx,
    operation_id: &agentrun_identity::Uuid,
) -> Result<InternalOperationView> {
    match load(tx, operation_id, Lock::None)? {
        Some(stored) => answered(tx, stored.view),
        None => refuse(Refusal::NotFound, format!("no operation {operation_id}")),
    }
}

/// The operations of `query` whose revision is above the one it names, in one read of their rows.
pub fn changed(tx: &mut dyn Tx, query: &OperationQuery) -> Result<OperationChanges> {
    let known: BTreeMap<agentrun_identity::Uuid, u64> = query
        .operations
        .iter()
        .map(|known| (known.operation_id, known.revision))
        .collect();
    let mut operations = Vec::new();
    if !known.is_empty() {
        let ids = known.keys().map(|id| Value::text(id.to_string())).collect();
        let rows =
            tx.select(&Select::from(Table::Operations).when(Cond::In("operation_id", ids)))?;
        for row in &rows {
            let view = stored_of(row)?.view;
            let held = known.get(&view.operation_id);
            if held.is_some_and(|held| view.revision > *held) {
                operations.push(answered(tx, view)?);
            }
        }
    }
    Ok(OperationChanges { operations })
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

/// Checks that what an operation was asked to make is there, whatever its coordinator says.
fn check_made(tx: &mut dyn Tx, view: &InternalOperationView) -> Result<()> {
    let Some(stage) = &view.artifact_stage else {
        return Ok(());
    };
    let made = artifacts::load(tx, &stage.artifact_id, Lock::Share, false)?;
    if made.is_some_and(|a| a.state == "ready") {
        return Ok(());
    }
    refuse(
        Refusal::LifecycleConflict,
        format!(
            "the operation's artifact {} is not ready",
            stage.artifact_id
        ),
    )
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
        return tell(Refusal::LifecycleConflict, "the operation has ended");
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
    ruled(operation::check_step(&stored.view, update))?;
    if update.status == OperationStatus::Completed
        && operation::needs_artifact(&stored.view, update)
    {
        check_made(tx, &stored.view)?;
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

/// The operation `id`, locked for the end that the same transaction gives it.
pub(super) fn lock(tx: &mut dyn Tx, id: &agentrun_identity::Uuid) -> Result<Stored> {
    match load(tx, id, Lock::Update)? {
        Some(stored) => Ok(stored),
        None => refuse(Refusal::NotFound, format!("no operation {id}")),
    }
}

/// Completes a toolkit's build for the coordinator that holds its lease, beside the write that
/// makes the toolkit ready.
pub(super) fn complete_build(
    tx: &mut dyn Tx,
    mut build: Stored,
    request: &ToolkitReadyRequest,
) -> Result<()> {
    if terminal(build.view.status) {
        return tell(Refusal::LifecycleConflict, "the operation has ended");
    }
    let holds = build.lease_holder.as_deref() == Some(request.holder.as_str())
        && i64::try_from(request.lease_fence) == Ok(build.lease_fence)
        && build.lease_until > tx.now_ms()?;
    if !holds {
        return refuse(
            Refusal::LifecycleConflict,
            "the caller does not hold the operation's lease",
        );
    }
    let v = &mut build.view;
    v.status = OperationStatus::Completed;
    v.phase = OperationPhase::Finalizing;
    v.artifact_progress = Some(ArtifactProgress {
        state: ArtifactProgressState::Ready,
        manifest_digest: Some(request.digest.clone()),
        ready_revision: None,
        error: None,
        sealed_at: None,
    });
    save_change(tx, &mut build)
}

/// Checks that the node which reports an operation's failure may end it: it holds the sandbox, or
/// it is the target the migration accepted. An operation that ended is answered as it ended
/// before anything is checked, so that a repeat is told the same. The anchor is locked before the
/// operation, as the commits lock them.
fn check_reporter(
    tx: &mut dyn Tx,
    operation_id: &agentrun_identity::Uuid,
    caller: &NodeInstanceKey,
) -> Result<Option<InternalOperationView>> {
    let Some(stored) = load(tx, operation_id, Lock::None)? else {
        return refuse(Refusal::NotFound, format!("no operation {operation_id}"));
    };
    let view = stored.view;
    if terminal(view.status) {
        return Ok(Some(view));
    }
    let target = view
        .coordinator_plan
        .as_ref()
        .and_then(|plan| plan.target_node.as_ref());
    let holds = match &view.sandbox_id {
        Some(sandbox) => anchors::holds(tx, sandbox, caller)?,
        None => false,
    };
    if holds || (target == Some(caller) && admitted(tx, caller)?) {
        return Ok(None);
    }
    tell(
        Refusal::Forbidden,
        "the node does not hold the operation's sandbox",
    )
}

/// Ends an operation nothing coordinates with the error it ended on.
pub fn fail(
    tx: &mut dyn Tx,
    operation_id: &agentrun_identity::Uuid,
    request: &OperationFailureRequest,
) -> Result<InternalOperationView> {
    if let Some(caller) = &request.caller
        && let Some(ended) = check_reporter(tx, operation_id, caller)?
    {
        return Ok(ended);
    }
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
    stored.view.phase = OperationPhase::Finalizing;
    stored.view.error = Some(request.error.clone());
    save_change(tx, &mut stored)?;
    Ok(stored.view)
}

/// The error a migration that did not move its sandbox ends on, for a reader that knows no
/// `reason`: another try may find room, a node or the store again, and one that the sandbox itself
/// refused meets the same.
fn migration_error(reason: Option<&str>, message: &str) -> InternalError {
    let (code, retryable) = match reason {
        Some("no_target" | "target_failed") => (InternalErrorCode::CapacityUnavailable, true),
        Some("store_unavailable" | "source_failed" | "stop_timeout" | "deadline") => {
            (InternalErrorCode::OwnerUnavailable, true)
        }
        Some("sandbox_ended") => (InternalErrorCode::Gone, false),
        _ => (InternalErrorCode::LifecycleConflict, false),
    };
    InternalError {
        code,
        message: message.to_owned(),
        public_detail: None,
        retryable,
        request_id: agentrun_identity::Uuid::default(),
    }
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
    if let Some(caller) = &request.caller
        && let Some(ended) = check_reporter(tx, operation_id, caller)?
    {
        return Ok(ended);
    }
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
    stored.view.phase = OperationPhase::Finalizing;
    stored.view.error = Some(migration_error(reason.as_deref(), &request.message));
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
        return tell(Refusal::LifecycleConflict, "the operation has ended");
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
            granted: false,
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
        granted: true,
        holder: request.holder.clone(),
        fence: u64::try_from(stored.lease_fence).unwrap_or(0),
        lease_until: stored.lease_until,
    })
}

/// The conditions of an open operation of each of `kinds`, or of any kind where it names none.
/// Each kind is its own read of the index by kind, so the operations of another kind cost nothing.
fn open_of(kinds: &[OperationKind]) -> Result<Vec<Vec<Cond>>> {
    let open = Cond::Eq("open", Value::Int(1));
    if kinds.is_empty() {
        return Ok(vec![vec![open]]);
    }
    let mut kinds = kinds
        .iter()
        .map(|kind| kind_text(*kind))
        .collect::<Result<Vec<_>>>()?;
    kinds.sort_unstable();
    kinds.dedup();
    Ok(kinds
        .into_iter()
        .map(|kind| vec![Cond::Eq("kind", Value::Text(kind)), open.clone()])
        .collect())
}

/// A page of the open operations of `kinds` (all kinds where it names none) written after the
/// stamp `after`, oldest last write first. A page never ends inside a stamp, and it names the
/// stamp the next one starts after, so operations nobody can finish hide no later one.
pub fn pending(
    tx: &mut dyn Tx,
    kinds: &[OperationKind],
    after: i64,
    limit: i64,
) -> Result<OperationEventBatch> {
    let horizon = tx.horizon()?.stamp;
    let scopes = open_of(kinds)?;
    let mut found: Vec<(i64, Option<Stored>)> = Vec::new();
    let of = |row: &Row| -> Result<(i64, Option<Stored>)> {
        let stored = readable("operation", row.text("operation_id")?, stored_of(row))?;
        Ok((row.int("stamp")?, stored))
    };
    for scope in &scopes {
        let mut select = Select::from(Table::Operations)
            .when(Cond::Gt("stamp", Value::Int(after)))
            .asc("stamp")
            .limit(limit + 1);
        select.filter.extend(scope.iter().cloned());
        for row in tx.select(&select)? {
            found.push(of(&row)?);
        }
    }
    found.sort_by_key(|(stamp, _)| *stamp);
    let mut next = None;
    if found.len() as i64 > limit {
        let last = usize::try_from(limit - 1)
            .ok()
            .and_then(|i| found.get(i))
            .map_or(after, |(stamp, _)| *stamp);
        found.retain(|(stamp, _)| *stamp < last);
        for scope in &scopes {
            let mut select =
                Select::from(Table::Operations).when(Cond::Eq("stamp", Value::Int(last)));
            select.filter.extend(scope.iter().cloned());
            for row in tx.select(&select)? {
                found.push(of(&row)?);
            }
        }
        next = Some(last);
    }
    let mut found: Vec<Stored> = found.into_iter().filter_map(|(_, stored)| stored).collect();
    found.sort_by_key(|stored| (stored.stamp, stored.view.operation_id));
    Ok(OperationEventBatch {
        current_revision: u64::try_from(horizon).unwrap_or(0),
        events: found
            .into_iter()
            .map(|stored| OperationEvent {
                global_revision: u64::try_from(stored.stamp.max(1)).unwrap_or(1),
                operation: stored.view,
            })
            .collect(),
        next,
    })
}

/// Where a page of expired operations goes on: after this deadline and operation.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ExpiredAfter {
    deadline: i64,
    operation_id: String,
}

impl ExpiredAfter {
    /// The cursor `text` spells: `<deadline>,<operation ID>`.
    pub fn parse(text: &str) -> Result<Self> {
        let parts = text.split_once(',').and_then(|(deadline, id)| {
            Some((
                deadline.parse::<i64>().ok()?,
                agentrun_identity::Uuid::parse(id).ok()?,
            ))
        });
        match parts {
            Some((deadline, id)) => Ok(ExpiredAfter {
                deadline,
                operation_id: id.to_string(),
            }),
            None => refuse(
                Refusal::InvalidRequest,
                format!("{text:?} is not a cursor of the expired operations"),
            ),
        }
    }

    fn text(&self) -> String {
        format!("{},{}", self.deadline, self.operation_id)
    }
}

/// A page of the open operations of `kinds` (all kinds where it names none) whose deadline is
/// before `before`, earliest deadline first. It reads the index by deadline, so no amount of live
/// work hides an operation whose time is over.
pub fn expired(
    tx: &mut dyn Tx,
    kinds: &[OperationKind],
    before: i64,
    after: Option<&ExpiredAfter>,
    limit: i64,
) -> Result<ExpiredOperationPage> {
    let kinds = if kinds.is_empty() { &KINDS[..] } else { kinds };
    let kinds = Cond::In(
        "kind",
        kinds
            .iter()
            .map(|kind| kind_text(*kind).map(Value::Text))
            .collect::<Result<Vec<_>>>()?,
    );
    let select = || {
        Select::from(Table::Operations)
            .when(Cond::Eq("open", Value::Int(1)))
            .when(Cond::Lt("deadline_at", Value::Int(before)))
            .when(kinds.clone())
            .asc("deadline_at")
            .asc("operation_id")
    };
    let mut rows = Vec::new();
    if let Some(after) = after {
        rows = tx.select(
            &select()
                .when(Cond::Eq("deadline_at", Value::Int(after.deadline)))
                .when(Cond::Gt("operation_id", Value::text(&after.operation_id)))
                .limit(limit + 1),
        )?;
    }
    let left = limit + 1 - rows.len() as i64;
    if left > 0 {
        let from = after.map_or(i64::MIN, |after| after.deadline);
        rows.extend(
            tx.select(
                &select()
                    .when(Cond::Gt("deadline_at", Value::Int(from)))
                    .limit(left),
            )?,
        );
    }
    let more = rows.len() as i64 > limit;
    rows.truncate(usize::try_from(limit).unwrap_or(0));
    let next = match rows.last() {
        Some(row) if more => Some(
            ExpiredAfter {
                deadline: row.int("deadline_at")?,
                operation_id: row.text("operation_id")?.to_owned(),
            }
            .text(),
        ),
        _ => None,
    };
    Ok(ExpiredOperationPage {
        operations: rows
            .iter()
            .map(|row| stored_of(row).map(|stored| stored.view))
            .collect::<Result<_>>()?,
        next,
    })
}

/// The operation a node's commit names, locked: the one it ends or moves on. A node names it, so
/// it is held to what the commit is about: another kind, sandbox or tenant is refused, or a node
/// could end any open operation of the cell. `None` where the operation is gone.
pub fn observed(
    tx: &mut dyn Tx,
    operation_id: &agentrun_identity::Uuid,
    kind: OperationKind,
    sandbox_id: &str,
    tenant: &str,
) -> Result<Option<Stored>> {
    let Some(stored) = load(tx, operation_id, Lock::Update)? else {
        return Ok(None);
    };
    let view = &stored.view;
    if view.kind != kind
        || view.sandbox_id.as_deref() != Some(sandbox_id)
        || view.tenant_id != tenant
    {
        return refuse(
            Refusal::InvalidRequest,
            "the commit names an operation that is not its own",
        );
    }
    Ok(Some(stored))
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
    stored.view.phase = OperationPhase::Finalizing;
    stored.view.error = Some(InternalError {
        code: InternalErrorCode::OperationSuperseded,
        message: message.to_owned(),
        public_detail: None,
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
    if status == OperationStatus::Failed {
        stored.view.error = Some(migration_error(reason, message));
    }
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
