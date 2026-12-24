//! Node-driven commits: the archive commit and its abandon, the handoff commit, and the replica
//! commit and release. Each runs in one transaction and is replayable by its key: an archive
//! commit by its artifact, an abandon by its attempt, a handoff commit by its migration and
//! attempt, a replica commit by its recovery checkpoint's artifact.

use agentrun_identity::{ArtifactId, OperationId, SandboxId};
use agentrun_internal_api::models::{
    ArchiveAbandonOutcome, ArchiveCommitOutcome, ArchiveCommitRequest, HandoffAttempt,
    HandoffOutcome, InternalOperationView, MigrationFailureRequest, MigrationReason,
    NetworkPolicyDocument, NodeInstanceKey, OperationKind, OperationStatus, RecoveryBinding,
    ReplicaCommitOutcome, ReplicaReleaseOutcome, SandboxAnchor, SandboxProgress,
    SandboxRestoreSpec, StoreArchiveAbandon, StoreArchiveCommit, StoreHandoffAnswer,
    StoreHandoffCommit, StoreReplicaCommit, StoreReplicaRelease,
};

use super::{
    anchors, artifacts, handoffs, instance_text, network, operations, sandbox_parts, tenancy,
};
use crate::anchor::{self, Command, Decision, Refused};
use crate::backend::{Cond, Lock, Row, Select, Tx, Value};
use crate::error::{Refusal, Result, refuse, tell};
use crate::schema::Table;

