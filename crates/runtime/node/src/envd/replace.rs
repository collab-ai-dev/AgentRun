//! The watch of the node's SDK daemons and the replacement of one that ended, a step at a time.
//!
//! ```text
//! exit -> close the route -> (the owner drained it) -> read the variables, start, initialize
//!      -> watch the new daemon -> open the route at the next epoch
//! ```
//!
//! - No step waits for another process inside a worker: the wait for the owner, and for a
//!   sandbox that is busy, is a due of its own.
//! - Without the owner's word that nothing is left on the closed route no daemon starts: a
//!   request of the old one could reach the new one before its initialization, while it takes
//!   any caller.
//! - The route opens in one commit under the sandbox's lock, which also checks that the run, the
//!   daemon and the variables are the ones the replacement worked with. Where only the variables
//!   moved on, the daemon is given them again; it is not started again.
//! - A row inside an operation that may end in the same run (a snapshot, a pause that a hook
//!   aborts, a resize) is passing: what is due of it is kept.

use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_identity::{ExecutionGeneration, OperationId, SandboxId};
use agentrun_node_store::{NodeState, SandboxEntry, WriterUse};
use agentrun_vmm_driver::Driver;

use super::watches::{Due, DueKind};
use super::{BringUp, Defaults, EnvdRun, bring_up, initialize_again, replacement_deadline};
use crate::engine::{Core, Engine};
use crate::entry::environment::{EnvironmentMark, mark_daemon, mark_of};
use crate::error::Result;
use crate::metrics::{EnvdClosed, EnvdPart, EnvdStart, EnvdTimed, METRICS};
use crate::subsystems::{EnvdSession, GuestTarget};

/// The bound of an attach to a daemon that is not watched: the connection and the attach.
const ATTACH_BOUND: Duration = Duration::from_secs(3);

/// How soon the owner's word on a closed route is looked for again, and the close stated again.
const DRAIN_LATE: Duration = Duration::from_secs(5);

/// The pauses before a busy sandbox is asked again: another call holds its lock.
const BUSY: (Duration, Duration) = (Duration::from_millis(20), Duration::from_millis(100));

/// The pauses before a passing row is looked at again.
const PASSING: (Duration, Duration) = (Duration::from_millis(100), Duration::from_secs(1));

/// How often a new daemon is given variables that moved on before it is left for later.
const ROUNDS: u32 = 3;

/// A new daemon that is up and watched, on its way to its open route.
#[derive(Clone, Debug)]
pub struct Finished {
    /// The run as the row records it, its route closed.
    closed: EnvdRun,
    /// The run with the new daemon.
    next: EnvdRun,
    /// The map the row named before the daemon's variables were read.
    mark: EnvironmentMark,
    /// The epoch and the revision of the variables the daemon was given.
    given: (String, u64),
    /// The daemon's watch.
    watch: u64,
    /// How often the variables had moved on.
    rounds: u32,
}

/// Whether a run runs now.
enum RunNow {
    /// It runs, and the node holds its VM.
    Serves,
    /// It is inside an operation that may end in the same run: look again.
    Passing,
    /// It ended, paused or was replaced: nothing is due of it any more.
    Over,
}

/// Whether the run of `generation` is the one `entry` runs, and `filed` says of which run the
/// node holds the VM.
fn run_now(
    entry: &SandboxEntry,
    generation: ExecutionGeneration,
    filed: Option<ExecutionGeneration>,
) -> RunNow {
    let recorded = entry.record.execution_generation;
    let same = recorded == generation;
    match entry.state {
        NodeState::Running if same && filed == Some(generation) => RunNow::Serves,
        // The handle is out: an operation holds it, or the recovery has not come to it yet.
        NodeState::Running | NodeState::Snapshotting | NodeState::Forking | NodeState::Pausing
            if same =>
        {
            RunNow::Passing
        }
        // A rollback names the run it starts from its first step, and the one before again
        // where it fails before it ended that.
        NodeState::RollingBack if generation.0.checked_add(1) == Some(recorded.0) => {
            RunNow::Passing
        }
        _ => RunNow::Over,
    }
}

