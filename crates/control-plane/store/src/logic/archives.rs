//! Node-driven commits: the archive commit and its abandon, object index batches, the handoff
//! commit, and the replica commit and release. Each runs in one transaction and is replayable by
//! its key: an archive commit by its artifact, an abandon by its attempt, a handoff commit by its
//! migration and attempt, a replica commit by its recovery checkpoint's artifact.

use agentrun_identity::{ArtifactId, OperationId, SandboxId};
use agentrun_internal_api::models::{
    ArchiveAbandonOutcome, ArchiveCommitOutcome, ArchiveCommitRequest, HandoffAttempt,
    InternalOperationView, NodeInstanceKey, OperationKind, OperationStatus, RecoveryBinding,
    ReplicaCommitOutcome, ReplicaReleaseOutcome, SandboxAnchor, SandboxProgress,
    StoreArchiveAbandon, StoreArchiveCommit, StoreArtifactIndex, StoreHandoffCommit,
    StoreReplicaCommit, StoreReplicaRelease,
};

use super::{
    anchors, artifacts, handoffs, instance_text, network, operations, sandbox_parts, tenancy,
};
use crate::anchor::{self, Command, Decision, Refused};
use crate::backend::{Cond, Lock, Row, Select, Tx, Value};
use crate::error::{Refusal, Result, refuse};
use crate::schema::Table;

/// The clock allowance past an attempt's deadline before its row may go.
pub const CLOCK_ALLOWANCE_MS: i64 = 600_000;
/// How far ahead an attempt's `commit_not_after` may lie.
pub const COMMIT_HORIZON_MS: i64 = 86_400_000 + CLOCK_ALLOWANCE_MS;
/// How long an index batch row waits for its commit.
pub const BATCH_TTL_MS: i64 = 86_400_000;
/// Rows of each kind one commit or abandon collects at most.
pub const COLLECT_MAX: i64 = 256;

const COMMITTED: &str = "committed";
const ABANDONED: &str = "abandoned";

fn binding_artifact(
    sandbox_id: &str,
    tenancy: i64,
    pause: agentrun_identity::Uuid,
) -> Result<String> {
    let sandbox = match SandboxId::parse(sandbox_id) {
        Ok(s) => s,
        Err(e) => return refuse(Refusal::InvalidRequest, format!("sandbox ID: {e}")),
    };
    let op = OperationId::from_uuid(pause);
    Ok(ArtifactId::archive(sandbox, u64::try_from(tenancy).unwrap_or(0), op).to_string())
}

fn binding_of(
    sandbox_id: &str,
    tenancy: i64,
    operation_id: agentrun_identity::Uuid,
) -> RecoveryBinding {
    RecoveryBinding {
        sandbox_id: sandbox_id.to_owned(),
        tenancy: tenancy.to_string(),
        operation_id,
    }
}

/// An attempt row, if the attempt is settled.
struct Attempt {
    sandbox_id: String,
    artifact_id: String,
    tenancy: i64,
    commit_not_after: i64,
    node_id: String,
    outcome: String,
}

fn load_attempt(tx: &mut dyn Tx, attempt_id: &agentrun_identity::Uuid) -> Result<Option<Attempt>> {
    let Some(row) = tx.get(
        Table::ArchiveAttempts,
        &[Value::text(attempt_id.to_string())],
        Lock::Update,
    )?
    else {
        return Ok(None);
    };
    Ok(Some(Attempt {
        sandbox_id: row.text("sandbox_id")?.to_owned(),
        artifact_id: row.text("artifact_id")?.to_owned(),
        tenancy: row.int("tenancy")?,
        commit_not_after: row.int("commit_not_after")?,
        node_id: row.text("node_id")?.to_owned(),
        outcome: row.text("outcome")?.to_owned(),
    }))
}

