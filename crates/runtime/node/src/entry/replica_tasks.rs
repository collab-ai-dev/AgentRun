//! Who steps the replicas, and when.
//!
//! The loop passes over every due replica once a second, and at once when the end of a round's
//! publication or of a run names one. What a row owes decides who does it:
//!
//! | The row owes | Bound | Where |
//! |---|---|---|
//! | A look: a guest that was idle or is paused, a publication under way, stopped rounds | None | The loop, all of a pass in one transaction |
//! | A round: a capture, its place held until the encode of what it captured ended | `rounds_at_once` | A thread each |
//! | A call: a commit, a release, what a publication's end leads to | [`CALLS_AT_ONCE`] | A thread each |
//!
//! So a store that answers slowly holds no round, and a round holds no look. Among the rounds
//! that are due the one furthest behind its own period goes first. While starts run, a round
//! waits, at most `start_deferral` after it was due.

use std::time::Duration;

use agentrun_identity::{ArtifactId, SandboxId};
use agentrun_node_store::{BodyCodec, NodeState, NodeStore, ReplicaRow, WriterUse};
use agentrun_vmm_driver::Driver;
use ahash::{AHashMap, AHashSet};
use parking_lot::Mutex;
use snafu::ResultExt;

use crate::engine::{Claimed, Engine, Step, Tasks, Threads};
use crate::entry::SandboxView;
use crate::entry::publish::JobPhase;
use crate::entry::replica::{Looked, ReplicaRecord, ReplicaReport, TABLE};
use crate::error::{Result, StoreSnafu};
use crate::metrics::METRICS;

/// The commits and releases sent at once.
const CALLS_AT_ONCE: usize = 8;

/// The rows one pass reads beside those already under way.
const PASS: usize = 256;

/// The loop's period: it finds the runs it does not know yet, and the rounds that waited for
/// starts.
const TICK: Duration = Duration::from_secs(1);

/// How long a replica rests whose step failed.
const REST: Duration = Duration::from_secs(1);

/// What a replica's step is, and which bound it takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReplicaWork {
    /// A capture.
    Round,
    /// A commit, a release, or what a publication's end leads to.
    Call,
}

/// What the loop knows beside the rows.
#[derive(Debug)]
pub(crate) struct ReplicaTasks {
    pub(crate) tasks: Tasks<ReplicaWork>,
    state: Mutex<State>,
}

#[derive(Debug, Default)]
struct State {
    /// The sandboxes known to have a row.
    known: AHashSet<SandboxId>,
    /// The tenancy and the time of each committed replica.
    committed: AHashMap<SandboxId, (u64, i64)>,
    /// The rounds that hold a place: from their capture until what it captured is encoded.
    rounds: AHashMap<SandboxId, Option<ArtifactId>>,
    /// The guests whose replica no longer holds what they did, by when their last one was
    /// committed.
    behind: AHashMap<SandboxId, i64>,
}

impl ReplicaTasks {
    /// Those of a node whose rows are in `store`.
    pub(crate) fn of(store: &NodeStore) -> Result<Self> {
        let rows = store
            .node()
            .read(|view| view.replicas_due(i64::MAX, usize::MAX / 2))
            .context(StoreSnafu)?;
        let committed = rows
            .into_iter()
            .filter_map(|row| Some((row.sandbox_id, (row.tenancy, row.committed_at_ms?))))
            .collect();
        Ok(ReplicaTasks {
            tasks: Tasks::new(),
            state: Mutex::new(State {
                committed,
                ..State::default()
            }),
        })
    }

    /// A replica of `sandbox` at `tenancy` was committed.
    pub(crate) fn committed(&self, sandbox: SandboxId, tenancy: u64, at_ms: i64) {
        self.state
            .lock()
            .committed
            .insert(sandbox, (tenancy, at_ms));
    }

    /// The control store holds no replica of the run of `sandbox` that it would restore.
    pub(crate) fn let_go(&self, sandbox: &SandboxId) {
        self.state.lock().committed.remove(sandbox);
    }

    /// The round of `sandbox` captured `artifact`: its place is held until that is encoded.
    pub(crate) fn captured(&self, sandbox: SandboxId, artifact: ArtifactId) {
        let mut state = self.state.lock();
        if let Some(round) = state.rounds.get_mut(&sandbox) {
            *round = Some(artifact);
        }
    }

