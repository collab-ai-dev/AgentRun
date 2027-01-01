//! The pauses that the node makes by itself: at a sandbox's expiry, where its policy pauses it
//! then, and once it was idle for its time.
//!
//! The sweep finds what is due and goes on. A few threads make the pauses, the longest due first
//! and one for each sandbox: a guest prepares for its capture for as long as its hook takes, and
//! no other sandbox's end waits for it.

use std::collections::BTreeMap;
use std::sync::Arc;

use agentrun_identity::{OperationId, OwnPauseCause, SandboxId};
use agentrun_mounts::CaptureKind;
use agentrun_node_store::{ExpiryAction, NodeState, OperationPhase, SandboxEntry, WriterUse};
use agentrun_vmm_driver::Driver;
use ahash::AHashMap;
use parking_lot::{Condvar, Mutex};

use crate::background::guarded;
use crate::engine::{Engine, OwnPauseRetry, replay};
use crate::entry::end_run;
use crate::entry::pause::{prepare_pause, run_pause};
use crate::entry::sweep::backoff;
use crate::error::{EngineError, Result};
use crate::metrics::{BackgroundLoop, METRICS};

/// Why a sandbox pauses by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OwnWork {
    /// Its deadline passed, and its policy pauses it then.
    Expiry,
    /// Nobody used it for its idle time.
    Idle,
}

/// A sandbox that is to pause.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Due {
    /// Since when.
    pub(crate) at_ms: i64,
    pub(crate) sandbox: SandboxId,
    pub(crate) why: OwnWork,
}

/// How the own pauses since the last look ended.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct OwnEnds {
    /// Sandboxes paused.
    pub(crate) paused: usize,
    /// Pauses that failed, whose sandboxes run on.
    pub(crate) failed: usize,
    /// Expired sandboxes that were ended in the place of their pause.
    pub(crate) killed: usize,
}

/// The own pauses that wait for a thread and those that run.
#[derive(Debug, Default)]
pub(crate) struct OwnTasks {
    state: Mutex<OwnState>,
    /// A thread ended.
    ended: Condvar,
}

#[derive(Debug, Default)]
struct OwnState {
    /// What the last pass found due, the longest due first.
    waiting: BTreeMap<(i64, SandboxId), OwnWork>,
    /// The sandboxes that pause now, and since when each was due.
    running: AHashMap<SandboxId, i64>,
    threads: usize,
    ends: OwnEnds,
}

impl OwnTasks {
    /// Whether an own pause of `sandbox` runs.
    pub(crate) fn runs(&self, sandbox: &SandboxId) -> bool {
        self.state.lock().running.contains_key(sandbox)
    }

    /// Has `due` wait in the place of what the pass before found: a sandbox that was used since
    /// is not due any more. Answers how many threads the caller is to start, of which at most
    /// `most` run.
    fn replace(&self, due: Vec<Due>, most: usize) -> usize {
        let mut state = self.state.lock();
        let waiting = due
            .into_iter()
            .filter(|due| !state.running.contains_key(&due.sandbox))
            .map(|due| ((due.at_ms, due.sandbox), due.why))
            .collect::<BTreeMap<_, _>>();
        state.waiting = waiting;
        let wanted = state.waiting.len().min(most.saturating_sub(state.threads));
        state.threads += wanted;
        wanted
    }

    /// The next for a thread; none where the thread is to end, which this counts.
    fn next(&self) -> Option<Due> {
        let mut state = self.state.lock();
        let Some(((at_ms, sandbox), why)) = state.waiting.pop_first() else {
            self.thread_ends(&mut state);
            return None;
        };
        state.running.insert(sandbox, at_ms);
        Some(Due {
            at_ms,
            sandbox,
            why,
        })
    }

    fn thread_ends(&self, state: &mut OwnState) {
        state.threads -= 1;
        self.ended.notify_all();
    }

    /// A thread that did not start.
    fn unstarted(&self) {
        self.thread_ends(&mut self.state.lock());
    }