#[allow(clippy::too_many_arguments)]
fn settle_attempt(
    tx: &mut dyn Tx,
    attempt_id: &agentrun_identity::Uuid,
    sandbox_id: &str,
    artifact_id: &str,
    tenancy: i64,
    commit_not_after: i64,
    node_id: &str,
    outcome: &str,
) -> Result<()> {
    tx.insert(&Row::new(
        Table::ArchiveAttempts,
        vec![
            Value::text(attempt_id.to_string()),
            Value::text(sandbox_id),
            Value::text(artifact_id),
            Value::Int(tenancy),
            Value::Int(commit_not_after),
            Value::text(node_id),
            Value::text(outcome),
        ],
    )?)
}

/// Checks a settled attempt against a repeat: another node is forbidden; another sandbox,
/// artifact, tenancy or deadline is a conflict.
fn check_repeat(
    attempt: &Attempt,
    node_id: &str,
    sandbox_id: &str,
    artifact_id: &str,
    tenancy: i64,
    commit_not_after: i64,
) -> Result<()> {
    if attempt.node_id != node_id {
        return refuse(
            Refusal::Forbidden,
            "the attempt was settled for another node",
        );
    }
    if attempt.sandbox_id != sandbox_id
        || attempt.artifact_id != artifact_id
        || attempt.tenancy != tenancy
        || attempt.commit_not_after != commit_not_after
    {
        return refuse(
            Refusal::LifecycleConflict,
            "the attempt names another sandbox, artifact, tenancy or deadline",
        );
    }
    Ok(())
}

/// Collects at most 256 attempts past their deadline and allowance, and 256 index batch rows
/// indexed over a day ago, skipping rows another transaction holds.
fn collect(tx: &mut dyn Tx) -> Result<()> {
    let now = tx.now_ms()?;
    let attempts = tx.select(
        &Select::from(Table::ArchiveAttempts)
            .when(Cond::Lt(
                "commit_not_after",
                Value::Int(now.saturating_sub(CLOCK_ALLOWANCE_MS)),
            ))
            .limit(COLLECT_MAX)
            .lock(Lock::UpdateSkipLocked),
    )?;
    for row in attempts {
        tx.delete(Table::ArchiveAttempts, &row.key())?;
    }
    let batches = tx.select(
        &Select::from(Table::ArchiveObjects)
            .when(Cond::Lt(
                "indexed_at",
                Value::Int(now.saturating_sub(BATCH_TTL_MS)),
            ))
            .limit(COLLECT_MAX)
            .lock(Lock::UpdateSkipLocked),
    )?;
    for row in batches {
        tx.delete(Table::ArchiveObjects, &row.key())?;
    }
    Ok(())
}

/// Reads an artifact's index batch into a list and deletes the batch.
fn take_batch(tx: &mut dyn Tx, artifact_id: &str) -> Result<Vec<String>> {
    let rows = tx.select(
        &Select::from(Table::ArchiveObjects)
            .when(Cond::Eq("artifact_id", Value::text(artifact_id)))
            .asc("object_digest"),
    )?;
    let objects = rows
        .iter()
        .map(|r| r.text("object_digest").map(str::to_owned))
        .collect::<Result<Vec<_>>>()?;
    tx.delete_where(
        Table::ArchiveObjects,
        &[Cond::Eq("artifact_id", Value::text(artifact_id))],
    )?;
    Ok(objects)
}

/// The replay a commit's key finds before anything is judged.
enum Replayed {
    Answer(ArchiveCommitOutcome),
    Fresh,
}