    /// The round of `sandbox` ended: its place is free.
    fn round_over(&self, sandbox: &SandboxId) {
        self.state.lock().rounds.remove(sandbox);
    }

    /// The replica of `sandbox` holds what its guest did, or the guest is protected no more.
    pub(crate) fn caught_up(&self, sandbox: &SandboxId) {
        self.state.lock().behind.remove(sandbox);
    }

    /// The row of `sandbox` went.
    pub(crate) fn forget(&self, sandbox: &SandboxId) {
        let mut state = self.state.lock();
        state.known.remove(sandbox);
        state.behind.remove(sandbox);
        state.committed.remove(sandbox);
    }

    #[cfg(test)]
    pub(crate) fn rounds(&self) -> usize {
        self.state.lock().rounds.len()
    }
}

/// A round that is due.
#[derive(Debug)]
struct DueRound {
    sandbox: SandboxId,
    /// When its guest's last replica was committed, or its first round's period began.
    since_ms: i64,
    due_ms: i64,
    period_ms: i64,
}

impl DueRound {
    /// Whether the round is further behind its own period than `other`.
    fn before(&self, other: &DueRound, now_ms: i64) -> std::cmp::Ordering {
        // Each age over its period, compared crosswise: no guest with a short period waits
        // behind one with a long period, and nobody waits for ever.
        let age = |round: &DueRound, by: &DueRound| {
            i128::from(now_ms.saturating_sub(round.since_ms)) * i128::from(by.period_ms.max(1))
        };
        age(other, self)
            .cmp(&age(self, other))
            .then(self.due_ms.cmp(&other.due_ms))
            .then(self.sandbox.cmp(&other.sandbox))
    }
}