    /// The pause of `sandbox` ended as `ends` says.
    fn done(&self, sandbox: &SandboxId, ends: OwnEnds) {
        let mut state = self.state.lock();
        state.running.remove(sandbox);
        state.ends.paused += ends.paused;
        state.ends.failed += ends.failed;
        state.ends.killed += ends.killed;
    }

    /// Waits until no own pause waits or runs.
    pub(crate) fn wait_idle(&self) {
        let mut state = self.state.lock();
        while state.threads > 0 {
            self.ended.wait(&mut state);
        }
    }

    /// Starts no other, and waits for those that run.
    pub(crate) fn stop(&self) {
        self.state.lock().waiting.clear();
        self.wait_idle();
    }

    /// How the own pauses ended since the last call of this.
    pub(crate) fn take_ended(&self) -> OwnEnds {
        std::mem::take(&mut self.state.lock().ends)
    }

    /// Since when the longest due waits or runs.
    fn oldest(&self) -> Option<i64> {
        let state = self.state.lock();
        let waiting = state.waiting.keys().next().map(|(at_ms, _)| *at_ms);
        waiting
            .into_iter()
            .chain(state.running.values().copied())
            .min()
    }
}

/// The most attempts of a pause that are looked up in the journal after a restart.
const ATTEMPTS_LOOKED_AT: u32 = 64;

/// An idle sandbox that is to pause.
#[derive(Clone, Copy, Debug)]
struct IdlePause {
    /// When it went quiet, which names the pause.
    anchor: i64,
    /// Its idle timeout, in milliseconds.
    timeout_ms: i64,
    /// When its last session closed, zero for none.
    closed_ms: i64,
}

/// What one own pause did.
#[derive(Clone, Debug, PartialEq, Eq)]
enum OwnPause {
    Paused,
    /// The `before_checkpoint` hook aborted; at an expiry it may ask for a pause of the disks
    /// alone in place of the kill.
    HookAborted {
        disks_alone_at_expiry: bool,
    },
    /// The sandbox's mounts refused it, and its guest runs on: it is tried again.
    Refused {
        /// What the mounts said.
        reason: String,
    },
    /// Somebody came to it, and its guest runs on.
    UsedAgain,
    Failed,
}

