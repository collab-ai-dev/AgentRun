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
//! 7. A move that failed, or that no API server began, is not asked for again where its reason is
//!    final, and else after a pause that doubles from 60 s to 600 s and is no longer than half of
//!    the time that was left. The row holds the last reason of each sandbox that the node still
//!    holds.
//! 8. At most 16 sandboxes of the node are on their way; the rest start in ID order, each request's
//!    idempotency key naming the incarnation, the sandbox, the 60 s window and, where a try failed,
//!    when it did.
//!
//! What is on its way is read from the store's open migrations and the node's roster, not from
//! what this process started: the next holder of the tenure goes on where this one stopped.

use std::collections::{BTreeMap, BTreeSet};

use agentrun_identity::{InstanceId, OperationId, SandboxId, Uuid};
use agentrun_internal_api::models::{
    Evacuation, EvacuationFailure, EvacuationProgress, EvacuationState, HandoffOnTimeout,
    InternalErrorCode, MigrationReason, MigrationRequest, MigrationView, NodeSandboxLifecycle,
    OperationStatus,
};

use crate::api::MigratorApi;
use crate::context::{Context, Ports};
use crate::error::{CallError, Result};
use crate::facts::{Drain, NodeIdentity, NodeView, RosterSandbox, RosterState};
use crate::join::{each, join_limited};
use crate::master::{RoundFacts, call, handoffs};
use crate::registry::Registry;
use crate::store::StoreApi;
use crate::tenure::Held;

/// Migrations of one node in flight at most.
pub const MAX_IN_FLIGHT: usize = 16;

/// How long a sandbox whose migration failed for a reason that is not final waits, the first time
/// and at most.
pub const RETRY_MS: (i64, i64) = (60_000, 600_000);

