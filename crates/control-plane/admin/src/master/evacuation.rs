//! The evacuation sweep: for each running evacuation, with the node's complete and fresh roster
//! and its drain progress:
//!
//! 1. A row whose incarnation is not the node's admitted one ends `cancelled`.
//! 2. A draining node that holds nothing but idle warm stock and reports its drain empty ends the
//!    row `completed`, also at its deadline, unless an unfinished handoff left there: the node is
//!    then the one that serves its checkpoint. Handoffs that were not all read count as one.
//! 3. A row past its deadline ends `incomplete`, and names each sandbox that is left.
//! 4. With no complete, fresh look at the node, or with its open migrations unread, nothing starts.
//! 5. A node that shows open admission has nothing started, and the row says since when.
//! 6. Each sandbox has one rule by state: running or paused is moved; pausing or archiving is in
//!    flight; another operation waits; quarantined is a failure with no call; idle stock stays.
//! 7. A move that failed is not asked for again where its reason is final, and else after a
//!    pause that doubles from 60 s to 600 s. The row keeps the last reason of each sandbox.
//! 8. At most 16 sandboxes of the node are on their way; the rest start in ID order, each request's
//!    idempotency key naming the incarnation, the sandbox and the 60 s window.
//!
//! What is on its way is read from the store's open migrations and the node's roster, not from
//! what this process started: the next holder of the tenure goes on where this one stopped.

use std::collections::{BTreeMap, BTreeSet};

use agentrun_identity::{InstanceId, OperationId, SandboxId, Uuid};
use agentrun_internal_api::models::{
    Evacuation, EvacuationFailure, EvacuationProgress, EvacuationState, HandoffOnTimeout,
    InternalErrorCode, MigrationReason, MigrationRequest, NodeSandboxLifecycle, OperationKind,
    OperationStatus,
};

use crate::api::MigratorApi;
use crate::context::{Context, Ports};
use crate::error::Result;
use crate::facts::{Drain, FactView, NodeView, RosterSandbox, RosterState};
use crate::join::join_chunked;
use crate::master::{call, handoffs};
use crate::registry::Registry;
use crate::store::StoreApi;
use crate::tenure::Held;

/// Migrations of one node in flight at most.
pub const MAX_IN_FLIGHT: usize = 16;

/// How long a sandbox whose migration failed for a reason that is not final waits, the first time
/// and at most.
pub const RETRY_MS: (i64, i64) = (60_000, 600_000);

/// How often the row of an evacuation that does not change is written, as a sign of life.
pub const SIGN_OF_LIFE_MS: i64 = 30_000;

/// Failures a row keeps; the rest are counted.
pub const MAX_FAILURES: usize = 1024;

/// The rows or operations one page reads.
pub const PAGE: u32 = 256;

/// The nodes evacuated at the same time.
const NODES_AT_ONCE: usize = 8;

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

/// Whether a migration that failed for `reason` fails again, where one that runs out of time does
/// what `on_timeout` says. A guest that writes faster than it is copied does so the next time too.
pub fn final_reason(reason: MigrationReason, on_timeout: HandoffOnTimeout) -> bool {
    match reason {
        MigrationReason::Unmovable
        | MigrationReason::SandboxEnded
        | MigrationReason::Aborted
        | MigrationReason::Deadline => true,
        MigrationReason::NotConverging => on_timeout == HandoffOnTimeout::Abort,
        _ => false,
    }
}

/// What a migration of `row` does when its rounds do not converge. A node is emptied for a reason,
/// so its busiest guests are stopped a little longer rather than left behind.
fn on_timeout(row: &Evacuation) -> HandoffOnTimeout {
    row.on_timeout.unwrap_or(HandoffOnTimeout::ForceComplete)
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
    /// The row ends, with a failure for each sandbox that is left.
    End(EvacuationState, Vec<EvacuationFailure>),
    /// The row stays running: start these migrations and record this progress.
    Observe {
        start: Vec<String>,
        remaining: u64,
        failures: Vec<EvacuationFailure>,
        admission_open_since: Option<i64>,
    },
}

