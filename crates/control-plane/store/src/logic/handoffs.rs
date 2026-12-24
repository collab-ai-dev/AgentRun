//! Handoff recoveries: the row a handoff commit writes beside its archive and its Resume, and the
//! assignment, confirmation and exhaustion that settle it. The row changes only in a transaction
//! that changes its anchor.

use agentrun_internal_api::models::{
    AnchorWrite, ArchiveCommitRequest, HandoffAssignRequest, HandoffAttempt, HandoffConfirmRequest,
    HandoffExpiryMode, HandoffMode, HandoffOutcome, HandoffPlan, HandoffRecovery,
    HandoffRecoveryPage, InternalOperationView, NodeInstanceKey, OperationStatus, PeerHeld,
    SandboxAnchor, SandboxProgress,
};
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::{anchors, from_json, operations, tenancy, to_json};
use crate::anchor::{self, Command, Refused};
use crate::backend::{Cond, Lock, Row, Select, Tx, Value};
use crate::error::{Refusal, Result, refuse, tell};
use crate::schema::Table;

/// What a handoff recovery row holds.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Recovery {
    pub commit: ArchiveCommitRequest,
    pub plan: HandoffPlan,
    pub peers: PeerHeld,
    pub source: NodeInstanceKey,
    pub attempts: Vec<HandoffAttempt>,
    pub committed_at: i64,
    pub retry_until_ms: i64,
    pub source_ms: Option<u64>,
}

/// Whether a handoff recovery exists for the sandbox; the row is locked shared.
pub fn exists(tx: &mut dyn Tx, sandbox_id: &str) -> Result<bool> {
    Ok(tx
        .get(Table::Handoffs, &[Value::text(sandbox_id)], Lock::Share)?
        .is_some())
}

/// Whether a migration's handoff has committed.
pub fn committed(tx: &mut dyn Tx, view: &InternalOperationView) -> Result<bool> {
    if view.sandbox_progress == Some(SandboxProgress::ArchiveCommitted) {
        return Ok(true);
    }
    Ok(tx.count(
        Table::Handoffs,
        &[Cond::Eq(
            "operation_id",
            Value::text(view.operation_id.to_string()),
        )],
    )? > 0)
}

fn load(tx: &mut dyn Tx, sandbox_id: &str) -> Result<Option<(Recovery, Row)>> {
    match tx.get(Table::Handoffs, &[Value::text(sandbox_id)], Lock::Update)? {
        Some(row) => Ok(Some((from_json("handoff", row.text("body")?)?, row))),
        None => Ok(None),
    }
}

/// Inserts the recovery row a handoff commit writes.
pub fn insert(tx: &mut dyn Tx, sandbox_id: &str, recovery: &Recovery) -> Result<()> {
    let now = tx.now_ms()?;
    tx.insert(&Row::new(
        Table::Handoffs,
        vec![
            Value::text(sandbox_id),
            Value::text(recovery.plan.migration_id.to_string()),
            Value::Int(now),
            Value::text(to_json("handoff", recovery)?),
        ],
    )?)
}

fn save(tx: &mut dyn Tx, sandbox_id: &str, recovery: &Recovery) -> Result<()> {
    let now = tx.now_ms()?;
    tx.update(&Row::new(
        Table::Handoffs,
        vec![
            Value::text(sandbox_id),
            Value::text(recovery.plan.migration_id.to_string()),
            Value::Int(now),
            Value::text(to_json("handoff", recovery)?),
        ],
    )?)?;
    Ok(())
}

fn mode_of(plan: &HandoffPlan) -> HandoffExpiryMode {
    match plan.mode {
        HandoffMode::HandoffRunningMode(_) => HandoffExpiryMode::Running,
        HandoffMode::HandoffPausedMode(_) => HandoffExpiryMode::Paused,
    }
}

fn view_of(sandbox_id: &str, recovery: &Recovery, anchor: SandboxAnchor) -> HandoffRecovery {
    HandoffRecovery {
        sandbox_id: sandbox_id.to_owned(),
        migration_id: recovery.plan.migration_id,
        source: recovery.source.clone(),
        artifact_id: recovery.commit.artifact.artifact_id.clone(),
        manifest_digest: recovery.commit.artifact.manifest_digest.clone(),
        mode: mode_of(&recovery.plan),
        expires_at_ms: Some(recovery.commit.expires_at),
        expiry_action: None,
        retry_attempts: i32::try_from(recovery.plan.retry_attempts).unwrap_or(i32::MAX),
        retry_until_ms: recovery.retry_until_ms,
        attempts: recovery.attempts.clone(),
        restore_plan: recovery.plan.restore_plan.clone(),
        anchor,
        peers: recovery.peers.clone(),
    }
}