/// How a commit of a daemon's run went.
#[derive(Debug, PartialEq, Eq)]
enum Committed {
    Done,
    /// Another call holds the sandbox.
    Busy,
    /// The row is inside an operation.
    Passing,
    /// The guest's variables are not the ones the daemon was given.
    Changed,
    /// The daemon's watch ended.
    Unwatched,
    /// The row's run of the daemon is another one than the commit is of.
    Moved,
    /// The sandbox's run is over.
    Over,
}

/// The row, the guest and the daemon's run that a due is of.
struct Look {
    entry: Arc<SandboxEntry>,
    target: GuestTarget,
    run: EnvdRun,
}

/// Holds `session` as the watch of its daemon; answers the watch's number.
fn watch_on<D: Driver + 'static>(
    core: &Core<D>,
    sandbox: SandboxId,
    generation: ExecutionGeneration,
    session: Box<dyn EnvdSession>,
) -> u64 {
    let watches = Arc::clone(&core.envd);
    let watch = watches.watching(sandbox, generation);
    session.watch(Box::new(move |end| {
        watches.ended(sandbox, generation, watch, end);
    }));
    watch
}

/// After a running commit of `entry`: a ready daemon is watched, on the `session` that brought
/// it up where there is one; a closed one is replaced.
pub(crate) fn after_running<D: Driver + 'static>(
    core: &Core<D>,
    entry: &SandboxEntry,
    session: Option<Box<dyn EnvdSession>>,
) {
    let Some(run) = EnvdRun::of(&entry.record) else {
        return;
    };
    let (sandbox, generation) = (entry.sandbox_id, entry.record.execution_generation);
    if !run.is_ready() {
        let reason = Some(EnvdClosed::NotUp);
        core.envd.closed(sandbox, generation, reason);
        core.envd.failed(sandbox, generation, DueKind::Replace);
        return;
    }
    core.envd.opened(sandbox, generation);
    match session {
        Some(session) => {
            core.envd.came_up(sandbox, generation);
            watch_on(core, sandbox, generation, session);
        }
        // It came out of the run's memory or was up before: no exit of it is an early one.
        None => core
            .envd
            .schedule(sandbox, generation, DueKind::Watch, Duration::ZERO),
    }
}