/// What the sweep knows of the moves of one node's sandboxes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Moves {
    /// The sandboxes with an open migration.
    pub in_flight: BTreeSet<String>,
    /// Sandboxes that failed for good.
    pub final_failed: BTreeSet<String>,
    /// Sandboxes that failed for another reason, and wait.
    pub cooling: BTreeSet<String>,
    /// Whether every open migration of the node is in `in_flight`.
    pub is_complete: bool,
    /// Whether a handoff from the node is unfinished, or may be.
    pub handoff_open: bool,
}

/// What the sweep decides on.
#[derive(Clone, Copy, Debug)]
pub struct Look<'a> {
    pub row: &'a Evacuation,
    /// The node's admitted incarnation.
    pub admitted: Option<Uuid>,
    pub view: Option<&'a NodeView>,
    pub moves: &'a Moves,
    pub now_ms: i64,
}

/// Decides one row.
pub fn decide(look: Look<'_>) -> Decision {
    let Look {
        row, moves, now_ms, ..
    } = look;
    if look.admitted != Some(row.instance_uid) {
        return Decision::End(EvacuationState::Cancelled, Vec::new());
    }
    let is_over = now_ms >= row.deadline_at;
    let seen = look
        .view
        .and_then(|view| view.fresh_roster(now_ms).map(|roster| (view.drain, roster)));
    let Some((drain, roster)) = seen else {
        return if is_over {
            Decision::End(EvacuationState::Incomplete, Vec::new())
        } else {
            Decision::Nothing
        };
    };
    let placed: Vec<&RosterSandbox> = roster
        .iter()
        .filter(|s| rule(s.state) != Rule::Stays)
        .collect();
    if placed.is_empty() && drain == Drain::Empty && !moves.handoff_open {
        return Decision::End(EvacuationState::Completed, Vec::new());
    }
    let recorded: BTreeSet<&str> = row.failures.iter().map(|f| f.sandbox_id.as_str()).collect();
    let failure = |s: &RosterSandbox, reason| EvacuationFailure {
        sandbox_id: s.sandbox_id.clone(),
        state: lifecycle(s.state),
        reason,
        migration_id: None,
        outcome: None,
        at: now_ms,
    };
    let unmovable = placed
        .iter()
        .filter(|s| rule(s.state) == Rule::Unmovable && !recorded.contains(s.sandbox_id.as_str()))
        .map(|s| failure(s, MigrationReason::Unmovable));
    let mut failures: Vec<EvacuationFailure> = unmovable.collect();
    if is_over {
        // One that failed is named already, with a better reason than the time.
        let unnamed = placed.iter().filter(|s| {
            rule(s.state) != Rule::Unmovable
                && !recorded.contains(s.sandbox_id.as_str())
                && !moves.final_failed.contains(&s.sandbox_id)
                && !moves.cooling.contains(&s.sandbox_id)
        });
        failures.extend(unnamed.map(|s| failure(s, MigrationReason::Deadline)));
        return Decision::End(EvacuationState::Incomplete, failures);
    }
    let observed = |start, failures, admission_open_since| Decision::Observe {
        start,
        remaining: placed.len() as u64,
        failures,
        admission_open_since,
    };
    if drain == Drain::Open {
        let since = row.admission_open_since.or(Some(now_ms));
        return observed(Vec::new(), failures, since);
    }
    let left = placed.iter().filter(|s| match rule(s.state) {
        Rule::Unmovable => false,
        Rule::Move => !moves.final_failed.contains(&s.sandbox_id),
        Rule::InFlight | Rule::Wait => true,
        Rule::Stays => false,
    });
    let left: Vec<&RosterSandbox> = left.copied().collect();
    if left.is_empty() && !placed.is_empty() {
        // Every sandbox left failed for good.
        return Decision::End(EvacuationState::Incomplete, failures);
    }
    if !moves.is_complete {
        return observed(Vec::new(), failures, None);
    }
    let is_moving = |s: &RosterSandbox| {
        rule(s.state) == Rule::InFlight || moves.in_flight.contains(&s.sandbox_id)
    };
    let mut start: Vec<String> = left
        .iter()
        .filter(|s| {
            rule(s.state) == Rule::Move && !is_moving(s) && !moves.cooling.contains(&s.sandbox_id)
        })
        .map(|s| s.sandbox_id.clone())
        .collect();
    start.sort();
    // One whose source is empty already is still on its way: it counts though the roster lost it.
    let pausing = placed
        .iter()
        .filter(|s| is_moving(s) && !moves.in_flight.contains(&s.sandbox_id));
    start.truncate(MAX_IN_FLIGHT.saturating_sub(moves.in_flight.len() + pausing.count()));
    observed(start, failures, None)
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

/// The open migrations of one incarnation, by sandbox.
type Open = BTreeMap<String, Uuid>;

/// What this process remembers of an evacuating incarnation. A new holder of the tenure begins
/// without it, and misses only what ended while nobody looked.
#[derive(Debug, Default)]
struct Remembered {
    /// Its migrations that were open at the last look.
    open: Open,
    /// How often each sandbox failed in a row.
    tries: BTreeMap<String, u32>,
    /// When its row was last written.
    written_at: i64,
}

/// What this process remembers of each evacuating incarnation.
#[derive(Debug, Default)]
pub struct EvacuationMemory(BTreeMap<Uuid, Remembered>);

/// How long a sandbox waits after its `tries`th failure in a row.
fn pause_ms(tries: u32) -> i64 {
    let doubled = RETRY_MS
        .0
        .saturating_mul(1 << tries.saturating_sub(1).min(8));
    doubled.min(RETRY_MS.1)
}

impl Remembered {
    /// What the row's failures say, by `now_ms`, of the sandboxes with no open migration.
    fn judge(&self, row: &Evacuation, now_ms: i64) -> Moves {
        let mut moves = Moves::default();
        for f in &row.failures {
            let tries = self.tries.get(&f.sandbox_id).copied().unwrap_or(1);
            if final_reason(f.reason, on_timeout(row)) {
                moves.final_failed.insert(f.sandbox_id.clone());
            } else if now_ms.saturating_sub(f.at) < pause_ms(tries) {
                moves.cooling.insert(f.sandbox_id.clone());
            }
        }
        moves
    }
}

/// The failures of `row` with those that are `new`: one for each sandbox, the last of them. Past
/// the bound they are counted.
fn with_failures(row: &Evacuation, new: Vec<EvacuationFailure>) -> (Vec<EvacuationFailure>, u64) {
    let mut all = row.failures.clone();
    let mut dropped = row.failures_dropped;
    for failure in new {
        match all.iter().position(|f| f.sandbox_id == failure.sandbox_id) {
            Some(known) => all[known] = failure,
            None if all.len() < MAX_FAILURES => all.push(failure),
            None => dropped += 1,
        }
    }
    (all, dropped)
}

/// The open migrations of the cell by the incarnation they leave. `None` where they were not all
/// read.
async fn open_migrations<P: Ports>(ctx: &Context<P>) -> Option<BTreeMap<Uuid, Open>> {
    let mut open: BTreeMap<Uuid, Open> = BTreeMap::new();
    let mut after = 0;
    loop {
        let page = ctx
            .store
            .pending_operations(&[OperationKind::Migrate], after, PAGE)
            .await;
        let page = match page {
            Ok(page) => page,
            Err(error) => {
                tracing::debug!(%error, "the open migrations were not read");
                return None;
            }
        };
        for event in page.events {
            let operation = event.operation;
            let source = operation.coordinator_plan.and_then(|plan| plan.source_node);
            if let (Some(source), Some(sandbox)) = (source, operation.sandbox_id) {
                open.entry(source.instance_uid)
                    .or_default()
                    .insert(sandbox, operation.operation_id);
            }
        }
        match page.next {
            Some(next) => after = next,
            None => return Some(open),
        }
    }
}

/// The incarnations that an unfinished handoff left. `None` where they were not all read.
async fn handoff_sources<P: Ports>(ctx: &Context<P>) -> Option<BTreeSet<Uuid>> {
    let unfinished = handoffs::unfinished(ctx).await?;
    Some(unfinished.iter().map(|h| h.source.instance_uid).collect())
}

/// One step; answers the migrations started.
pub async fn run<P: Ports>(
    ctx: &Context<P>,
    migrator: &P::Migrator,
    registry: &Registry,
    memory: &mut EvacuationMemory,
    held: Held,
) -> Result<usize> {
    let mut rows: Vec<Evacuation> = Vec::new();
    let mut after: Option<String> = None;
    loop {
        let page = ctx
            .store
            .evacuations(after.as_deref(), PAGE)
            .await
            .map_err(call("read evacuations"))?;
        rows.extend(page.evacuations);
        after = page.next;
        if after.is_none() {
            break;
        }
    }
    rows.retain(|row| row.state == EvacuationState::Running);
    (memory.0).retain(|instance, _| rows.iter().any(|row| row.instance_uid == *instance));
    if rows.is_empty() {
        return Ok(0);
    }
    let sources = handoff_sources(ctx).await;
    let open = open_migrations(ctx).await;
    let views = ctx.facts.views();
    let mut steps = Vec::with_capacity(rows.len());
    for row in rows {
        let remembered = memory.0.remove(&row.instance_uid).unwrap_or_default();
        let open = open
            .as_ref()
            .map(|open| open.get(&row.instance_uid).cloned().unwrap_or_default());
        let step = Step {
            ctx,
            migrator,
            held,
            admitted: registry
                .newest_admitted(&row.node_id)
                .map(|record| record.instance.instance_uid),
            view: views.iter().find(|view| {
                view.node.node_id == row.node_id && view.node.instance_uid == row.instance_uid
            }),
            handoff_open: (sources.as_ref()).is_none_or(|all| all.contains(&row.instance_uid)),
            open,
            row,
        };
        steps.push(step.run(remembered));
    }
    let mut started = 0;
    for (instance, remembered, count) in join_chunked(steps, NODES_AT_ONCE).await {
        started += count;
        memory.0.insert(instance, remembered);
    }
    Ok(started)
}

/// The step of one row.
struct Step<'a, P: Ports> {
    ctx: &'a Context<P>,
    migrator: &'a P::Migrator,
    held: Held,
    row: Evacuation,
    admitted: Option<Uuid>,
    view: Option<&'a NodeView>,
    handoff_open: bool,
    /// The node's open migrations, where they were all read.
    open: Option<Open>,
}