fn replay_by_key(
    tx: &mut dyn Tx,
    caller_node: &str,
    commit: &ArchiveCommitRequest,
    tenancy: i64,
) -> Result<Replayed> {
    let artifact_id = &commit.artifact.artifact_id;
    if let Some(attempt) = load_attempt(tx, &commit.archive_attempt_id)? {
        check_repeat(
            &attempt,
            caller_node,
            &commit.sandbox_id,
            artifact_id,
            tenancy,
            commit.commit_not_after,
        )?;
        if attempt.outcome == COMMITTED {
            return Ok(Replayed::Answer(ArchiveCommitOutcome::Committed));
        }
        if let Some(op) = &commit.operation_id {
            operations::supersede(
                tx,
                op,
                "the archive attempt was abandoned before its commit",
            )?;
        }
        return Ok(Replayed::Answer(ArchiveCommitOutcome::Abandoned));
    }
    if let Some(existing) = artifacts::load(tx, artifact_id, Lock::Update, false)? {
        let bound = existing.record.recovery.as_ref().is_some_and(|b| {
            b.sandbox_id == commit.sandbox_id
                && b.tenancy == tenancy.to_string()
                && b.operation_id == commit.artifact.pause_operation_id
        });
        if bound {
            return Ok(Replayed::Answer(ArchiveCommitOutcome::Committed));
        }
        return refuse(
            Refusal::LifecycleConflict,
            format!("artifact {artifact_id} is bound to another recovery"),
        );
    }
    Ok(Replayed::Fresh)
}

fn check_commit(commit: &ArchiveCommitRequest, tenant: &str) -> Result<i64> {
    let t = tenancy(&commit.tenancy)?;
    let expected = binding_artifact(&commit.sandbox_id, t, commit.artifact.pause_operation_id)?;
    if expected != commit.artifact.artifact_id {
        return refuse(
            Refusal::InvalidRequest,
            format!(
                "artifact {} is not the recovery checkpoint of the sandbox, tenancy and operation ({expected})",
                commit.artifact.artifact_id
            ),
        );
    }
    if !commit
        .artifact
        .artifact_id
        .starts_with(&format!("art1-{tenant}-"))
    {
        return refuse(
            Refusal::InvalidRequest,
            "the artifact is not the sandbox tenant's",
        );
    }
    Ok(t)
}

fn store_policy(tx: &mut dyn Tx, tenant: &str, commit: &ArchiveCommitRequest) -> Result<()> {
    if let Some(document) = &commit.network_policy_content {
        network::retain_content(tx, tenant, document)?;
    }
    Ok(())
}

fn archive_command(
    caller: &agentrun_internal_api::models::NodeInstanceKey,
    commit: &ArchiveCommitRequest,
    t: i64,
) -> Command {
    Command::Archive(anchor::Archive {
        caller: caller.clone(),
        tenancy: t,
        artifact_id: commit.artifact.artifact_id.clone(),
        manifest_digest: commit.artifact.manifest_digest.clone(),
        resume_mode: commit.resume_mode,
        restore_spec: commit.restore_spec.clone(),
        expires_at: commit.expires_at,
    })
}

fn archive_refusal(refused: Refused) -> ArchiveCommitOutcome {
    match refused {
        Refused::Deleted => ArchiveCommitOutcome::Deleted,
        _ => ArchiveCommitOutcome::Superseded,
    }
}

