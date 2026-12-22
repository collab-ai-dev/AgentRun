//! The evacuation sweep: for each running evacuation, with the node's complete and fresh roster
//! and its drain progress:
//!
//! 1. A row whose incarnation is not the node's admitted one ends `cancelled`.
//! 2. With no complete, fresh look at the node, nothing starts; a row past its deadline ends
//!    `incomplete`.
//! 3. A node that shows open admission has nothing started.
//! 4. A draining node that holds nothing but idle warm stock and reports its drain empty ends the
//!    row `completed`, unless a peer handoff sourced there is unfinished.
//! 5. Each sandbox has one rule by state: running or paused is moved; pausing or archiving is in
//!    flight; another operation waits; quarantined is a failure with no call; idle stock stays.
//! 6. A sandbox's last migration is read before it is asked again; a final reason (unmovable,
//!    ended, aborted, deadline) is not tried again, another after 60 s.
//! 7. At most 16 migrations of the node are in flight; the rest start in ID order, each request's
//!    idempotency key naming the incarnation, the sandbox and the 60 s window.

use std::collections::{BTreeMap, BTreeSet};

use agentrun_identity::{InstanceId, OperationId, SandboxId};
use agentrun_internal_api::models::{
    Evacuation, EvacuationFailure, EvacuationProgress, EvacuationState, MigrationReason,
    MigrationRequest, NodeSandboxLifecycle, OperationStatus,
};

use crate::api::MigratorApi;
use crate::context::{Context, Ports};
use crate::error::Result;
use crate::facts::{Drain, FactView, NodeIdentity, NodeView, RosterSandbox, RosterState};
use crate::master::call;
use crate::registry::Registry;
use crate::store::StoreApi;
use crate::tenure::Held;

/// Migrations of one node in flight at most.
pub const MAX_IN_FLIGHT: usize = 16;

/// How long a sandbox whose migration failed for a reason that is not final waits.
pub const RETRY_MS: i64 = 60_000;

/// Failures a row keeps; the rest are counted.
pub const MAX_FAILURES: usize = 1024;

/// Evacuations one page reads.
pub const PAGE: u32 = 256;

/// The rule of a sandbox by its state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    /// Running or paused: moved.
    Move,
    /// Pausing or archiving: in flight.
    InFlight,
    /// Another operation: waits.
    Wait,
    /// Quarantined: a failure with no call.
    Unmovable,
    /// Idle warm stock: stays.
    Stays,
}

/// The rule of a roster state.
pub fn rule(state: RosterState) -> Rule {
    match state {
        RosterState::Running | RosterState::Paused => Rule::Move,
        RosterState::Pausing | RosterState::Archiving => Rule::InFlight,
        RosterState::Quarantined => Rule::Unmovable,
        RosterState::Warm => Rule::Stays,
        _ => Rule::Wait,
    }
}

/// Whether a migration's failure is final.
pub fn final_reason(reason: MigrationReason) -> bool {
    matches!(
        reason,
        MigrationReason::Unmovable
            | MigrationReason::SandboxEnded
            | MigrationReason::Aborted
            | MigrationReason::Deadline
    )
}

fn lifecycle(state: RosterState) -> NodeSandboxLifecycle {
    match state {
        RosterState::Running => NodeSandboxLifecycle::Running,
        RosterState::Paused => NodeSandboxLifecycle::PausedLocalReady,
        RosterState::Pausing => NodeSandboxLifecycle::Pausing,
        RosterState::Archiving => NodeSandboxLifecycle::Archiving,
        RosterState::Quarantined => NodeSandboxLifecycle::Quarantined,
        RosterState::Warm => NodeSandboxLifecycle::Warm,
        RosterState::Snapshotting => NodeSandboxLifecycle::Snapshotting,
        RosterState::Resuming | RosterState::Restoring => NodeSandboxLifecycle::Resuming,
        RosterState::Forking => NodeSandboxLifecycle::Forking,
        RosterState::RollingBack => NodeSandboxLifecycle::RollingBack,
        RosterState::Killing => NodeSandboxLifecycle::Killing,
        RosterState::Creating | RosterState::Other(_) => NodeSandboxLifecycle::Creating,
    }
}

/// What the sweep does with one row.
#[derive(Clone, Debug, PartialEq)]
pub enum Decision {
    /// Nothing changes.
    Nothing,
    /// The row ends.
    End(EvacuationState),
    /// The row stays running: start these migrations and record this progress.
    Observe {
        start: Vec<String>,
        remaining: u64,
        failures: Vec<EvacuationFailure>,
        admission_open_since: Option<i64>,
    },
}

/// What the sweep knows of one node's migrations.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Migrations {
    /// Sandboxes whose migration is running.
    pub in_flight: BTreeSet<String>,
    /// Sandboxes that failed for good.
    pub final_failed: BTreeSet<String>,
    /// Sandboxes that failed for another reason less than 60 s ago.
    pub cooling: BTreeSet<String>,
}