impl<D: Driver + 'static> Engine<D> {
    /// Takes the next daemon due, waiting up to `wait`, and serves it; answers whether one was.
    pub(crate) fn serve_envd(&self, wait: Duration) -> bool {
        match self.core.envd.next(wait) {
            // The sandbox is served until its due is given back, when this ends.
            Some(serving) => {
                self.envd_due(serving.due.clone());
                true
            }
            None => false,
        }
    }

    /// Makes due what every daemon of the node lacks: a watch, or a replacement where its route
    /// is closed. A restart of the control process held none of either.
    pub(crate) fn watch_envd_rows(&self) {
        for entry in self.core.store.live_rows() {
            self.recheck_envd(&entry);
        }
    }

    /// Makes due what the daemon of `entry`'s run lacks, unless the node watches it, or knows
    /// that something is due of it, already.
    pub(crate) fn recheck_envd(&self, entry: &SandboxEntry) {
        let envd = &self.core.envd;
        let (sandbox, generation) = (entry.sandbox_id, entry.record.execution_generation);
        let runs = matches!(
            entry.state,
            NodeState::Running | NodeState::Snapshotting | NodeState::Forking | NodeState::Pausing
        );
        let Some(run) = EnvdRun::of(&entry.record).filter(|_| runs) else {
            return;
        };
        if envd.knows(sandbox, generation) {
            return;
        }
        let kind = if run.is_ready() {
            DueKind::Watch
        } else {
            envd.closed(sandbox, generation, None);
            DueKind::Replace
        };
        envd.schedule(sandbox, generation, kind, Duration::ZERO);
    }

    /// Serves one due daemon.
    fn envd_due(&self, due: Due) {
        let core = &self.core;
        let (sandbox, generation) = (due.sandbox, due.generation);
        let Some(entry) = core.row(&sandbox) else {
            core.envd.forget(sandbox, generation);
            return;
        };
        let filed = core.live.filed(&sandbox);
        match run_now(&entry, generation, filed.map(|(_, of)| of)) {
            RunNow::Serves => {}
            RunNow::Passing => {
                core.envd.again(due, PASSING.0, PASSING.1);
                return;
            }
            RunNow::Over => {
                core.envd.forget(sandbox, generation);
                return;
            }
        }
        let target = filed.and_then(|(backend, of)| core.target(&entry, backend, of));
        let (Some(run), Some(target)) = (EnvdRun::of(&entry.record), target) else {
            core.envd.forget(sandbox, generation);
            return;
        };
        let look = Look { entry, target, run };
        match due.kind.clone() {
            DueKind::Watch if look.run.is_ready() => self.attach_envd(&due, &look),
            DueKind::Watch | DueKind::Replace => self.close_envd(due, &look),
            DueKind::Drain { epoch, since } => {
                if core.sessions.sdk_drained(sandbox, epoch) {
                    timed(EnvdPart::Drain, since.elapsed());
                    self.replace_envd(&due, &look);
                    return;
                }
                METRICS.envd_drains_late_total.inc();
                tracing::warn!(%sandbox, epoch, waited = ?since.elapsed(), "the owner has not said that the closed SDK route is drained: the daemon waits");
                core.sessions.state_again(sandbox);
                self.wait_for_drain(sandbox, generation, epoch, since);
            }
            DueKind::Commit(finished) => {
                self.open_envd(&due, &look, Finished::clone(&finished));
            }
        }
    }

    /// Attaches a watch to a ready daemon that has none.
    fn attach_envd(&self, due: &Due, look: &Look) {
        let core = &self.core;
        let (sandbox, generation) = (due.sandbox, due.generation);
        let Some(execution) = look.run.execution else {
            core.envd
                .schedule(sandbox, generation, DueKind::Replace, Duration::ZERO);
            return;
        };
        match attach(core, &look.target, execution) {
            Ok(Some(session)) => {
                watch_on(core, sandbox, generation, session);
            }
            // It ended while nobody watched: it is replaced at once, however young it was.
            Ok(None) => {
                let reason = Some(EnvdClosed::Gone);
                core.envd.closed(sandbox, generation, reason);
                core.envd
                    .schedule(sandbox, generation, DueKind::Replace, Duration::ZERO);
            }
            Err(error) => {
                tracing::debug!(%sandbox, %error, "the SDK daemon's watch did not attach");
                core.envd.failed(sandbox, generation, DueKind::Watch);
            }
        }
    }

    /// Closes the route of a daemon that ended, and waits for the owner's word on it.
    fn close_envd(&self, due: Due, look: &Look) {
        let core = &self.core;
        let (sandbox, generation) = (due.sandbox, due.generation);
        if look.run.is_ready() {
            let closed = look.run.closed();
            match self.commit_envd(sandbox, generation, &look.run, &closed, None) {
                Ok(Committed::Done) => {}
                Ok(Committed::Passing) => {
                    core.envd.again(due, PASSING.0, PASSING.1);
                    return;
                }
                Ok(Committed::Over) => {
                    core.envd.forget(sandbox, generation);
                    return;
                }
                // The next look reads the run that moved on.
                Ok(_) => {
                    core.envd.again(due, BUSY.0, BUSY.1);
                    return;
                }
                Err(error) => {
                    tracing::warn!(%sandbox, %error, "the SDK route was not closed");
                    core.envd.failed(sandbox, generation, DueKind::Replace);
                    return;
                }
            }
        }
        self.wait_for_drain(sandbox, generation, look.run.epoch, Instant::now());
    }

    /// Leaves the replacement until the owner says that nothing is left on the route closed at
    /// `epoch`. The due comes first, then the look: an answer in between makes the due ripe.
    fn wait_for_drain(
        &self,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
        epoch: u64,
        since: Instant,
    ) {
        let core = &self.core;
        let kind = DueKind::Drain { epoch, since };
        core.envd.schedule(sandbox, generation, kind, DRAIN_LATE);
        if core.sessions.sdk_drained(sandbox, epoch) {
            core.envd.drained(sandbox, epoch);
        }
    }

    /// Brings the next daemon up behind the closed, drained route.
    fn replace_envd(&self, due: &Due, look: &Look) {
        let core = &self.core;
        let (sandbox, generation) = (due.sandbox, due.generation);
        // Read before the guest's map: an update in between is then seen at the commit.
        let mark = mark_of(&look.entry.record);
        let mut next = look.run.clone();
        next.launch = next.launch.max(core.envd.last_launch(sandbox, generation));
        let brought = mark.and_then(|mark| {
            let up = bring_up(
                core.guest.as_ref(),
                &look.target,
                &mut next,
                &BringUp {
                    template: super::template_of(&look.entry.record),
                    defaults: Defaults::Held { complete: None },
                    start: EnvdStart::Replacement,
                    fresh: false,
                    deadline: replacement_deadline(),
                },
            )?;
            Ok((mark, up))
        });
        core.envd.launched(sandbox, generation, next.launch);
        match brought {
            Ok((mark, up)) => {
                // Watched before its route opens: its exit from here on is not missed.
                core.envd.came_up(sandbox, generation);
                let watch = watch_on(core, sandbox, generation, up.session);
                let finished = Finished {
                    closed: look.run.clone(),
                    next,
                    mark,
                    given: up.given.unwrap_or_default(),
                    watch,
                    rounds: 0,
                };
                self.open_envd(due, look, finished);
            }
            Err(error) => {
                tracing::warn!(%sandbox, %error, "the SDK daemon was not replaced: its route stays closed");
                // The next process keys its starts after the ones that failed here.
                let kept = look.run.kept_after(&next);
                if kept != look.run {
                    let _ = self.commit_envd(sandbox, generation, &look.run, &kept, None);
                }
                core.envd.failed(sandbox, generation, DueKind::Replace);
            }
        }
    }

    /// Opens the route of a new daemon, where nothing it was brought up with moved on.
    fn open_envd(&self, due: &Due, look: &Look, mut finished: Finished) {
        let core = &self.core;
        let (sandbox, generation) = (due.sandbox, due.generation);
        loop {
            let committed = self.commit_envd(
                sandbox,
                generation,
                &finished.closed,
                &finished.next,
                Some(&finished),
            );
            let pauses = match committed {
                Ok(Committed::Done) => {
                    if let Some(closed) = core.envd.opened(sandbox, generation) {
                        timed(EnvdPart::Outage, closed);
                    }
                    return;
                }
                Ok(Committed::Over) => {
                    core.envd.forget(sandbox, generation);
                    return;
                }
                Ok(Committed::Busy) => BUSY,
                Ok(Committed::Passing) => PASSING,
                Ok(Committed::Moved) => {
                    // Another writer owns the run: what it left is looked at afresh.
                    core.envd
                        .schedule(sandbox, generation, DueKind::Watch, Duration::ZERO);
                    return;
                }
                Ok(Committed::Unwatched) => {
                    // An exit made a replacement due, which stands over this commit.
                    if core.envd.replaces(sandbox, generation) {
                        return;
                    }
                    let execution = finished.next.execution.unwrap_or_default();
                    match attach(core, &look.target, execution) {
                        Ok(Some(session)) => {
                            finished.watch = watch_on(core, sandbox, generation, session);
                            continue;
                        }
                        Ok(None) => {
                            core.envd.schedule(
                                sandbox,
                                generation,
                                DueKind::Replace,
                                Duration::ZERO,
                            );
                            return;
                        }
                        Err(error) => {
                            tracing::debug!(%sandbox, %error, "a new SDK daemon's watch did not attach");
                            core.envd.failed(
                                sandbox,
                                generation,
                                DueKind::Commit(Arc::new(finished)),
                            );
                            return;
                        }
                    }
                }
                Ok(Committed::Changed) if finished.rounds < ROUNDS => {
                    finished.rounds += 1;
                    match self.give_variables(look, &mut finished) {
                        Ok(()) => continue,
                        Err(error) => {
                            tracing::warn!(%sandbox, %error, "a new SDK daemon did not take the changed environment: its route stays closed");
                        }
                    }
                    finished.rounds = 0;
                    let kind = DueKind::Commit(Arc::new(finished));
                    core.envd.failed(sandbox, generation, kind);
                    return;
                }
                Ok(Committed::Changed) => {
                    finished.rounds = 0;
                    let kind = DueKind::Commit(Arc::new(finished));
                    core.envd.failed(sandbox, generation, kind);
                    return;
                }
                Err(error) => {
                    tracing::warn!(%sandbox, %error, "a ready SDK daemon was not recorded");
                    let kind = DueKind::Commit(Arc::new(finished));
                    core.envd.failed(sandbox, generation, kind);
                    return;
                }
            };
            let due = due.of_kind(DueKind::Commit(Arc::new(finished)));
            core.envd.again(due, pauses.0, pauses.1);
            return;
        }
    }

    /// Gives the new daemon the variables the guest holds now.
    fn give_variables(&self, look: &Look, finished: &mut Finished) -> Result<()> {
        let core = &self.core;
        let row = core.row(&look.target.sandbox_id);
        let row = row.as_ref().unwrap_or(&look.entry);
        let mark = mark_of(&row.record)?;
        let given = initialize_again(
            core.guest.as_ref(),
            &look.target,
            &finished.next,
            replacement_deadline(),
        )?;
        (finished.mark, finished.given) = (mark, given);
        Ok(())
    }

    /// Commits `next` in place of `expected` in the row's run of a daemon, under the sandbox's
    /// lock; with `opening`, only while the daemon and the variables are the ones it names.
    fn commit_envd(
        &self,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
        expected: &EnvdRun,
        next: &EnvdRun,
        opening: Option<&Finished>,
    ) -> Result<Committed> {
        let core = &self.core;
        let Some(_lock) = core.locks.try_acquire(sandbox) else {
            return Ok(Committed::Busy);
        };
        let Some(current) = core.row(&sandbox) else {
            return Ok(Committed::Over);
        };
        match run_now(
            &current,
            generation,
            core.live.filed(&sandbox).map(|(_, of)| of),
        ) {
            RunNow::Serves => {}
            RunNow::Passing => return Ok(Committed::Passing),
            RunNow::Over => return Ok(Committed::Over),
        }
        if EnvdRun::of(&current.record).as_ref() != Some(expected) {
            return Ok(Committed::Moved);
        }
        if let Some(finished) = opening {
            if !core.envd.holds(sandbox, generation, finished.watch) {
                return Ok(Committed::Unwatched);
            }
            if finished.outdated(&mark_of(&current.record)?) {
                return Ok(Committed::Changed);
            }
        }
        let mut draft = current.to_draft();
        next.write(&mut draft.record)?;
        mark_daemon(&mut draft.record, next.is_ready())?;
        core.commit(
            &OperationId::new_create(),
            WriterUse::Step,
            sandbox,
            Some(draft),
            &[],
            None,
        )?;
        Ok(Committed::Done)
    }
}