/// Applies one node's archive commit: the artifact ready with its recovery binding and its
/// objects, the anchor `Archived`, and the operation completed, in one transaction.
pub fn commit(tx: &mut dyn Tx, request: &StoreArchiveCommit) -> Result<ArchiveCommitOutcome> {
    let commit = &request.commit;
    let caller = &request.caller;
    let (tenant, _) = sandbox_parts(&commit.sandbox_id)?;
    let t = check_commit(commit, &tenant)?;
    // The anchor; then the operation it ends; then the artifact it binds.
    let current = anchors::load(tx, &commit.sandbox_id, Lock::Update)?;
    if let Some(op) = &commit.operation_id
        && operations::observed(tx, op, OperationKind::Pause, &commit.sandbox_id, &tenant)?
            .is_none()
    {
        // The operation ended long ago and was dropped; the sandbox's data comes first.
        tracing::warn!(operation_id = %op, sandbox_id = %commit.sandbox_id, "an archive commit names an operation that is gone");
    }
    if let Replayed::Answer(outcome) = replay_by_key(tx, &caller.node_id, commit, t)? {
        return Ok(outcome);
    }
    let now = tx.now_ms()?;
    if commit.commit_not_after < now {
        return Ok(ArchiveCommitOutcome::Expired);
    }
    if commit.commit_not_after > now + COMMIT_HORIZON_MS {
        return refuse(
            Refusal::InvalidRequest,
            "commit_not_after lies more than a day and the clock allowance ahead",
        );
    }
    let command = archive_command(caller, commit, t);
    let decided = match anchors::decide(
        tx,
        &commit.sandbox_id,
        current.as_ref(),
        &command,
        anchors::Caller { node: Some(caller) },
    )? {
        Ok(d) => d,
        Err(refused) => return Ok(archive_refusal(refused)),
    };
    let batch = take_batch(tx, &commit.artifact.artifact_id)?;
    artifacts::commit_checkpoint(
        tx,
        &commit.artifact,
        &tenant,
        binding_of(&commit.sandbox_id, t, commit.artifact.pause_operation_id),
        caller,
        None,
        batch,
    )?;
    anchors::commit(tx, &commit.sandbox_id, current, decided, &command)?;
    settle_attempt(
        tx,
        &commit.archive_attempt_id,
        &commit.sandbox_id,
        &commit.artifact.artifact_id,
        t,
        commit.commit_not_after,
        &caller.node_id,
        COMMITTED,
    )?;
    if let Some(op) = &commit.operation_id {
        operations::complete_archive(tx, op)?;
    }
    store_policy(tx, &tenant, commit)?;
    collect(tx)?;
    Ok(ArchiveCommitOutcome::Committed)
}

/// Settles one archive attempt, exclusive with its commit. An abandon writes no artifact: where
/// the attempt's artifact exists with a matching binding it settles the attempt `committed`.
pub fn abandon(tx: &mut dyn Tx, request: &StoreArchiveAbandon) -> Result<ArchiveAbandonOutcome> {
    let a = &request.abandon;
    let node = &request.caller.node_id;
    let t = tenancy(&a.tenancy)?;
    sandbox_parts(&a.sandbox_id)?;
    anchors::load(tx, &a.sandbox_id, Lock::Update)?;
    if let Some(attempt) = load_attempt(tx, &a.archive_attempt_id)? {
        check_repeat(
            &attempt,
            node,
            &a.sandbox_id,
            &a.artifact_id,
            t,
            a.commit_not_after,
        )?;
        return Ok(if attempt.outcome == COMMITTED {
            ArchiveAbandonOutcome::Committed
        } else {
            ArchiveAbandonOutcome::Abandoned
        });
    }
    let outcome = match artifacts::load(tx, &a.artifact_id, Lock::Update, false)? {
        Some(existing) => {
            let bound = existing
                .record
                .recovery
                .as_ref()
                .is_some_and(|b| b.sandbox_id == a.sandbox_id && b.tenancy == t.to_string());
            if !bound {
                return refuse(
                    Refusal::LifecycleConflict,
                    format!("artifact {} is bound to another recovery", a.artifact_id),
                );
            }
            ArchiveAbandonOutcome::Committed
        }
        None => ArchiveAbandonOutcome::Abandoned,
    };
    settle_attempt(
        tx,
        &a.archive_attempt_id,
        &a.sandbox_id,
        &a.artifact_id,
        t,
        a.commit_not_after,
        node,
        match outcome {
            ArchiveAbandonOutcome::Committed => COMMITTED,
            ArchiveAbandonOutcome::Abandoned => ABANDONED,
        },
    )?;
    collect(tx)?;
    Ok(outcome)
}