/// How long it waits at least, near the end of its evacuation.
pub const RETRY_AT_LEAST_MS: i64 = 5_000;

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
    /// The sandboxes whose handoff left the node and is unfinished, as far as they were read.
    pub handed_off: BTreeSet<String>,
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
    let remaining = remaining(roster, &moves.handed_off);
    let observed = |start, failures, admission_open_since| Decision::Observe {
        start,
        remaining,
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

/// The sandboxes that have not left the node: those that its roster holds, and those whose handoff
/// is unfinished, for the node still serves their checkpoint.
fn remaining(roster: &[RosterSandbox], handed_off: &BTreeSet<String>) -> u64 {
    let held = roster.iter().filter(|s| rule(s.state) != Rule::Stays);
    let held: BTreeSet<&str> = held.map(|s| s.sandbox_id.as_str()).collect();
    let gone = handed_off.iter().filter(|id| !held.contains(id.as_str()));
    (held.len() + gone.count()) as u64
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
    /// What its row does not say yet: the failures that were learned and the moves that were
    /// started since it was last written.
    failures: BTreeMap<String, EvacuationFailure>,
    started: u64,
    /// When its row was last written.
    written_at: i64,
}

/// What this process remembers of each evacuating incarnation.
#[derive(Debug, Default)]
pub struct EvacuationMemory {
    nodes: BTreeMap<Uuid, Remembered>,
    /// The incarnation that the last round came to last.
    last: Option<Uuid>,
}

/// How long a sandbox waits after its `tries`th failure in a row, which left its evacuation
/// `left_ms`. Half of that at most: one that is short has several tries, and so has the end of a
/// long one, when what stays behind stays there.
fn pause_ms(tries: u32, left_ms: i64) -> i64 {
    let doubled = RETRY_MS
        .0
        .saturating_mul(1 << tries.saturating_sub(1).min(8));
    let soon = (left_ms / 2).max(RETRY_AT_LEAST_MS);
    doubled.min(RETRY_MS.1).min(soon)
}

impl Remembered {
    /// Keeps `failures` for the row's next write.
    fn learned(&mut self, failures: Vec<EvacuationFailure>) {
        for failure in failures {
            self.failures.insert(failure.sandbox_id.clone(), failure);
        }
    }

    /// Takes a move that failed.
    fn failed(&mut self, failure: EvacuationFailure) {
        let tries = self.tries.entry(failure.sandbox_id.clone()).or_default();
        *tries = tries.saturating_add(1);
        self.learned(vec![failure]);
    }

    /// When the last move of `sandbox_id` failed, as `row` says or is about to say: the next
    /// holder of the tenure reads the same.
    fn failed_at(&self, row: &Evacuation, sandbox_id: &str) -> Option<i64> {
        let known = self.failures.get(sandbox_id);
        let failure = known.or_else(|| row.failures.iter().find(|f| f.sandbox_id == sandbox_id));
        failure.map(|f| f.at)
    }

    /// What the failures of the row, and those that it does not name yet, say by `now_ms` of the
    /// sandboxes with no open migration.
    fn judge(&self, row: &Evacuation, now_ms: i64) -> Moves {
        let mut moves = Moves::default();
        let known = row.failures.iter();
        let known = known.filter(|f| !self.failures.contains_key(&f.sandbox_id));
        for f in known.chain(self.failures.values()) {
            let tries = self.tries.get(&f.sandbox_id).copied().unwrap_or(1);
            if final_reason(f.reason, on_timeout(row)) {
                moves.final_failed.insert(f.sandbox_id.clone());
            } else if now_ms.saturating_sub(f.at)
                < pause_ms(tries, row.deadline_at.saturating_sub(f.at))
            {
                moves.cooling.insert(f.sandbox_id.clone());
            }
        }
        moves
    }
}

/// The failures of `row` with those that are `new`: one for each sandbox, the last of them. Where
/// the node's `roster` is known, a sandbox that it does not hold any more has none. Past the bound
/// they are counted.
fn with_failures(
    row: &Evacuation,
    new: impl IntoIterator<Item = EvacuationFailure>,
    roster: Option<&[RosterSandbox]>,
) -> (Vec<EvacuationFailure>, u64) {
    let mut all: BTreeMap<String, EvacuationFailure> = BTreeMap::new();
    for failure in row.failures.iter().cloned().chain(new) {
        all.insert(failure.sandbox_id.clone(), failure);
    }
    if let Some(roster) = roster {
        let held: BTreeSet<&str> = roster.iter().map(|s| s.sandbox_id.as_str()).collect();
        all.retain(|sandbox_id, _| held.contains(sandbox_id.as_str()));
    }
    let dropped = all.len().saturating_sub(MAX_FAILURES);
    let kept = all.into_values().take(MAX_FAILURES).collect();
    (kept, dropped as u64)
}

/// The reason a move did not begin for, where the refusal is of the sandbox and not of the server
/// that was asked.
fn refusal(error: &CallError) -> Option<MigrationReason> {
    use InternalErrorCode as Code;
    Some(match error.code()? {
        Code::CapacityUnavailable => MigrationReason::NoTarget,
        Code::UnsupportedCombination | Code::NotCapturable => MigrationReason::Unmovable,
        Code::LifecycleConflict | Code::Restoring => MigrationReason::OperationInFlight,
        // The node still holds it, so its end is under way. An ended one is never tried again, and
        // would close the row before the node is empty.
        Code::NotFound | Code::Gone | Code::NotHere => MigrationReason::OperationInFlight,
        Code::OwnerUnavailable => MigrationReason::SourceFailed,
        _ => MigrationReason::StoreUnavailable,
    })
}

/// The open migrations of the cell by the incarnation they leave. `None` where they were not all
/// read.
async fn open_migrations<P: Ports>(ctx: &Context<P>) -> Option<BTreeMap<Uuid, Open>> {
    let mut open: BTreeMap<Uuid, Open> = BTreeMap::new();
    for operation in handoffs::open_migrations(ctx).await? {
        let source = operation.coordinator_plan.and_then(|plan| plan.source_node);
        if let (Some(source), Some(sandbox)) = (source, operation.sandbox_id) {
            open.entry(source.instance_uid)
                .or_default()
                .insert(sandbox, operation.operation_id);
        }
    }
    Some(open)
}

/// The sandboxes of the unfinished handoffs by the incarnation they left. `None` where they were
/// not all read.
async fn handoff_sources<P: Ports>(ctx: &Context<P>) -> Option<BTreeMap<Uuid, BTreeSet<String>>> {
    let mut sources: BTreeMap<Uuid, BTreeSet<String>> = BTreeMap::new();
    for handoff in handoffs::unfinished(ctx).await? {
        let source = sources.entry(handoff.source.instance_uid).or_default();
        source.insert(handoff.sandbox_id);
    }
    Some(sources)
}

/// One step; answers the migrations started.
pub async fn run<P: Ports>(
    ctx: &Context<P>,
    migrator: &P::Migrator,
    (registry, facts): (&Registry, &RoundFacts),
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
    let running: BTreeSet<Uuid> = rows.iter().map(|row| row.instance_uid).collect();
    (memory.nodes).retain(|instance, _| running.contains(instance));
    if rows.is_empty() {
        return Ok(0);
    }
    // The row that waited longest for its turn goes first, and none has two at once.
    rows.sort_by_key(|row| row.instance_uid);
    rows.dedup_by_key(|row| row.instance_uid);
    if let Some(last) = memory.last {
        let behind = rows.partition_point(|row| row.instance_uid <= last);
        rows.rotate_left(behind);
    }
    let sources = handoff_sources(ctx).await;
    let open = open_migrations(ctx).await;
    let EvacuationMemory { nodes, last } = memory;
    for instance in running {
        nodes.entry(instance).or_default();
    }
    let mut nodes: BTreeMap<Uuid, &mut Remembered> = nodes
        .iter_mut()
        .map(|(instance, remembered)| (*instance, remembered))
        .collect();
    let mut steps = Vec::with_capacity(rows.len());
    for row in rows {
        let instance = row.instance_uid;
        let Some(remembered) = nodes.remove(&instance) else {
            continue;
        };
        let handed_off = sources
            .as_ref()
            .map(|sources| sources.get(&instance).cloned().unwrap_or_default());
        let node = NodeIdentity {
            node_id: row.node_id.clone(),
            instance_uid: instance,
        };
        let step = Step {
            ctx,
            migrator,
            held,
            admitted: registry
                .newest_admitted(&row.node_id)
                .map(|record| record.instance.instance_uid),
            view: facts.view(&node),
            handed_off,
            open: open
                .as_ref()
                .map(|open| open.get(&instance).cloned().unwrap_or_default()),
            row,
        };
        steps.push(async move { (instance, step.go(remembered).await) });
    }
    let mut started = 0;
    each(steps, NODES_AT_ONCE, |(instance, count)| {
        *last = Some(instance);
        started += count;
    })
    .await;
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
    /// The sandboxes of the node's unfinished handoffs, where they were all read.
    handed_off: Option<BTreeSet<String>>,
    /// The node's open migrations, where they were all read.
    open: Option<Open>,
}

impl<P: Ports> Step<'_, P> {
    async fn go(&self, remembered: &mut Remembered) -> usize {
        let (ctx, row) = (self.ctx, &self.row);
        let now = ctx.now_ms();
        self.learn(remembered, now).await;
        let mut moves = remembered.judge(row, now);
        moves.in_flight.extend(remembered.open.keys().cloned());
        moves.is_complete = self.open.is_some();
        moves.handoff_open = self.handed_off.as_ref().is_none_or(|all| !all.is_empty());
        moves.handed_off = self.handed_off.clone().unwrap_or_default();
        let decision = decide(Look {
            row,
            admitted: self.admitted,
            view: self.view,
            moves: &moves,
            now_ms: now,
        });
        tracing::debug!(node = %row.node_id, ?decision, seen = self.view.is_some(), "an evacuation's round");
        let roster = self.view.and_then(|view| view.fresh_roster(now));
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
            Decision::Nothing if remembered.failures.is_empty() => return 0,
            Decision::Nothing => {}
            // The row ends with what the look that ended it saw left.
            Decision::End(state, mut left_behind) => {
                for failure in &mut left_behind {
                    let open = remembered.open.get(&failure.sandbox_id);
                    failure.migration_id = open.copied();
                }
                remembered.learned(left_behind);
                progress.state = state;
                let left = roster.map(|roster| remaining(roster, &moves.handed_off));
                progress.remaining = left.or(row.remaining);
                progress.observed_at = Some(now);
            }
            Decision::Observe {
                start,
                remaining,
                failures: found,
                admission_open_since,
            } => {
                remembered.learned(found);
                started = self.start(start, remembered, now).await;
                progress.remaining = Some(remaining);
                progress.observed_at = Some(now);
                progress.admission_open_since = admission_open_since;
            }
        }
        progress.started = row.started.saturating_add(remembered.started);
        let new = remembered.failures.values().cloned();
        (progress.failures, progress.failures_dropped) = with_failures(row, new, roster);
        let is_new = progress.state != EvacuationState::Running
            || remembered.started > 0
            || progress.remaining != row.remaining
            || progress.admission_open_since != row.admission_open_since
            || progress.failures != row.failures;
        if !is_new && now.saturating_sub(remembered.written_at) < SIGN_OF_LIFE_MS {
            return started;
        }
        match ctx.store.evacuation_progress(&row.node_id, &progress).await {
            Ok(_) => {
                remembered.written_at = now;
                remembered.failures.clear();
                remembered.started = 0;
            }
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

    /// Takes the node's open migrations over, with the failures among those that ended since the
    /// last look. What a round that is cut here did not read, the next one reads.
    async fn learn(&self, remembered: &mut Remembered, now: i64) {
        let Some(open) = &self.open else {
            return;
        };
        let ended: Vec<(String, Uuid)> = (remembered.open.iter())
            .filter(|(sandbox, id)| open.get(*sandbox) != Some(*id))
            .map(|(sandbox, id)| (sandbox.clone(), *id))
            .collect();
        let reads = ended
            .into_iter()
            .map(|(sandbox, id)| async move { (sandbox, id, self.migrator.migration(id).await) });
        let read = join_limited(reads, MAX_IN_FLIGHT).await;
        remembered.open.clone_from(open);
        for (sandbox_id, id, read) in read {
            match read {
                Ok(m) if m.status == OperationStatus::Failed => {
                    remembered.failed(self.failure_of(&sandbox_id, &m, now));
                }
                Ok(m) if m.status == OperationStatus::Completed => {
                    remembered.tries.remove(&sandbox_id);
                    remembered.failures.remove(&sandbox_id);
                }
                // Not known to have ended: it is read again.
                Ok(_) | Err(_) => {
                    remembered.open.entry(sandbox_id).or_insert(id);
                }
            }
        }
    }

    /// The failure of `sandbox_id` that `migration`, which failed, says.
    fn failure_of(
        &self,
        sandbox_id: &str,
        migration: &MigrationView,
        now: i64,
    ) -> EvacuationFailure {
        let error = migration.error.as_ref();
        let reason = error.map_or(MigrationReason::TargetFailed, |error| error.reason);
        EvacuationFailure {
            migration_id: Some(migration.migration_id),
            outcome: migration.outcome,
            ..self.failure(sandbox_id, reason, now)
        }
    }

    fn failure(&self, sandbox_id: &str, reason: MigrationReason, now: i64) -> EvacuationFailure {
        let state = self.state_of(sandbox_id, now);
        EvacuationFailure {
            sandbox_id: sandbox_id.to_owned(),
            state: state.unwrap_or(NodeSandboxLifecycle::Running),
            reason,
            migration_id: None,
            outcome: None,
            at: now,
        }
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
        let asks = sandboxes.into_iter().filter_map(|sandbox_id| {
            let parsed = SandboxId::parse(&sandbox_id).ok()?;
            let failed_at = remembered.failed_at(&self.row, &sandbox_id);
            let key = OperationId::evacuation_key(instance, parsed, now_secs, failed_at);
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
                let answer = self.migrator.migrate(&request, &key).await;
                Some((sandbox_id, answer))
            })
        });
        // Each has its key before the first answer changes what is remembered.
        let calls: Vec<_> = asks.collect();
        let mut started = 0;
        each(calls, MAX_IN_FLIGHT, |answer| match answer {
            None => {}
            // It ended before its answer.
            Some((sandbox_id, Ok(view))) if view.status == OperationStatus::Failed => {
                let failure = self.failure_of(&sandbox_id, &view, now);
                tracing::debug!(sandbox_id, reason = ?failure.reason, "a migration failed as it was asked for");
                remembered.failed(failure);
            }
            Some((sandbox_id, Ok(view))) => {
                self.ctx.metrics.evacuation_starts_total.inc();
                remembered.open.insert(sandbox_id, view.migration_id);
                remembered.started += 1;
                started += 1;
            }
            Some((sandbox_id, Err(error))) => {
                tracing::debug!(sandbox_id, %error, "a migration did not start");
                if let Some(reason) = refusal(&error) {
                    remembered.failed(self.failure(&sandbox_id, reason, now));
                }
            }
        })
        .await;
        started
    }
}

#[cfg(test)]
#[path = "evacuation.test.rs"]
mod tests;