impl<D: Driver + 'static> Engine<D> {
    /// When the last replica of the run that `view` shows was committed; none before its first.
    /// It reads no store.
    pub fn replicated_at_ms(&self, view: &SandboxView) -> Option<i64> {
        let entry = view.entry();
        entry.record.replica_period_secs?;
        let state = self.core.replica_tasks.state.lock();
        let (tenancy, at) = state.committed.get(&entry.sandbox_id)?;
        (*tenancy == entry.record.tenancy.0).then_some(*at)
    }

    /// The replicas' loop, until its wake-up is closed; every step under way ends first.
    pub(crate) fn serve_replicas(&self) {
        let mut threads = Threads::default();
        let mut period = TICK;
        while let Some(woken) = self.core.replica_tasks.tasks.wake.wait(period) {
            let mut report = ReplicaReport::default();
            for (sandbox, work) in self.plan_replicas(woken.names, &mut report) {
                let engine = self.clone();
                let step = move || engine.step_replica(sandbox, work, &mut Default::default());
                if !threads.run("engine-replica", step) {
                    let tasks = &self.core.replica_tasks;
                    if work == ReplicaWork::Round {
                        tasks.round_over(&sandbox);
                    }
                    tasks.tasks.stepped(sandbox, false, Some(REST));
                }
            }
            if report != ReplicaReport::default() {
                tracing::debug!(?report, "a replica pass ended");
            }
            let (_, rest) = self.core.replica_tasks.tasks.held();
            period = rest.unwrap_or(TICK).min(TICK);
        }
    }

    /// One pass of the replicas on the caller's thread: the runs the node has not seen get their
    /// row, the looks are taken, and each round and call the bounds admit is done here instead of
    /// on a thread of its own.
    pub fn run_replicas(&self) -> ReplicaReport {
        let mut report = ReplicaReport::default();
        let names = self.core.replica_tasks.tasks.wake.take();
        for (sandbox, work) in self.plan_replicas(names, &mut report) {
            self.step_replica(sandbox, work, &mut report);
        }
        report
    }

    /// Begins the runs the node has not seen, looks at every due or named row, and claims the
    /// rounds and calls to do now.
    fn plan_replicas(
        &self,
        names: AHashSet<SandboxId>,
        report: &mut ReplicaReport,
    ) -> Vec<(SandboxId, ReplicaWork)> {
        let core = &self.core;
        let tasks = &core.replica_tasks;
        if core.check_alive().is_err() || core.gate.in_inventory() || !core.archives.available() {
            for name in names {
                tasks.tasks.wake.keep(name);
            }
            return Vec::new();
        }
        let now = core.now_ms();
        self.begin_replicas(now, report);
        self.free_encoded_rounds();
        let (held, _) = tasks.tasks.held();
        // Rounds that wait for a place stay due: they must not fill the page of the others.
        let page = PASS + held + tasks.state.lock().behind.len();
        let stepping = tasks.tasks.stepping();
        let read = core.store.node().read(|view| {
            let mut rows = Vec::new();
            for sandbox in &names {
                rows.extend(view.replica(sandbox)?.map(|row| (row, true)));
            }
            let due = view.replicas_due(now, page)?;
            rows.extend(due.into_iter().map(|row| (row, false)));
            Ok(rows)
        });
        let rows = match read {
            Ok(rows) => rows,
            Err(error) => {
                tracing::warn!(%error, "the replicas do not read");
                for name in names {
                    tasks.tasks.wake.keep(name);
                }
                return Vec::new();
            }
        };
        let mut seen = AHashSet::new();
        let (mut looked, mut rounds, mut work) = (Vec::new(), Vec::new(), Vec::new());
        for (row, named) in rows {
            let sandbox = row.sandbox_id;
            if !seen.insert(sandbox) {
                continue;
            }
            if tasks.tasks.steps(&sandbox) {
                if named {
                    // Its step may have read the row before what named it.
                    let _ = tasks
                        .tasks
                        .claim(sandbox, ReplicaWork::Call, CALLS_AT_ONCE, true);
                }
                continue;
            }
            if stepping.contains(&sandbox) {
                // Its step ended since: a round or a commit that this row does not show would be
                // done again. The step's end woke the loop for another pass.
                if named {
                    tasks.tasks.wake.keep(sandbox);
                }
                continue;
            }
            match self.look_at_replica(&row, report) {
                Ok(Looked::Rests) => {}
                Ok(Looked::Next(row)) => looked.push(row),
                Ok(Looked::Round { period_ms }) => {
                    let since = row.committed_at_ms;
                    rounds.push(DueRound {
                        sandbox,
                        since_ms: since.unwrap_or(row.next_at_ms.saturating_sub(period_ms)),
                        due_ms: row.next_at_ms,
                        period_ms,
                    });
                }
                Ok(Looked::Call) => {
                    let claimed =
                        tasks
                            .tasks
                            .claim(sandbox, ReplicaWork::Call, CALLS_AT_ONCE, named);
                    match claimed {
                        Claimed::Taken => work.push((sandbox, ReplicaWork::Call)),
                        Claimed::Later if named => tasks.tasks.wake.keep(sandbox),
                        Claimed::Later | Claimed::Stepping => {}
                    }
                }
                Err(error) => {
                    tracing::warn!(%sandbox, %error, "a replica's row does not read");
                }
            }
        }
        if let Err(error) = self.write_looks(&looked) {
            tracing::warn!(%error, "the looks at the replicas were not recorded");
        }
        rounds.sort_by(|a, b| a.before(b, now));
        work.extend(self.admit_rounds(&rounds, now));
        METRICS
            .replica_age_seconds
            .set(self.oldest_replica_secs(now));
        work
    }

    /// Writes the row of each protected run the node has not seen, its first round one period
    /// on. A row of an earlier tenancy is ended first by its own step.
    fn begin_replicas(&self, now: i64, report: &mut ReplicaReport) {
        let core = &self.core;
        for entry in core.store.live_rows() {
            let Some(period) = entry.record.replica_period_secs else {
                continue;
            };
            let sandbox = entry.sandbox_id;
            if entry.state != NodeState::Running
                || core.replica_tasks.state.lock().known.contains(&sandbox)
            {
                continue;
            }
            let begun = core
                .store
                .node()
                .read(|view| view.replica(&sandbox))
                .context(StoreSnafu)
                .and_then(|known| {
                    if known.is_some() {
                        return Ok(false);
                    }
                    let record = ReplicaRecord::of_period(period);
                    let row = ReplicaRow {
                        sandbox_id: sandbox,
                        tenancy: entry.record.tenancy.0,
                        round: 0,
                        held_artifact: None,
                        flight_artifact: None,
                        next_at_ms: now.saturating_add(record.period_ms()),
                        committed_at_ms: None,
                        body: BodyCodec::json(TABLE, &record).context(StoreSnafu)?,
                    };
                    core.store
                        .node()
                        .write(WriterUse::StepRecords, |txn| txn.put_replica(&row))
                        .context(StoreSnafu)?;
                    Ok(true)
                });
            match begun {
                Ok(begun) => {
                    report.begun += usize::from(begun);
                    core.replica_tasks.state.lock().known.insert(sandbox);
                }
                Err(error) => {
                    tracing::warn!(%sandbox, %error, "a protected run's rounds did not begin");
                }
            }
        }
    }

    /// Gives back the places of the rounds whose capture is encoded, or whose publication ended.
    fn free_encoded_rounds(&self) {
        let tasks = &self.core.replica_tasks;
        let holding: Vec<(SandboxId, Option<ArtifactId>)> = tasks
            .state
            .lock()
            .rounds
            .iter()
            .map(|(sandbox, artifact)| (*sandbox, *artifact))
            .collect();
        for (sandbox, artifact) in holding {
            // A capture that runs has no artifact yet: its own end says what became of it.
            let Some(artifact) = artifact else { continue };
            let encoding = self
                .publication_status(artifact)
                .is_ok_and(|status| status.is_some_and(|s| s.phase == JobPhase::Encoding));
            if !encoding {
                tasks.round_over(&sandbox);
            }
        }
    }

    /// Claims the due rounds that a place is free for, in their order, while no start runs that
    /// they should wait for.
    fn admit_rounds(&self, rounds: &[DueRound], now: i64) -> Vec<(SandboxId, ReplicaWork)> {
        let core = &self.core;
        let tasks = &core.replica_tasks;
        let settings = &core.settings.replicas;
        let deferral = i64::try_from(settings.start_deferral.as_millis()).unwrap_or(i64::MAX);
        let starting = core.hydration.starts_run();
        let mut admitted = Vec::new();
        for round in rounds {
            tasks
                .state
                .lock()
                .behind
                .insert(round.sandbox, round.since_ms);
            let waited = now.saturating_sub(round.due_ms);
            if starting && waited < deferral {
                continue;
            }
            if tasks.state.lock().rounds.len() >= settings.at_once.max(1) {
                continue;
            }
            let claimed = tasks
                .tasks
                .claim(round.sandbox, ReplicaWork::Round, usize::MAX, false);
            if claimed != Claimed::Taken {
                continue;
            }
            tasks.state.lock().rounds.insert(round.sandbox, None);
            if waited > round.period_ms {
                METRICS.replica_rounds_late_total.inc();
            }
            admitted.push((round.sandbox, ReplicaWork::Round));
        }
        admitted
    }

    /// The age of the oldest replica of a guest that did something since: 0 where every busy
    /// guest's replica is current. `agentrun_replica_age_seconds` is this at each pass.
    pub fn oldest_replica_secs(&self, now: i64) -> i64 {
        let state = self.core.replica_tasks.state.lock();
        let oldest = state.behind.values().min();
        oldest.map_or(0, |since| now.saturating_sub(*since).max(0) / 1_000)
    }

    /// Records the next look of every row a pass looked at, in one transaction.
    fn write_looks(&self, rows: &[ReplicaRow]) -> Result<()> {
        if rows.is_empty() {
            return Ok(());
        }
        self.core
            .store
            .node()
            .write(WriterUse::StepRecords, |txn| {
                rows.iter().try_for_each(|row| txn.put_replica(row))
            })
            .context(StoreSnafu)
    }

    /// One claimed replica's step.
    fn step_replica(&self, sandbox: SandboxId, work: ReplicaWork, report: &mut ReplicaReport) {
        let tasks = &self.core.replica_tasks;
        let mut step = Step {
            tasks: &tasks.tasks,
            sandbox,
            again: false,
            rest: Some(REST),
        };
        let done = match work {
            ReplicaWork::Round => {
                let done = self.take_round(&sandbox, report);
                // A capture that left nothing to encode holds no place.
                let mut state = tasks.state.lock();
                if state.rounds.get(&sandbox) == Some(&None) {
                    state.rounds.remove(&sandbox);
                }
                drop(state);
                done
            }
            ReplicaWork::Call => self.drive_replica(&sandbox, report),
        };
        match done {
            Ok(()) => step.rest = None,
            Err(error) => tracing::warn!(%sandbox, %error, "a replica's step failed"),
        }
    }
}

#[cfg(test)]
#[path = "replica_tasks.test.rs"]
mod tests;