/// Records a batch of an uncommitted archive's objects. Nothing is written where the artifact is
/// already bound to this sandbox; a duplicate is skipped, so a node resends its batches freely.
pub fn index(tx: &mut dyn Tx, artifact_id: &str, request: &StoreArtifactIndex) -> Result<()> {
    let sandbox_id = &request.index.sandbox_id;
    let (tenant, _) = sandbox_parts(sandbox_id)?;
    if !artifact_id.starts_with(&format!("art1-{tenant}-")) {
        return refuse(
            Refusal::InvalidRequest,
            "the artifact is not the sandbox tenant's",
        );
    }
    if let Some(existing) = artifacts::load(tx, artifact_id, Lock::Share, false)? {
        let bound = existing
            .record
            .recovery
            .as_ref()
            .is_some_and(|b| &b.sandbox_id == sandbox_id);
        if bound {
            return Ok(());
        }
        return refuse(
            Refusal::LifecycleConflict,
            format!("artifact {artifact_id} is bound to another sandbox"),
        );
    }
    let now = tx.now_ms()?;
    for digest in &request.index.object_digests {
        let key = [Value::text(artifact_id), Value::text(digest)];
        if let Some(row) = tx.get(Table::ArchiveObjects, &key, Lock::Update)? {
            if row.text("sandbox_id")? != sandbox_id {
                return refuse(
                    Refusal::LifecycleConflict,
                    format!("artifact {artifact_id} is indexed for another sandbox"),
                );
            }
            continue;
        }
        tx.insert(&Row::new(
            Table::ArchiveObjects,
            vec![
                key[0].clone(),
                key[1].clone(),
                Value::text(sandbox_id),
                Value::text(&request.caller.node_id),
                Value::Int(now),
            ],
        )?)?;
    }
    Ok(())
}

/// Checks a handoff's plan against the migration it carries out, and its bounds against each
/// other: the source node sends the plan, and it may move the sandbox only where the migration
/// says.
fn check_handoff(request: &StoreHandoffCommit, migration: &InternalOperationView) -> Result<()> {
    let refused = |reason: &str| refuse(Refusal::InvalidRequest, reason);
    let plan = &request.request.handoff;
    if request.request.commit.operation_id.is_some() {
        return refused("a handoff's operation is its migration, not its commit's");
    }
    let accepted = migration
        .coordinator_plan
        .as_ref()
        .and_then(|plan| plan.target_node.as_ref());
    if accepted != Some(&plan.target) {
        return refused("the handoff's target is not the one the migration accepted");
    }
    if plan.retry_window_secs <= plan.restore_lease_secs {
        return refused("the retry window ends before the first restore's lease");
    }
    let known = |holder: &NodeInstanceKey| *holder == request.caller || *holder == plan.target;
    if !request.request.peers.holders.iter().all(known) {
        return refused("a holder of the closure is neither the source nor the target");
    }
    Ok(())
}