impl<P: Ports> Step<'_, P> {
    async fn run(self, mut remembered: Remembered) -> (Uuid, Remembered, usize) {
        let instance = self.row.instance_uid;
        let started = self.go(&mut remembered).await;
        (instance, remembered, started)
    }

    async fn go(&self, remembered: &mut Remembered) -> usize {
        let (ctx, row) = (self.ctx, &self.row);
        let now = ctx.now_ms();
        let learned = self.learn(remembered, now).await;
        let mut moves = remembered.judge(row, now);
        for failure in &learned {
            let is_final = final_reason(failure.reason, on_timeout(row));
            let into = if is_final {
                &mut moves.final_failed
            } else {
                &mut moves.cooling
            };
            into.insert(failure.sandbox_id.clone());
        }
        moves.in_flight.extend(remembered.open.keys().cloned());
        moves.is_complete = self.open.is_some();
        moves.handoff_open = self.handoff_open;
        let decision = decide(Look {
            row,
            admitted: self.admitted,
            view: self.view,
            moves: &moves,
            now_ms: now,
        });
        tracing::debug!(node = %row.node_id, ?decision, seen = self.view.is_some(), "an evacuation's round");
        let mut failures = learned;
        let mut progress = EvacuationProgress {
            instance_uid: row.instance_uid,
            state: EvacuationState::Running,
            started: row.started,
            remaining: row.remaining,
            observed_at: row.observed_at,
            failures: Vec::new(),
            failures_dropped: 0,
            admission_open_since: row.admission_open_since,
        };
        let mut started = 0;
        match decision {
            Decision::Nothing if failures.is_empty() => return 0,
            Decision::Nothing => {}
            // The row ends with what the look that ended it saw left.
            Decision::End(state, left_behind) => {
                failures.extend(left_behind);
                progress.state = state;
                progress.remaining = left(self.view, now).or(row.remaining);
                progress.observed_at = Some(now);
            }
            Decision::Observe {
                start,
                remaining,
                failures: found,
                admission_open_since,
            } => {
                failures.extend(found);
                started = self.start(start, remembered, now).await;
                progress.remaining = Some(remaining);
                progress.observed_at = Some(now);
                progress.admission_open_since = admission_open_since;
            }
        }
        progress.started = row.started.saturating_add(started as u64);
        (progress.failures, progress.failures_dropped) = with_failures(row, failures);
        let is_new = progress.state != EvacuationState::Running
            || started > 0
            || progress.remaining != row.remaining
            || progress.admission_open_since != row.admission_open_since
            || progress.failures != row.failures;
        if !is_new && now.saturating_sub(remembered.written_at) < SIGN_OF_LIFE_MS {
            return started;
        }
        match ctx.store.evacuation_progress(&row.node_id, &progress).await {
            Ok(_) => remembered.written_at = now,
            Err(error) => {
                if error.code() == Some(InternalErrorCode::LifecycleConflict) {
                    // It ended while this round looked, or another one of the node began: what is
                    // remembered is of no evacuation that runs.
                    *remembered = Remembered::default();
                }
                tracing::debug!(node = %row.node_id, %error, "an evacuation's progress was not recorded");
            }
        }
        started
    }

    /// Takes the node's open migrations over, and answers the failures among those that ended since
    /// the last look.
    async fn learn(&self, remembered: &mut Remembered, now: i64) -> Vec<EvacuationFailure> {
        let Some(open) = &self.open else {
            return Vec::new();
        };
        let before = std::mem::replace(&mut remembered.open, open.clone());
        let ended = before
            .into_iter()
            .filter(|(sandbox, id)| open.get(sandbox) != Some(id));
        let reads = ended
            .map(|(sandbox, id)| async move { (sandbox, id, self.migrator.migration(id).await) });
        let mut failures = Vec::new();
        for (sandbox_id, id, read) in join_chunked(reads, MAX_IN_FLIGHT).await {
            match read {
                Ok(m) if m.status == OperationStatus::Failed => {
                    let tries = remembered.tries.entry(sandbox_id.clone()).or_default();
                    *tries = tries.saturating_add(1);
                    let state = self.state_of(&sandbox_id, now);
                    failures.push(EvacuationFailure {
                        sandbox_id,
                        state: state.unwrap_or(NodeSandboxLifecycle::Running),
                        reason: (m.error.as_ref())
                            .map_or(MigrationReason::TargetFailed, |error| error.reason),
                        migration_id: Some(id),
                        outcome: m.outcome,
                        at: now,
                    });
                }
                Ok(m) if m.status == OperationStatus::Completed => {
                    remembered.tries.remove(&sandbox_id);
                }
                // Not known to have ended: it is read again.
                Ok(_) | Err(_) => {
                    remembered.open.entry(sandbox_id).or_insert(id);
                }
            }
        }
        failures
    }

    fn state_of(&self, sandbox_id: &str, now: i64) -> Option<NodeSandboxLifecycle> {
        let roster = self.view?.fresh_roster(now)?;
        let held = roster.iter().find(|s| s.sandbox_id == sandbox_id)?;
        Some(lifecycle(held.state))
    }

    /// Asks for the moves of `sandboxes`; answers how many were taken.
    async fn start(&self, sandboxes: Vec<String>, remembered: &mut Remembered, now: i64) -> usize {
        let instance = InstanceId::from_uuid(self.row.instance_uid);
        let now_secs = u64::try_from(now / 1000).unwrap_or(0);
        let calls = sandboxes.into_iter().filter_map(|sandbox_id| {
            let parsed = SandboxId::parse(&sandbox_id).ok()?;
            let key = OperationId::evacuation_key(instance, parsed, now_secs);
            let request = MigrationRequest {
                sandbox_id: sandbox_id.clone(),
                target_node_id: None,
                source_node_id: Some(self.row.node_id.clone()),
                on_timeout: Some(on_timeout(&self.row)),
            };
            Some(async move {
                if !self.ctx.tenure.holds_fence(self.held.fence) {
                    return None;
                }
                match self.migrator.migrate(&request, &key).await {
                    Ok(view) => Some((sandbox_id, view.migration_id)),
                    Err(error) => {
                        tracing::debug!(sandbox_id, %error, "a migration did not start");
                        None
                    }
                }
            })
        });
        let mut started = 0;
        let taken = join_chunked(calls, MAX_IN_FLIGHT).await;
        for (sandbox_id, id) in taken.into_iter().flatten() {
            self.ctx.metrics.evacuation_starts_total.inc();
            remembered.open.insert(sandbox_id, id);
            started += 1;
        }
        started
    }
}

#[cfg(test)]
#[path = "evacuation.test.rs"]
mod tests;