impl Migrations {
    /// What a row's recorded failures say at `now_ms`.
    pub fn of_row(row: &Evacuation, now_ms: i64) -> Self {
        let mut m = Migrations::default();
        for f in &row.failures {
            if final_reason(f.reason) {
                m.final_failed.insert(f.sandbox_id.clone());
            } else if now_ms.saturating_sub(f.at) < RETRY_MS {
                m.cooling.insert(f.sandbox_id.clone());
            }
        }
        m
    }
}

/// Decides one row.
pub fn decide(
    row: &Evacuation,
    admitted: Option<agentrun_identity::Uuid>,
    view: Option<&NodeView>,
    migrations: &Migrations,
    peer_handoff_unfinished: bool,
    now_ms: i64,
) -> Decision {
    if admitted != Some(row.instance_uid) {
        return Decision::End(EvacuationState::Cancelled);
    }
    let roster = view.and_then(|v| v.fresh_roster(now_ms).map(|r| (v.drain, r)));
    let Some((drain, roster)) = roster else {
        return if now_ms >= row.deadline_at {
            Decision::End(EvacuationState::Incomplete)
        } else {
            Decision::Nothing
        };
    };
    if now_ms >= row.deadline_at {
        return Decision::End(EvacuationState::Incomplete);
    }
    let placed: Vec<&RosterSandbox> = roster
        .iter()
        .filter(|s| rule(s.state) != Rule::Stays)
        .collect();
    if placed.is_empty() && drain == Drain::Empty && !peer_handoff_unfinished {
        return Decision::End(EvacuationState::Completed);
    }
    if drain == Drain::Open {
        return Decision::Observe {
            start: Vec::new(),
            remaining: placed.len() as u64,
            failures: Vec::new(),
            admission_open_since: row.admission_open_since.or(Some(now_ms)),
        };
    }
    let recorded: BTreeSet<&str> = row.failures.iter().map(|f| f.sandbox_id.as_str()).collect();
    let mut failures = Vec::new();
    let mut candidates = Vec::new();
    let mut open = 0usize;
    for s in &placed {
        match rule(s.state) {
            Rule::Unmovable => {
                if !recorded.contains(s.sandbox_id.as_str()) {
                    failures.push(EvacuationFailure {
                        sandbox_id: s.sandbox_id.clone(),
                        state: lifecycle(s.state),
                        reason: MigrationReason::Unmovable,
                        migration_id: None,
                        outcome: None,
                        at: now_ms,
                    });
                }
            }
            Rule::Move if migrations.final_failed.contains(&s.sandbox_id) => {}
            Rule::Move if migrations.in_flight.contains(&s.sandbox_id) => open += 1,
            Rule::Move if migrations.cooling.contains(&s.sandbox_id) => open += 1,
            Rule::Move => {
                candidates.push(s.sandbox_id.clone());
                open += 1;
            }
            Rule::InFlight | Rule::Wait => open += 1,
            Rule::Stays => {}
        }
    }
    if open == 0 && !placed.is_empty() {
        // Every sandbox left failed for good.
        return Decision::End(EvacuationState::Incomplete);
    }
    candidates.sort();
    let room = MAX_IN_FLIGHT.saturating_sub(migrations.in_flight.len());
    candidates.truncate(room);
    Decision::Observe {
        start: candidates,
        remaining: placed.len() as u64,
        failures,
        admission_open_since: None,
    }
}

/// The sandboxes a complete, fresh look at the node shows left to leave it; none with no such
/// look.
fn left(view: Option<&NodeView>, now_ms: i64) -> Option<u64> {
    let roster = view?.fresh_roster(now_ms)?;
    let left = roster
        .iter()
        .filter(|s| rule(s.state) != Rule::Stays)
        .count();
    Some(left as u64)
}

/// The migrations this process started for each evacuating incarnation.
#[derive(Debug, Default)]
pub struct EvacuationMemory {
    started: BTreeMap<(agentrun_identity::Uuid, String), agentrun_identity::Uuid>,
}