/// The handoffs whose recovery is unfinished, in sandbox ID order.
pub fn list(tx: &mut dyn Tx, after: Option<&str>, limit: i64) -> Result<HandoffRecoveryPage> {
    let mut select = Select::from(Table::Handoffs).asc("sandbox_id").limit(limit);
    if let Some(after) = after {
        select = select.when(Cond::Gt("sandbox_id", Value::text(after)));
    }
    let rows = tx.select(&select)?;
    let mut recoveries = Vec::with_capacity(rows.len());
    for row in &rows {
        let sandbox_id = row.text("sandbox_id")?.to_owned();
        let recovery: Recovery = from_json("handoff", row.text("body")?)?;
        let Some(anchor) = anchors::load(tx, &sandbox_id, Lock::None)? else {
            return crate::error::invariant("handoff", format!("{sandbox_id} has no anchor"));
        };
        recoveries.push(view_of(&sandbox_id, &recovery, anchor));
    }
    let next = if rows.len() as i64 >= limit {
        recoveries.last().map(|r| r.sandbox_id.clone())
    } else {
        None
    };
    Ok(HandoffRecoveryPage { recoveries, next })
}

/// One sandbox's unfinished recovery, with the anchor it was read with.
pub fn get(tx: &mut dyn Tx, sandbox_id: &str) -> Result<HandoffRecovery> {
    let Some(row) = tx.get(Table::Handoffs, &[Value::text(sandbox_id)], Lock::None)? else {
        return refuse(
            Refusal::NotFound,
            format!("no handoff recovery for {sandbox_id}"),
        );
    };
    let recovery: Recovery = from_json("handoff", row.text("body")?)?;
    let Some(anchor) = anchors::load(tx, sandbox_id, Lock::None)? else {
        return crate::error::invariant("handoff", format!("{sandbox_id} has no anchor"));
    };
    Ok(view_of(sandbox_id, &recovery, anchor))
}

fn refused(refused: Refused) -> Result<AnchorWrite> {
    match refused {
        Refused::Deleted => tell(Refusal::Gone, "the sandbox is deleted"),
        Refused::LeaseOver => refuse(Refusal::LifecycleConflict, "the lease has already passed"),
        Refused::Overflow => refuse(Refusal::LifecycleConflict, "the tenancy would overflow"),
        _ => refuse(
            Refusal::AnchorSuperseded,
            "the anchor is not the one the command expects",
        ),
    }
}

/// Gives an archived handoff its next target, consuming one attempt.
pub fn assign(
    tx: &mut dyn Tx,
    sandbox_id: &str,
    request: &HandoffAssignRequest,
) -> Result<AnchorWrite> {
    let current = anchors::load(tx, sandbox_id, Lock::Update)?;
    let Some((mut recovery, _)) = load(tx, sandbox_id)? else {
        return refuse(
            Refusal::NotFound,
            format!("no handoff recovery for {sandbox_id}"),
        );
    };
    let expect = tenancy(&request.expect_tenancy)?;
    let artifact_id = recovery.commit.artifact.artifact_id.clone();
    let command = Command::Resume(anchor::Resume {
        expect_artifact_id: artifact_id,
        expect_tenancy: expect,
        target: request.target.clone(),
        operation_id: request.operation_id,
        lease_until: request.lease_until,
        replica_of: None,
        via_handoff: true,
    });
    // An exact replay answers before the attempt bounds are read.
    if let Some(SandboxAnchor::ActiveAnchor(a)) = &current
        && a.owner == request.target
        && a.tenancy == (expect + 1).to_string()
        && a.pending
            .as_ref()
            .is_some_and(|p| p.operation_id == request.operation_id)
    {
        return Ok(AnchorWrite {
            anchor: SandboxAnchor::ActiveAnchor(a.clone()),
            replaced: None,
        });
    }
    let now = tx.now_ms()?;
    if now >= recovery.retry_until_ms {
        return refuse(
            Refusal::LifecycleConflict,
            "the handoff's retry window is spent",
        );
    }
    if recovery.attempts.len() as u64 >= u64::from(recovery.plan.retry_attempts) {
        return refuse(
            Refusal::LifecycleConflict,
            "the handoff's attempts are spent",
        );
    }
    match anchors::execute_on(
        tx,
        sandbox_id,
        current,
        &command,
        anchors::Caller::default(),
    )? {
        Ok(executed) => {
            let Some(anchor) = executed.anchor else {
                return crate::error::invariant("anchor", "a resume left no anchor");
            };
            if !executed.replay {
                recovery.attempts.push(HandoffAttempt {
                    owner: request.target.clone(),
                    tenancy: (expect + 1).to_string(),
                    operation_id: request.operation_id,
                    lease_until: request.lease_until,
                });
                save(tx, sandbox_id, &recovery)?;
            }
            Ok(AnchorWrite {
                anchor,
                replaced: executed.replaced,
            })
        }
        Err(r) => refused(r),
    }
}