/// The clock allowance past an attempt's deadline before its row may go.
pub const CLOCK_ALLOWANCE_MS: i64 = 600_000;
/// How far ahead an attempt's `commit_not_after` may lie.
pub const COMMIT_HORIZON_MS: i64 = 86_400_000 + CLOCK_ALLOWANCE_MS;
/// Attempts one commit or abandon collects at most.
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
    // Whoever sends the default value would give all its pauses one checkpoint.
    if pause == agentrun_identity::Uuid::from_bytes([0; 16]) {
        return refuse(
            Refusal::InvalidRequest,
            "the pause operation is the nil UUID",
        );
    }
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
        return tell(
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

/// Collects at most 256 attempts past their deadline and allowance, skipping rows another
/// transaction holds.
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
    Ok(())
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
        if bound
            && existing.record.manifest_digest.as_deref()
                != Some(commit.artifact.manifest_digest.as_str())
        {
            return refuse(
                Refusal::LifecycleConflict,
                format!("artifact {artifact_id} was committed with another manifest"),
            );
        }
        if bound {
            // Another attempt committed it: this one is settled the same, and so is what it ends.
            settle_attempt(
                tx,
                &commit.archive_attempt_id,
                &commit.sandbox_id,
                artifact_id,
                tenancy,
                commit.commit_not_after,
                caller_node,
                COMMITTED,
            )?;
            if let Some(op) = &commit.operation_id {
                operations::complete_archive(tx, op)?;
            }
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

/// Keeps the inline network policy a checkpoint's run is bound to: a resume elsewhere binds it by
/// its digest alone. A commit whose policy nobody holds is refused, and the sandbox stays where it
/// is, since what was committed could not run again.
fn hold_policy(
    tx: &mut dyn Tx,
    tenant: &str,
    spec: &SandboxRestoreSpec,
    document: Option<&NetworkPolicyDocument>,
) -> Result<()> {
    let named = spec.effective_network.policy.inline_digest.as_deref();
    match (named, document) {
        (None, None) => Ok(()),
        (Some(named), None) if network::holds(tx, tenant, named)? => Ok(()),
        (Some(named), None) => refuse(
            Refusal::InvalidRequest,
            format!("policy_content_missing: nobody holds the inline network policy {named}"),
        ),
        (named, Some(document)) => {
            let held = network::retain_content(tx, tenant, document)?;
            if named == Some(held.as_str()) {
                return Ok(());
            }
            refuse(
                Refusal::InvalidRequest,
                format!("the network policy sent is {held}, not the one the sandbox runs under"),
            )
        }
    }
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

/// Answers a commit that is refused for good, and ends the operation it was to complete: its node
/// gives the attempt up, and nobody else would tell who asked for it.
fn refused_for_good(
    tx: &mut dyn Tx,
    commit: &ArchiveCommitRequest,
    outcome: ArchiveCommitOutcome,
) -> Result<ArchiveCommitOutcome> {
    let why = match outcome {
        ArchiveCommitOutcome::Expired => "the archive was committed too late",
        ArchiveCommitOutcome::Deleted => "the sandbox was deleted before its archive's commit",
        _ => "the sandbox had moved on before its archive's commit",
    };
    if let Some(op) = &commit.operation_id {
        operations::supersede(tx, op, why)?;
    }
    Ok(outcome)
}

/// Answers a handoff that is refused for good, and ends its migration where the anchor says how: an
/// evacuation counts the move as in flight until then.
fn moved_for_good(
    tx: &mut dyn Tx,
    migration: &agentrun_identity::Uuid,
    anchor: Option<&SandboxAnchor>,
    outcome: ArchiveCommitOutcome,
) -> Result<ArchiveCommitOutcome> {
    let (reason, at, message) = match (outcome, anchor) {
        (ArchiveCommitOutcome::Deleted, _) => (
            MigrationReason::SandboxEnded,
            HandoffOutcome::Ended,
            "the sandbox was deleted before it moved",
        ),
        (ArchiveCommitOutcome::Superseded, Some(SandboxAnchor::ArchivedAnchor(_))) => (
            MigrationReason::Aborted,
            HandoffOutcome::Archived,
            "the sandbox was archived before it moved",
        ),
        _ => return Ok(outcome),
    };
    let failure = MigrationFailureRequest {
        caller: None,
        reason,
        outcome: Some(at),
        message: message.to_owned(),
    };
    operations::fail_migration(tx, migration, &failure)?;
    Ok(outcome)
}

/// Applies one node's archive commit: the artifact ready with its recovery binding and its
/// objects, the anchor `Archived`, and the operation completed, in one transaction.
pub fn commit(tx: &mut dyn Tx, request: &StoreArchiveCommit) -> Result<ArchiveCommitOutcome> {
    let commit = &request.commit;
    let caller = &request.caller;
    let (tenant, _) = sandbox_parts(&commit.sandbox_id)?;
    let t = check_commit(commit, &tenant)?;
    let names = artifacts::ask_names(
        tx,
        &commit.artifact.manifest,
        commit.artifact.copies.as_deref(),
        &tenant,
    )?;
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
        return refused_for_good(tx, commit, ArchiveCommitOutcome::Expired);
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
        Err(refused) => return refused_for_good(tx, commit, archive_refusal(refused)),
    };
    artifacts::commit_checkpoint(
        tx,
        &commit.artifact,
        names,
        &tenant,
        binding_of(&commit.sandbox_id, t, commit.artifact.pause_operation_id),
        caller,
        None,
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
    let document = commit.network_policy_content.as_ref();
    hold_policy(tx, &tenant, &commit.restore_spec, document)?;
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
    if a.commit_not_after > tx.now_ms()? + COMMIT_HORIZON_MS {
        return refuse(
            Refusal::InvalidRequest,
            "commit_not_after lies more than a day and the clock allowance ahead",
        );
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
    if plan.target.node_id == request.caller.node_id {
        return refused("a sandbox is not handed off to the node that runs it");
    }
    if plan.retry_window_secs <= plan.restore_lease_secs {
        return refused("the retry window ends before the first restore's lease");
    }
    let known = |holder: &NodeInstanceKey| *holder == request.caller || *holder == plan.target;
    if !request.request.peers.holders.iter().all(known) {
        return refused("a holder of the closure is neither the source nor the target");
    }
    // The source alone is certain to hold it, and a later candidate reads it from there.
    if !request.request.peers.holders.contains(&request.caller) {
        return refused("the source is no holder of the closure it commits");
    }
    Ok(())
}

/// Applies one node's handoff commit: the archive and the assignment of the target in one
/// transaction (the anchor `Active` at the next tenancy with the restore pending), a handoff
/// recovery row, and the artifact held by its peers with no durable location. The migration
/// stays open.
pub fn handoff(tx: &mut dyn Tx, request: &StoreHandoffCommit) -> Result<StoreHandoffAnswer> {
    let commit = &request.request.commit;
    let plan = &request.request.handoff;
    let caller = &request.caller;
    let (tenant, _) = sandbox_parts(&commit.sandbox_id)?;
    let t = check_commit(commit, &tenant)?;
    let names = artifacts::ask_names(
        tx,
        &commit.artifact.manifest,
        commit.artifact.copies.as_deref(),
        &tenant,
    )?;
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
    let only = |outcome| Ok(StoreHandoffAnswer::new(outcome));
    if let Replayed::Answer(outcome) = replay_by_key(tx, &caller.node_id, commit, t)? {
        return only(outcome);
    }
    let Some(migration) = migration else {
        return only(ArchiveCommitOutcome::Superseded);
    };
    if operations::terminal(migration.view.status) {
        return only(ArchiveCommitOutcome::Superseded);
    }
    let now = tx.now_ms()?;
    if commit.commit_not_after < now {
        return only(ArchiveCommitOutcome::Expired);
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
        Err(refused) => {
            let outcome = archive_refusal(refused);
            let current = current.as_ref();
            return only(moved_for_good(tx, &plan.migration_id, current, outcome)?);
        }
    };
    let archived = match &decided.decision {
        Decision::Write(Some(a)) => a.clone(),
        _ => return only(ArchiveCommitOutcome::Superseded),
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
        Ok(_) | Err(_) => return only(ArchiveCommitOutcome::Superseded),
    };
    artifacts::commit_checkpoint(
        tx,
        &commit.artifact,
        names,
        &tenant,
        binding_of(&commit.sandbox_id, t, commit.artifact.pause_operation_id),
        caller,
        Some(request.request.peers.clone()),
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
    let recovery = handoffs::Recovery {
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
    };
    handoffs::insert(tx, &commit.sandbox_id, &recovery)?;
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
    let document = commit.network_policy_content.as_ref();
    hold_policy(tx, &tenant, &commit.restore_spec, document)?;
    collect(tx)?;
    Ok(StoreHandoffAnswer {
        outcome: ArchiveCommitOutcome::Committed,
        recovery: Some(handoffs::view_of(&commit.sandbox_id, &recovery, assigned)),
    })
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
    let names = artifacts::ask_names(
        tx,
        &commit.artifact.manifest,
        commit.artifact.copies.as_deref(),
        &tenant,
    )?;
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
        names,
        &tenant,
        binding_of(&commit.sandbox_id, t, round_uuid),
        caller,
        None,
    )?;
    anchors::commit(tx, &commit.sandbox_id, current, decided, &command)?;
    let document = commit.network_policy_content.as_ref();
    hold_policy(tx, &tenant, &commit.restore_spec, document)?;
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