/// Applies one node's handoff commit: the archive and the assignment of the target in one
/// transaction (the anchor `Active` at the next tenancy with the restore pending), a handoff
/// recovery row, and the artifact held by its peers with no durable location. The migration
/// stays open.
pub fn handoff(tx: &mut dyn Tx, request: &StoreHandoffCommit) -> Result<ArchiveCommitOutcome> {
    let commit = &request.request.commit;
    let plan = &request.request.handoff;
    let caller = &request.caller;
    let (tenant, _) = sandbox_parts(&commit.sandbox_id)?;
    let t = check_commit(commit, &tenant)?;
    let current = anchors::load(tx, &commit.sandbox_id, Lock::Update)?;
    let migration = operations::observed(
        tx,
        &plan.migration_id,
        OperationKind::Migrate,
        &commit.sandbox_id,
        &tenant,
    )?;
    if let Some(migration) = &migration {
        check_handoff(request, &migration.view)?;
    }
    if let Replayed::Answer(outcome) = replay_by_key(tx, &caller.node_id, commit, t)? {
        return Ok(outcome);
    }
    let Some(migration) = migration else {
        return Ok(ArchiveCommitOutcome::Superseded);
    };
    if operations::terminal(migration.view.status) {
        return Ok(ArchiveCommitOutcome::Superseded);
    }
    let now = tx.now_ms()?;
    if commit.commit_not_after < now {
        return Ok(ArchiveCommitOutcome::Expired);
    }
    if commit.commit_not_after > now + COMMIT_HORIZON_MS {
        return refuse(
            Refusal::InvalidRequest,
            "commit_not_after lies more than a day and the clock allowance ahead",
        );
    }
    let archive = archive_command(caller, commit, t);
    let decided = match anchors::decide(
        tx,
        &commit.sandbox_id,
        current.as_ref(),
        &archive,
        anchors::Caller { node: Some(caller) },
    )? {
        Ok(d) => d,
        Err(refused) => return Ok(archive_refusal(refused)),
    };
    let archived = match &decided.decision {
        Decision::Write(Some(a)) => a.clone(),
        _ => return Ok(ArchiveCommitOutcome::Superseded),
    };
    let lease_until = now.saturating_add(i64::from(plan.restore_lease_secs) * 1000);
    let resume = Command::Resume(anchor::Resume {
        expect_artifact_id: commit.artifact.artifact_id.clone(),
        expect_tenancy: t,
        target: plan.target.clone(),
        operation_id: plan.restore_operation_id,
        lease_until,
        replica_of: None,
        via_handoff: true,
    });
    let assigned = match anchor::apply(Some(&archived), &resume, &decided.context) {
        Ok(Decision::Write(Some(a))) => a,
        Ok(_) | Err(_) => return Ok(ArchiveCommitOutcome::Superseded),
    };
    let batch = take_batch(tx, &commit.artifact.artifact_id)?;
    artifacts::commit_checkpoint(
        tx,
        &commit.artifact,
        &tenant,
        binding_of(&commit.sandbox_id, t, commit.artifact.pause_operation_id),
        caller,
        Some(request.request.peers.clone()),
        batch,
    )?;
    anchors::write(
        tx,
        &commit.sandbox_id,
        &tenant,
        current.as_ref(),
        Some(&assigned),
    )?;
    let next_tenancy = match &assigned {
        SandboxAnchor::ActiveAnchor(a) => a.tenancy.clone(),
        _ => (t + 1).to_string(),
    };
    handoffs::insert(
        tx,
        &commit.sandbox_id,
        &handoffs::Recovery {
            commit: commit.clone(),
            plan: plan.clone(),
            peers: request.request.peers.clone(),
            source: caller.clone(),
            attempts: vec![HandoffAttempt {
                owner: plan.target.clone(),
                tenancy: next_tenancy,
                operation_id: plan.restore_operation_id,
                lease_until,
            }],
            committed_at: now,
            retry_until_ms: now.saturating_add(i64::from(plan.retry_window_secs) * 1000),
            source_ms: request.request.source_ms,
        },
    )?;
    settle_attempt(
        tx,
        &commit.archive_attempt_id,
        &commit.sandbox_id,
        &commit.artifact.artifact_id,
        t,
        commit.commit_not_after,
        &caller.node_id,
        COMMITTED,
    )?;
    if let Some(mut stored) = operations::load(tx, &plan.migration_id, Lock::Update)? {
        stored.view.sandbox_progress = Some(SandboxProgress::ArchiveCommitted);
        if stored.view.status == OperationStatus::Accepted {
            stored.view.status = OperationStatus::Running;
        }
        operations::save_change(tx, &mut stored)?;
    }
    store_policy(tx, &tenant, commit)?;
    collect(tx)?;
    Ok(ArchiveCommitOutcome::Committed)
}