impl Finished {
    /// Whether the row now names, by `mark`, another map than the daemon was given. The guest may
    /// be ahead of its row, where an update reached it and the row's commit failed: only another
    /// epoch, or a lower revision, says that what was read is not the row's map.
    fn outdated(&self, mark: &EnvironmentMark) -> bool {
        *mark != self.mark
            || mark
                .as_ref()
                .is_some_and(|(epoch, revision)| *epoch != self.given.0 || *revision > self.given.1)
    }
}

/// Records `took` as `phase` of a replacement.
fn timed(phase: EnvdPart, took: Duration) {
    let start = EnvdStart::Replacement;
    let labels = EnvdTimed { phase, start };
    METRICS
        .envd_phase_seconds
        .with(labels)
        .observe_duration(took);
}

/// A session attached to the daemon's `execution`; none where it ended.
fn attach<D: Driver + 'static>(
    core: &Core<D>,
    target: &GuestTarget,
    execution: u64,
) -> std::result::Result<Option<Box<dyn EnvdSession>>, crate::subsystems::GuestError> {
    let until = Instant::now() + ATTACH_BOUND;
    let mut session = core.guest.open_envd(target, ATTACH_BOUND)?;
    let runs = session.attach(execution, until.saturating_duration_since(Instant::now()))?;
    Ok(runs.then_some(session))
}

#[cfg(test)]
#[path = "replace.test.rs"]
mod tests;