impl<D: Driver + 'static> Engine<D> {
    /// The running sandboxes that are to pause because they are idle, those due for a retry
    /// included.
    pub(super) fn idle_sandboxes(&self, now: i64) -> Vec<Due> {
        let core = &self.core;
        let mut due = Vec::new();
        // Nobody can say that a sandbox is idle, and a pause without that may cut a session.
        if !core.sessions.answers() {
            return due;
        }
        for (sandbox, _, _) in core.live.sandboxes() {
            let Some(entry) = core.row(&sandbox) else {
                continue;
            };
            if entry.state != NodeState::Running
                || core.attempts.running(&sandbox)
                || core.own_tasks.runs(&sandbox)
            {
                continue;
            }
            // One past its deadline pauses whoever uses it, which nobody is asked.
            if entry.record.deadline_ms <= now && self.expiry_pauses(&entry, now) {
                continue;
            }
            if let Some(idle) = self.idle_pause_due(&entry, now) {
                due.push(Due {
                    at_ms: idle.anchor.saturating_add(idle.timeout_ms),
                    sandbox,
                    why: OwnWork::Idle,
                });
            }
        }
        due
    }

    /// Has the threads of the own pauses make those that are `due`, and none that the pass before
    /// found and this one did not.
    pub(super) fn start_own_pauses(&self, due: Vec<Due>, now: i64) {
        let tasks = &self.core.own_tasks;
        let threads = tasks.replace(due, self.core.settings.own_pauses_at_once.max(1));
        let overdue = tasks.oldest().map_or(0, |at_ms| now.saturating_sub(at_ms));
        METRICS.own_pause_overdue_seconds.set(overdue / 1_000);
        for _ in 0..threads {
            let engine = self.clone();
            let work = move || {
                let tasks = &engine.core.own_tasks;
                while let Some(due) = tasks.next() {
                    // One that panics is over, and its sandbox is due again at the next pass.
                    let ends = guarded(BackgroundLoop::OwnPause, || engine.make_own_pause(due));
                    tasks.done(&due.sandbox, ends.unwrap_or_default());
                }
            };
            let thread = std::thread::Builder::new().name("engine-own-pause".to_owned());
            if let Err(error) = thread.spawn(work) {
                tracing::warn!(%error, "a thread of the own pauses did not start");
                tasks.unstarted();
            }
        }
    }

    /// Pauses a sandbox that is due, unless that changed since. One whose lock another call holds
    /// is let be: the next pass finds it again.
    fn make_own_pause(&self, due: Due) -> OwnEnds {
        if self.core.check_alive().is_err() {
            return OwnEnds::default();
        }
        match due.why {
            OwnWork::Expiry => self.pause_expired(due.sandbox),
            OwnWork::Idle => self.pause_idle(due.sandbox),
        }
    }

    /// The pause of a sandbox past its deadline, or its end where that is what follows.
    fn pause_expired(&self, sandbox: SandboxId) -> OwnEnds {
        let core = &self.core;
        let mut ends = OwnEnds::default();
        // Asked before the lock is taken, and again under it: the guest may trim its disks for
        // seconds, in which the owner may have moved the deadline.
        let due = || {
            core.row(&sandbox)
                .filter(|row| self.expiry_pauses(row, core.now_ms()))
        };
        let Some(row) = due() else {
            return ends;
        };
        let deadline = row.record.deadline_ms;
        self.trim_before_own_pause(&row, OwnPauseCause::ExpiryPause, deadline);
        let Some(_lock) = core.locks.try_acquire(sandbox) else {
            return ends;
        };
        let Some(entry) = due() else {
            return ends;
        };
        let deadline = entry.record.deadline_ms;
        match self.own_pause(&entry, OwnPauseCause::ExpiryPause, deadline, None) {
            OwnPause::Paused => ends.paused = 1,
            OwnPause::Refused { reason } => {
                ends.failed = 1;
                let grace = core.settings.expiry_pause_grace.as_millis();
                let grace = i64::try_from(grace).unwrap_or(i64::MAX);
                if core.now_ms().saturating_sub(deadline) >= grace
                    && self.end_unpaused(&entry, &reason)
                {
                    ends.killed = 1;
                }
            }
            OwnPause::HookAborted {
                disks_alone_at_expiry,
            } => return self.after_hook_aborted(sandbox, disks_alone_at_expiry),
            OwnPause::Failed | OwnPause::UsedAgain => ends.failed = 1,
        }
        ends
    }

    /// What follows where the hook of an expired sandbox aborted its pause: the sandbox ends,
    /// unless the hook asks for a pause of the disks alone, which runs no hook. It ends too where
    /// that pause fails. The caller holds the lock.
    fn after_hook_aborted(&self, sandbox: SandboxId, disks_alone: bool) -> OwnEnds {
        let core = &self.core;
        let running = || {
            core.row(&sandbox)
                .filter(|row| row.state == NodeState::Running)
        };
        let mut ends = OwnEnds::default();
        if disks_alone && let Some(entry) = running() {
            let deadline = entry.record.deadline_ms;
            let paused = self.own_pause(&entry, OwnPauseCause::ExpiryDiskPause, deadline, None);
            if paused == OwnPause::Paused {
                ends.paused = 1;
                return ends;
            }
        }
        let Some(entry) = running() else {
            return ends;
        };
        // A failed fallback is not tried again: the kill ends it.
        core.own_pauses.lock().remove(&sandbox);
        let operation = OperationId::new_create();
        let why = Some("hook_aborted");
        match end_run(core, &entry, &operation, None, why, false) {
            Ok(_) => ends.killed = 1,
            Err(error) => {
                tracing::warn!(%sandbox, %error, "an expired run did not end; the next sweep retries");
            }
        }
        ends
    }

    /// The pause of a sandbox that is idle.
    fn pause_idle(&self, sandbox: SandboxId) -> OwnEnds {
        let core = &self.core;
        let mut ends = OwnEnds::default();
        let due = || {
            core.row(&sandbox)
                .filter(|entry| entry.state == NodeState::Running)
                .and_then(|entry| Some((self.idle_pause_due(&entry, core.now_ms())?, entry)))
        };
        let Some((idle, entry)) = due() else {
            return ends;
        };
        self.trim_before_own_pause(&entry, OwnPauseCause::AutoPause, idle.anchor);
        let Some(_lock) = core.locks.try_acquire(sandbox) else {
            return ends;
        };
        // Read again under the lock: the row may have changed since, and its guest may have been
        // trimmed for seconds, in which its owner came back.
        let Some((idle, entry)) = due() else {
            return ends;
        };
        let unused_since = Some(idle.closed_ms);
        match self.own_pause(&entry, OwnPauseCause::AutoPause, idle.anchor, unused_since) {
            OwnPause::Paused => ends.paused = 1,
            // Its idle time starts again with the end of the session.
            OwnPause::UsedAgain => {}
            OwnPause::Failed | OwnPause::Refused { .. } => ends.failed = 1,
            OwnPause::HookAborted { .. } => {
                // An idle sandbox whose hook aborts waits a whole idle timeout again.
                let failed_at_ms = core.now_ms();
                core.own_pauses.lock().insert(
                    sandbox,
                    OwnPauseRetry {
                        cause: OwnPauseCause::AutoPause,
                        anchor: failed_at_ms,
                        attempt: 0,
                        next_at_ms: failed_at_ms.saturating_add(idle.timeout_ms),
                        failed_at_ms,
                    },
                );
                ends.failed = 1;
            }
        }
        ends
    }

    /// Whether the running sandbox of `entry` is to pause now because it is idle. A sandbox that
    /// was used after a pause of it failed is idle from then on, and no attempt goes on.
    fn idle_pause_due(&self, entry: &SandboxEntry, now: i64) -> Option<IdlePause> {
        let core = &self.core;
        let sandbox = entry.sandbox_id;
        let timeout = match entry.record.lifecycle.idle_timeout_secs {
            Some(0) => None,
            None if core.settings.managed => None,
            secs => Some(secs.unwrap_or(core.settings.default_idle_secs)),
        };
        let retry = core.own_pauses.lock().get(&sandbox).copied();
        if retry.is_some_and(|retry| retry.cause != OwnPauseCause::AutoPause) {
            // An expiry's pause, which the pass over the expired tries again. A deadline that was
            // moved since leaves nothing to try.
            if entry.record.deadline_ms > now {
                core.own_pauses.lock().remove(&sandbox);
            }
            return None;
        }
        let closed = core.sessions.last_session_close_ms(sandbox).unwrap_or(0);
        let in_use = core.sessions.has_open_session(sandbox);
        let used_since = |retry: &OwnPauseRetry| {
            in_use || closed > retry.failed_at_ms || entry.updated_at_ms > retry.failed_at_ms
        };
        let retry = match retry {
            Some(retry) if timeout.is_none() || used_since(&retry) => {
                core.own_pauses.lock().remove(&sandbox);
                None
            }
            retry => retry,
        };
        let timeout_ms = i64::try_from(timeout?.saturating_mul(1_000)).unwrap_or(i64::MAX);
        if in_use || crate::entry::environment::restarts_unknown(entry, now) {
            return None;
        }
        let anchor = match retry {
            Some(retry) if retry.next_at_ms > now => return None,
            Some(retry) => retry.anchor,
            None => {
                let quiet_since = entry.updated_at_ms.max(closed).max(core.started_ms);
                if now.saturating_sub(quiet_since) < timeout_ms {
                    return None;
                }
                quiet_since
            }
        };
        // One whose mounts forbid a pause that nobody asked runs on.
        (core.mounts)
            .capturable(sandbox, CaptureKind::IdlePause)
            .ok()?;
        Some(IdlePause {
            anchor,
            timeout_ms,
            closed_ms: closed,
        })
    }

    /// Whether the sandbox of `row`, whose deadline passed, is to pause now, as far as can be seen
    /// without its lock.
    pub(super) fn expiry_pauses(&self, row: &SandboxEntry, now: i64) -> bool {
        let core = &self.core;
        let (sandbox, deadline) = (row.sandbox_id, row.record.deadline_ms);
        let retry = core.own_pauses.lock().get(&sandbox).copied();
        // One whose application is being replaced waits for the end of that.
        row.state == NodeState::Running
            && row.record.lifecycle.on_expiry == ExpiryAction::Pause
            && !crate::entry::environment::restarts_unknown(row, now)
            && !retry.is_some_and(|retry| retry.anchor == deadline && retry.next_at_ms > now)
            && core.gate.state(&sandbox).is_none()
            && !core.gate.in_inventory()
            && core
                .mounts
                .capturable(sandbox, CaptureKind::ExpiryPause)
                .is_ok()
    }

    /// Has the guest trim its disks for the node's own pause of `cause`, before its lock is taken.
    fn trim_before_own_pause(&self, entry: &SandboxEntry, cause: OwnPauseCause, anchor: i64) {
        let sandbox = entry.sandbox_id;
        let (operation, _) = self.own_operation(sandbox, cause, anchor);
        crate::entry::trim::trim_before_capture(&self.core, sandbox, operation);
    }

    /// The operation of the node's next pause of `sandbox` for `cause`, and which attempt it is.
    fn own_operation(
        &self,
        sandbox: SandboxId,
        cause: OwnPauseCause,
        anchor: i64,
    ) -> (OperationId, u32) {
        let held = self.core.own_pauses.lock().get(&sandbox).copied();
        let held = held.filter(|retry| retry.cause == cause && retry.anchor == anchor);
        let mut attempt = held.map_or(0, |retry| retry.attempt);
        let mut operation = OperationId::own_pause(sandbox, cause, anchor, attempt);
        // The process before this one may have made attempts of the same pause: one that failed
        // would answer its failure again and pause nothing.
        while held.is_none()
            && attempt < ATTEMPTS_LOOKED_AT
            && self.has_failed(&sandbox, &operation)
        {
            attempt += 1;
            operation = OperationId::own_pause(sandbox, cause, anchor, attempt);
        }
        (operation, attempt)
    }

    /// Pauses the running sandbox of `entry`, whose network slot is gone, under the caller's lock;
    /// whether it is paused.
    pub(super) fn pause_without_network(&self, entry: &Arc<SandboxEntry>) -> bool {
        let generation = i64::try_from(entry.record.execution_generation.0).unwrap_or(i64::MAX);
        self.own_pause(entry, OwnPauseCause::NetworkLost, generation, None) == OwnPause::Paused
    }

    /// Whether the journal holds `operation` as failed.
    fn has_failed(&self, sandbox: &SandboxId, operation: &OperationId) -> bool {
        (self.core.operation(sandbox, operation))
            .ok()
            .flatten()
            .is_some_and(|entry| entry.record.phase == OperationPhase::Failed)
    }

    /// A node's own pause of a running row, under the caller's lock: a local pause under an
    /// operation derived from its cause, its anchor and its attempt. A failure that leaves the VM
    /// running is tried again after 10 s, doubling to 300 s, without end. `unused_since_ms` is when
    /// the last session closed (zero for none) of one that pauses because nobody uses it: a
    /// session since then ends the pause before its guest stops.
    fn own_pause(
        &self,
        entry: &Arc<SandboxEntry>,
        cause: OwnPauseCause,
        anchor: i64,
        unused_since_ms: Option<i64>,
    ) -> OwnPause {
        let core = &self.core;
        let sandbox = entry.sandbox_id;
        let (operation, attempt) = self.own_operation(sandbox, cause, anchor);
        let outcome = (|| -> Result<()> {
            // An expiry whose pause kind keeps the disks alone pauses them alone; it carries
            // the row's archive as a memory pause does.
            let disks_alone = cause == OwnPauseCause::ExpiryDiskPause
                || (cause == OwnPauseCause::ExpiryPause
                    && entry.record.lifecycle.expiry_pause_kind.as_deref()
                        == Some(crate::entry::disk_pause::FILESYSTEM_ONLY));
            let plan = crate::entry::archive::row_plan(core, entry);
            let capture = match cause {
                OwnPauseCause::AutoPause | OwnPauseCause::NetworkLost => CaptureKind::IdlePause,
                _ => CaptureKind::ExpiryPause,
            };
            // A pause of the disks alone would lose a data disk that keeps versions, and a
            // refusal here would end the sandbox with all of them: the node pauses such a
            // sandbox to memory, where the disk stays.
            let disks_alone = disks_alone
                && crate::entry::versioned::keeps_the_disk(
                    entry,
                    CaptureKind::DiskPause,
                    plan.is_some(),
                )
                .is_ok();
            // The disk-only pause an expiry's abort falls back to runs no hook.
            let hook_timeout_ms = (cause == OwnPauseCause::ExpiryDiskPause).then_some(0);
            let mut run = prepare_pause(
                core,
                entry,
                capture,
                operation,
                None,
                false,
                hook_timeout_ms,
                true,
                plan,
                None,
            )?;
            run.unused_since_ms = unused_since_ms;
            if disks_alone {
                crate::entry::disk_pause::keep_disks_alone(&mut run)?;
            }
            let begun = core.journal(WriterUse::Step, &run.operation, None)?;
            if begun.is_replay() {
                replay(begun.entry())?;
                return Ok(());
            }
            run_pause(&self.core, entry, &run)?;
            Ok(())
        })();
        match outcome {
            Ok(()) => {
                core.own_pauses.lock().remove(&sandbox);
                OwnPause::Paused
            }
            Err(EngineError::HookAborted {
                disks_alone_at_expiry,
                ..
            }) => {
                core.own_pauses.lock().remove(&sandbox);
                OwnPause::HookAborted {
                    disks_alone_at_expiry,
                }
            }
            Err(EngineError::UsedAgain { .. }) => {
                core.own_pauses.lock().remove(&sandbox);
                tracing::debug!(%sandbox, "an idle sandbox is used again and does not pause");
                OwnPause::UsedAgain
            }
            Err(error) => {
                METRICS.own_pause_failures_total.inc();
                let still_running = core
                    .row(&sandbox)
                    .is_some_and(|row| row.state == NodeState::Running);
                if still_running {
                    let wait = backoff(
                        core.settings.own_pause_retry_first,
                        core.settings.own_pause_retry_max,
                        attempt,
                    );
                    tracing::warn!(%sandbox, %error, ?wait, "an own pause failed; it is tried again");
                    let failed_at_ms = core.now_ms();
                    let wait = i64::try_from(wait.as_millis()).unwrap_or(i64::MAX);
                    core.own_pauses.lock().insert(
                        sandbox,
                        OwnPauseRetry {
                            cause,
                            anchor,
                            attempt: attempt.saturating_add(1),
                            next_at_ms: failed_at_ms.saturating_add(wait),
                            failed_at_ms,
                        },
                    );
                } else {
                    core.own_pauses.lock().remove(&sandbox);
                    tracing::error!(%sandbox, %error, "an own pause lost its VM");
                }
                match error {
                    EngineError::NotCapturable { reason, .. } if still_running => {
                        OwnPause::Refused { reason }
                    }
                    _ => OwnPause::Failed,
                }
            }
        }
    }

    /// Ends an expired run that refuses the pause its expiry asks, for `reason`; answers whether
    /// it ended. The time it was asked for is over, and it would run on without end.
    pub(super) fn end_unpaused(&self, entry: &Arc<SandboxEntry>, reason: &str) -> bool {
        let core = &self.core;
        let sandbox = entry.sandbox_id;
        tracing::warn!(%sandbox, reason, "an expired sandbox cannot be paused: it is ended");
        core.own_pauses.lock().remove(&sandbox);
        let why = Some("expiry_pause_refused");
        let ended = end_run(core, entry, &OperationId::new_create(), None, why, false);
        ended
            .inspect_err(|error| {
                tracing::warn!(%sandbox, %error, "an expired run did not end; the next sweep retries");
            })
            .is_ok()
    }
}

#[cfg(test)]
#[path = "own_pauses.test.rs"]
mod tests;