/// Applies the owner's replica commit: the anchor holds the round's replica. A commit whose
/// artifact the store already holds as this sandbox's recovery checkpoint answers `committed`
/// whatever the anchor is now.
pub fn replica_commit(
    tx: &mut dyn Tx,
    request: &StoreReplicaCommit,
) -> Result<ReplicaCommitOutcome> {
    let commit = &request.commit;
    let caller = &request.caller;
    let (tenant, _) = sandbox_parts(&commit.sandbox_id)?;
    let t = tenancy(&commit.tenancy)?;
    let round = i64::try_from(commit.round).unwrap_or(i64::MAX);
    let sandbox = match SandboxId::parse(&commit.sandbox_id) {
        Ok(s) => s,
        Err(e) => return refuse(Refusal::InvalidRequest, format!("sandbox ID: {e}")),
    };
    let round_op = OperationId::replica_round(sandbox, u64::try_from(t).unwrap_or(0), commit.round);
    let round_uuid = round_op.uuid();
    if commit.artifact.pause_operation_id != round_uuid {
        return refuse(
            Refusal::InvalidRequest,
            "the replica's operation is not the round's",
        );
    }
    let expected = binding_artifact(&commit.sandbox_id, t, round_uuid)?;
    if expected != commit.artifact.artifact_id {
        return refuse(
            Refusal::InvalidRequest,
            "the replica's artifact is not the round's recovery checkpoint",
        );
    }
    let current = anchors::load(tx, &commit.sandbox_id, Lock::Update)?;
    if let Some(existing) = artifacts::load(tx, &commit.artifact.artifact_id, Lock::Update, false)?
    {
        let bound = existing
            .record
            .recovery
            .as_ref()
            .is_some_and(|b| b.sandbox_id == commit.sandbox_id && b.operation_id == round_uuid);
        if bound {
            return Ok(ReplicaCommitOutcome::Committed);
        }
        return refuse(
            Refusal::LifecycleConflict,
            "the replica's artifact is bound to another recovery",
        );
    }
    let command = Command::Replicate(anchor::Replicate {
        caller: caller.clone(),
        tenancy: t,
        round,
        artifact_id: commit.artifact.artifact_id.clone(),
        manifest_digest: commit.artifact.manifest_digest.clone(),
        resume_mode: commit.resume_mode,
        restore_spec: commit.restore_spec.clone(),
        expires_at: commit.expires_at,
    });
    let decided = match anchors::decide(
        tx,
        &commit.sandbox_id,
        current.as_ref(),
        &command,
        anchors::Caller { node: Some(caller) },
    )? {
        Ok(d) => d,
        Err(Refused::Stale) => return Ok(ReplicaCommitOutcome::Stale),
        Err(Refused::Pending) => return Ok(ReplicaCommitOutcome::Pending),
        Err(Refused::Deleted) => return Ok(ReplicaCommitOutcome::Deleted),
        Err(_) => return Ok(ReplicaCommitOutcome::Superseded),
    };
    if decided.decision == Decision::Replay {
        return Ok(ReplicaCommitOutcome::Committed);
    }
    artifacts::commit_checkpoint(
        tx,
        &commit.artifact,
        &tenant,
        binding_of(&commit.sandbox_id, t, round_uuid),
        caller,
        None,
        Vec::new(),
    )?;
    anchors::commit(tx, &commit.sandbox_id, current, decided, &command)?;
    if let Some(document) = &commit.network_policy_content {
        network::retain_content(tx, &tenant, document)?;
    }
    Ok(ReplicaCommitOutcome::Committed)
}

/// Applies the owner's release of its replica, for a run it ended on its own.
pub fn replica_release(
    tx: &mut dyn Tx,
    request: &StoreReplicaRelease,
) -> Result<ReplicaReleaseOutcome> {
    let r = &request.release;
    sandbox_parts(&r.sandbox_id)?;
    let command = Command::Release(anchor::Release {
        caller: request.caller.clone(),
        tenancy: tenancy(&r.tenancy)?,
    });
    match anchors::execute(
        tx,
        &r.sandbox_id,
        &command,
        anchors::Caller {
            node: Some(&request.caller),
        },
    )? {
        Ok(_) => Ok(ReplicaReleaseOutcome::Released),
        Err(_) => Ok(ReplicaReleaseOutcome::Superseded),
    }
}

/// The text of a node incarnation, for logs.
pub fn incarnation(node: &agentrun_internal_api::models::NodeInstanceKey) -> String {
    format!("{}/{}", node.node_id, instance_text(&node.instance_uid))
}