/// One step; answers the migrations started.
pub async fn run<P: Ports>(
    ctx: &Context<P>,
    migrator: &P::Migrator,
    registry: &Registry,
    memory: &mut EvacuationMemory,
    held: Held,
) -> Result<usize> {
    let page = ctx
        .store
        .evacuations(None, PAGE)
        .await
        .map_err(call("read evacuations"))?;
    let views = ctx.facts.views();
    let handoffs = ctx
        .store
        .handoffs(None, PAGE)
        .await
        .map_err(call("read handoffs"))?;
    let mut started_total = 0;
    for row in page
        .evacuations
        .iter()
        .filter(|r| r.state == EvacuationState::Running)
    {
        if !ctx.tenure.holds_fence(held.fence) {
            break;
        }
        let now = ctx.now_ms();
        let node = NodeIdentity {
            node_id: row.node_id.clone(),
            instance_uid: row.instance_uid,
        };
        let view = views.iter().find(|v| v.node == node);
        let admitted = registry
            .newest_admitted(&row.node_id)
            .map(|r| r.instance.instance_uid);
        let mut migrations = Migrations::of_row(row, now);
        let mut failures: Vec<EvacuationFailure> = Vec::new();
        // A sandbox's last migration is read before it is asked again.
        let mine: Vec<(String, agentrun_identity::Uuid)> = memory
            .started
            .iter()
            .filter(|((instance, _), _)| *instance == row.instance_uid)
            .map(|((_, s), m)| (s.clone(), *m))
            .collect();
        for (sandbox_id, migration_id) in mine {
            match migrator.migration(migration_id).await {
                Ok(m) if m.status == OperationStatus::Failed => {
                    memory
                        .started
                        .remove(&(row.instance_uid, sandbox_id.clone()));
                    let reason = m
                        .error
                        .as_ref()
                        .map_or(MigrationReason::TargetFailed, |e| e.reason);
                    if final_reason(reason) {
                        migrations.final_failed.insert(sandbox_id.clone());
                    } else {
                        migrations.cooling.insert(sandbox_id.clone());
                    }
                    failures.push(EvacuationFailure {
                        sandbox_id,
                        state: NodeSandboxLifecycle::Running,
                        reason,
                        migration_id: Some(migration_id),
                        outcome: m.outcome,
                        at: now,
                    });
                }
                Ok(m) if m.status == OperationStatus::Completed => {
                    memory.started.remove(&(row.instance_uid, sandbox_id));
                }
                Ok(_) | Err(_) => {
                    migrations.in_flight.insert(sandbox_id);
                }
            }
        }
        let peer_handoff = handoffs
            .recoveries
            .iter()
            .any(|h| h.source.node_id == row.node_id && h.source.instance_uid == row.instance_uid);
        let decision = decide(row, admitted, view, &migrations, peer_handoff, now);
        tracing::debug!(
            node = %row.node_id,
            ?decision,
            seen = view.is_some(),
            fresh = view.and_then(|v| v.fresh_roster(now)).is_some(),
            drain = ?view.map(|v| v.drain),
            "an evacuation's round"
        );
        let (state, start, remaining, observed, admission_open_since) = match decision {
            Decision::Nothing if failures.is_empty() => continue,
            Decision::Nothing => (
                EvacuationState::Running,
                Vec::new(),
                row.remaining,
                row.observed_at,
                row.admission_open_since,
            ),
            // The row ends with what the look that ended it saw left.
            Decision::End(state) => (
                state,
                Vec::new(),
                left(view, now).or(row.remaining),
                Some(now),
                row.admission_open_since,
            ),
            Decision::Observe {
                start,
                remaining,
                failures: found,
                admission_open_since,
            } => {
                failures.extend(found);
                (
                    EvacuationState::Running,
                    start,
                    Some(remaining),
                    Some(now),
                    admission_open_since.or(row.admission_open_since),
                )
            }
        };
        let mut started = 0u64;
        for sandbox_id in start {
            let Ok(parsed) = SandboxId::parse(&sandbox_id) else {
                continue;
            };
            let now_secs = u64::try_from(now / 1000).unwrap_or(0);
            let key = OperationId::evacuation_key(
                InstanceId::from_uuid(row.instance_uid),
                parsed,
                now_secs,
            );
            let request = MigrationRequest {
                sandbox_id: sandbox_id.clone(),
                target_node_id: None,
                source_node_id: Some(row.node_id.clone()),
                on_timeout: None,
            };
            match migrator.migrate(&request, &key).await {
                Ok(view) => {
                    memory
                        .started
                        .insert((row.instance_uid, sandbox_id), view.migration_id);
                    started += 1;
                    ctx.metrics.evacuation_starts_total.inc();
                }
                Err(error) => {
                    tracing::debug!(sandbox_id, error = %error, "a migration did not start")
                }
            }
        }
        started_total += started;
        let mut all = row.failures.clone();
        let mut dropped = row.failures_dropped;
        for f in failures {
            if all.len() < MAX_FAILURES {
                all.push(f);
            } else {
                dropped += 1;
            }
        }
        let progress = EvacuationProgress {
            instance_uid: row.instance_uid,
            state,
            started: row.started.saturating_add(started),
            remaining,
            observed_at: observed,
            failures: all,
            failures_dropped: dropped,
            admission_open_since,
        };
        if let Err(error) = ctx.store.evacuation_progress(&row.node_id, &progress).await {
            tracing::debug!(node = %row.node_id, error = %error, "an evacuation's progress was not recorded");
        }
        if state != EvacuationState::Running {
            memory
                .started
                .retain(|(instance, _), _| *instance != row.instance_uid);
        }
    }
    Ok(usize::try_from(started_total).unwrap_or(usize::MAX))
}

#[cfg(test)]
#[path = "evacuation.test.rs"]
mod tests;