fn adopted_outcome(request: &HandoffConfirmRequest) -> HandoffOutcome {
    match request.mode {
        agentrun_internal_api::models::HandoffAdoptedMode::Running => {
            HandoffOutcome::RunningOnTarget
        }
        agentrun_internal_api::models::HandoffAdoptedMode::Paused => HandoffOutcome::PausedOnTarget,
    }
}

/// Settles a handoff on the run its target proved: confirms the exact assignment, removes the
/// recovery, and completes the migration with where the sandbox is.
pub fn confirm(
    tx: &mut dyn Tx,
    sandbox_id: &str,
    request: &HandoffConfirmRequest,
) -> Result<AnchorWrite> {
    let current = anchors::load(tx, sandbox_id, Lock::Update)?;
    let owner_tenancy = tenancy(&request.tenancy)?;
    let Some((recovery, _)) = load(tx, sandbox_id)? else {
        // Settled already: an exact replay finds the confirmed anchor.
        if let Some(SandboxAnchor::ActiveAnchor(a)) = &current
            && a.owner == request.owner
            && a.tenancy == request.tenancy
            && a.pending.is_none()
        {
            return Ok(AnchorWrite {
                anchor: SandboxAnchor::ActiveAnchor(a.clone()),
                replaced: None,
            });
        }
        return refuse(
            Refusal::NotFound,
            format!("no handoff recovery for {sandbox_id}"),
        );
    };
    let command = Command::Confirm(anchor::Settle {
        owner: request.owner.clone(),
        tenancy: owner_tenancy,
        operation_id: request.operation_id,
        via_handoff: true,
    });
    match anchors::execute_on(
        tx,
        sandbox_id,
        current,
        &command,
        anchors::Caller::default(),
    )? {
        Ok(executed) => {
            let Some(anchor) = executed.anchor else {
                return crate::error::invariant("anchor", "a confirm left no anchor");
            };
            tx.delete(Table::Handoffs, &[Value::text(sandbox_id)])?;
            let stop = json!({
                "source_ms": recovery.source_ms,
                "after_commit_ms": request.after_commit_ms,
            });
            operations::end_migration(
                tx,
                &recovery.plan.migration_id,
                OperationStatus::Completed,
                None,
                adopted_outcome(request),
                "the sandbox moved",
                &[
                    ("stop", stop),
                    ("target_node_id", json!(request.owner.node_id)),
                    ("execution_id", json!(request.execution_id)),
                    ("activated_at_ms", json!(request.activated_at_ms)),
                ],
            )?;
            Ok(AnchorWrite {
                anchor,
                replaced: executed.replaced,
            })
        }
        Err(r) => refused(r),
    }
}

/// Ends a handoff whose attempts or window are spent, leaving its checkpoint archived.
pub fn exhaust(tx: &mut dyn Tx, sandbox_id: &str) -> Result<AnchorWrite> {
    let current = anchors::load(tx, sandbox_id, Lock::Update)?;
    let recovery = load(tx, sandbox_id)?;
    let anchor = match current {
        Some(a @ SandboxAnchor::ArchivedAnchor(_)) => a,
        Some(SandboxAnchor::DeletedAnchor(_)) => {
            return tell(Refusal::Gone, "the sandbox is deleted");
        }
        Some(SandboxAnchor::ActiveAnchor(_)) => {
            return refuse(
                Refusal::LifecycleConflict,
                "the handoff's current attempt is not settled",
            );
        }
        None => return refuse(Refusal::NotFound, format!("no anchor for {sandbox_id}")),
    };
    let Some((recovery, _)) = recovery else {
        return Ok(AnchorWrite {
            anchor,
            replaced: None,
        });
    };
    tx.delete(Table::Handoffs, &[Value::text(sandbox_id)])?;
    operations::end_migration(
        tx,
        &recovery.plan.migration_id,
        OperationStatus::Failed,
        Some("target_failed"),
        HandoffOutcome::Archived,
        "the handoff's attempts or window are spent; the checkpoint stays archived",
        &[],
    )?;
    Ok(AnchorWrite {
        anchor,
        replaced: None,
    })
}

/// Removes the recovery of a deleted sandbox and ends its migration with where the sandbox is.
pub fn end_on_delete(tx: &mut dyn Tx, sandbox_id: &str) -> Result<()> {
    let Some((recovery, _)) = load(tx, sandbox_id)? else {
        return Ok(());
    };
    tx.delete(Table::Handoffs, &[Value::text(sandbox_id)])?;
    operations::end_migration(
        tx,
        &recovery.plan.migration_id,
        OperationStatus::Failed,
        Some("sandbox_ended"),
        HandoffOutcome::Ended,
        "the sandbox was deleted",
        &[],
    )
}
