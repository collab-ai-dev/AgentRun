//! A VMM that exits. Every exit of a VMM a row holds releases the VMM's launch and what it kept
//! charged, and waits for no sandbox to do it: the operation that ended the VMM may hold its
//! sandbox for as long as it seals what the VMM wrote.
//!
//! It is a death only where the handle is filed and no operation holds it: a `running`,
//! `snapshotting` or `forking` row (or idle stock) that names the VMM ends its run, with
//! `oom_killed` where the VMM's cgroup leaf counts an OOM kill, `backing_lost` where a backing its
//! guest read through had ended, and `vmm_exited` otherwise. A row that names another VMM, or that
//! an operation moved on, is left as it is.
//!
//! A death that the store does not take is kept with its reason and asked of it again each second:
//! the VMM's handle is gone by then, so nothing else would end the run. Behind it, the sweep ends a
//! row that runs, with no VMM and nobody at work on it, in two sweeps in a row.

use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_identity::{BackendId, OperationId, SandboxId};
use agentrun_node_store::{NodeState, SandboxEntry};
use agentrun_vmm_driver::Driver;
use ahash::{AHashMap, AHashSet};

use crate::engine::{Access, Engine, Exit};
use crate::entry::end_run;
use crate::metrics::{DeathReason, METRICS};

/// How long a judgment waits for one sandbox before it turns to the next.
const DEATH_PATIENCE: Duration = Duration::from_millis(20);

/// How long a death that the store refused waits before it is asked again.
const RECORD_PAUSE: Duration = Duration::from_secs(1);

/// A VMM's death whose end the store did not take.
#[derive(Clone, Copy, Debug)]
pub(crate) struct UnrecordedDeath {
    backend: BackendId,
    reason: DeathReason,
    due: Instant,
}

/// Why a keeper ends a run.
pub const BACKING_LOST: &str = "backing_lost";

impl<D: Driver + 'static> Engine<D> {
    /// A keeper's verdict: the memory or disk backing the run of `sandbox` at `execution` read
    /// through ended, or stopped answering while its remote process served. A `running` row
    /// of that run ends with `backing_lost`; the keeper takes the VM's handle before the kill,
    /// so its exit is not a death. Answers whether a run ended; a row that moved on, or names
    /// another run, is left as it is. A run whose row does not run yet (a start or a restore
    /// holds its lock) is left at once, not waited for: a later pass judges it once it runs.
    pub fn end_lost_backing(
        &self,
        sandbox: SandboxId,
        execution: u64,
    ) -> crate::error::Result<bool> {
        let core = &self.core;
        core.check_alive()?;
        let runs = |entry: &agentrun_node_store::SandboxEntry| {
            entry.state == NodeState::Running && entry.record.execution_generation.0 == execution
        };
        if !core.row(&sandbox).is_some_and(|entry| runs(&entry)) {
            return Ok(false);
        }
        let _lock = core.lock(sandbox, Access::Recovery)?;
        let Some(entry) = core.row(&sandbox) else {
            return Ok(false);
        };
        if !runs(&entry) {
            return Ok(false);
        }
        tracing::warn!(%sandbox, execution, "a backing was lost; its run ends");
        let operation = OperationId::new_create();
        end_run(core, &entry, &operation, None, Some(BACKING_LOST), false)?;
        METRICS
            .vmm_deaths_total
            .with(DeathReason::BackingLost)
            .inc();
        Ok(true)
    }

    /// Handles every exit queued now, with its judgment; answers how many it handled.
    pub fn run_chores(&self) -> usize {
        let exits = self.core.chores.take_all();
        let count = exits.len();
        for exit in exits {
            self.handle_exit(exit);
        }
        for exit in self.core.deaths.take_all() {
            if let Ok(_lock) = self.core.lock(exit.sandbox, Access::Recovery) {
                self.judge_exit(exit);
            }
        }
        count
    }

    /// Judges the next exit that may be a death, waiting up to `wait` for one. One whose sandbox
    /// an operation holds goes behind the others.
    pub(crate) fn judge_next(&self, wait: Duration) {
        let core = &self.core;
        let Some(exit) = core.deaths.next(wait) else {
            return;
        };
        match core.lock_until(
            exit.sandbox,
            Access::Recovery,
            Instant::now() + DEATH_PATIENCE,
        ) {
            Ok(Some(_lock)) => self.judge_exit(exit),
            Ok(None) => core.deaths.push(exit),
            // The engine ended: the next process finds the VMM gone.
            Err(_) => {}
        }
    }

    /// Handles one exit: releases the VMM's launch, and leaves the judgment of a death to the
    /// threads that wait for a sandbox. It waits for none itself.
    pub fn handle_exit(&self, mut exit: Exit) {
        let core = &self.core;
        if core.check_alive().is_err() {
            return;
        }
        let is_filed =
            || (core.live.filed(&exit.sandbox)).is_some_and(|(filed, _)| filed == exit.backend_id);
        // A VMM whose guest reads through an ended backing may exit before a keeper hears of the
        // end. Asked before the release, with which the backing's records go.
        let backing_ended =
            is_filed() && (core.assembly).backing_ended(exit.sandbox, exit.generation);
        core.release_exit(&exit);
        core.release_outlived(&exit.backend_id);
        // Told whatever the row: the run may have ended and its row gone already.
        core.network
            .vmm_exited(exit.sandbox, exit.generation.0, exit.backend_id);
        // An operation that holds the handle ends the VM itself, or files the handle again and
        // asks then. A move's rounds do so at once.
        core.haste.exited(&exit.sandbox, exit.backend_id);
        if is_filed() {
            exit.backing_ended = backing_ended;
            core.deaths.push(exit);
        }
    }

    /// Ends the run of a VMM that died, under its sandbox's lock.
    fn judge_exit(&self, exit: Exit) {
        let core = &self.core;
        let Some(entry) = core.row(&exit.sandbox) else {
            return;
        };
        let dies = may_die(entry.state);
        let filed = core.live.filed(&exit.sandbox).map(|(backend, _)| backend);
        if !dies
            || entry.record.backend_id != Some(exit.backend_id)
            || filed != Some(exit.backend_id)
        {
            return;
        }
        let oom = core
            .live
            .with(&exit.sandbox, |live| core.driver.vm_oom_kills(&live.vm))
            .flatten()
            .unwrap_or(0)
            > 0;
        let reason = if oom {
            DeathReason::OomKilled
        } else if exit.backing_ended {
            DeathReason::BackingLost
        } else {
            DeathReason::VmmExited
        };
        tracing::warn!(
            sandbox = %exit.sandbox,
            backend_id = %exit.backend_id,
            status = %exit.status,
            reason = end_reason(reason),
            "a VMM exited; its run ends"
        );
        self.end_dead(&entry, exit.backend_id, reason);
    }

    /// Ends the run of `entry`, whose VMM is dead, under its sandbox's lock. One that does not end
    /// is remembered, and asked again.
    fn end_dead(&self, entry: &Arc<SandboxEntry>, backend: BackendId, reason: DeathReason) -> bool {
        let core = &self.core;
        let sandbox = entry.sandbox_id;
        let stock = entry.state == NodeState::Warm;
        let operation = OperationId::new_create();
        let text = Some(end_reason(reason));
        match end_run(core, entry, &operation, None, text, false) {
            Ok(_) => {
                core.unrecorded_deaths.lock().remove(&sandbox);
                METRICS.vmm_deaths_total.with(reason).inc();
                if stock {
                    METRICS.warm_vmm_exits_total.inc();
                }
                true
            }
            Err(error) => {
                let death = UnrecordedDeath {
                    backend,
                    reason,
                    due: Instant::now() + RECORD_PAUSE,
                };
                let known = core.unrecorded_deaths.lock().insert(sandbox, death);
                if known.is_none() {
                    tracing::error!(%sandbox, %error, "a dead VMM's run did not end; it is asked again each second");
                }
                false
            }
        }
    }

    /// Asks the store again for each remembered death that is due at `now`; answers how many ended.
    /// A sandbox that an operation holds waits for the next call.
    pub(crate) fn record_deaths(&self, now: Instant) -> usize {
        let core = &self.core;
        let due: Vec<_> = {
            let deaths = core.unrecorded_deaths.lock();
            let due = deaths.iter().filter(|(_, death)| death.due <= now);
            due.map(|(sandbox, death)| (*sandbox, *death)).collect()
        };
        let mut ended = 0;
        for (sandbox, death) in due {
            let Some(_lock) = core.locks.try_acquire(sandbox) else {
                continue;
            };
            let row = core.row(&sandbox).filter(|entry| {
                may_die(entry.state) && entry.record.backend_id == Some(death.backend)
            });
            // A kill that ended it meanwhile, or that the store refused too, records its end.
            let Some(entry) = row.filter(|_| !core.gate.has_unrecorded_kill(&sandbox)) else {
                core.unrecorded_deaths.lock().remove(&sandbox);
                continue;
            };
            ended += usize::from(self.end_dead(&entry, death.backend, death.reason));
        }
        ended
    }

    /// Ends each running row that has no VMM and nobody at work on it in this sweep and in the one
    /// before it: a run whose VMM's exit was never judged. A VMM of it that is found alive is no such
    /// run, and is told of.
    pub(crate) fn end_runs_without_vmm(&self) -> usize {
        let core = &self.core;
        let mut suspects = AHashMap::new();
        for entry in core.store.live_rows() {
            let sandbox = entry.sandbox_id;
            if entry.state == NodeState::Running
                && let Some(backend) = entry.record.backend_id
                && core.live.filed(&sandbox).is_none()
                && core.gate.state(&sandbox).is_none()
                && !core.gate.has_unrecorded_kill(&sandbox)
                && !core.attempts.running(&sandbox)
                && !core.unrecorded_deaths.lock().contains_key(&sandbox)
                && core.locks.try_acquire(sandbox).is_some()
            {
                suspects.insert(sandbox, backend);
            }
        }
        let before = std::mem::replace(&mut *core.without_vmm.lock(), suspects.clone());
        suspects.retain(|sandbox, backend| before.get(sandbox) == Some(backend));
        if suspects.is_empty() {
            return 0;
        }
        let found = match core.driver.discover() {
            Ok(found) => found,
            Err(error) => {
                tracing::warn!(%error, "discovery failed; the rows with no VMM wait for the next sweep");
                return 0;
            }
        };
        let owned = found.owned.iter().map(|vm| vm.backend_id);
        let alive: AHashSet<_> = owned
            .chain(found.unowned.iter().map(|vm| vm.backend_id))
            .collect();
        let mut ended = 0;
        for (sandbox, backend) in suspects {
            if alive.contains(&backend) {
                tracing::error!(%sandbox, %backend, "a running sandbox's VMM lives and the node holds no handle of it");
                continue;
            }
            let Some(_lock) = core.locks.try_acquire(sandbox) else {
                continue;
            };
            let row = core.row(&sandbox).filter(|entry| {
                entry.state == NodeState::Running
                    && entry.record.backend_id == Some(backend)
                    && core.live.filed(&sandbox).is_none()
            });
            let Some(entry) = row else { continue };
            tracing::error!(%sandbox, %backend, "a running sandbox has no VMM; its run ends");
            METRICS.runs_without_vmm_total.inc();
            ended += usize::from(self.end_dead(&entry, backend, DeathReason::VmmExited));
        }
        ended
    }
}

/// Whether the exit of the VMM of a row in `state` is a death.
fn may_die(state: NodeState) -> bool {
    matches!(
        state,
        NodeState::Running | NodeState::Snapshotting | NodeState::Forking | NodeState::Warm
    )
}

/// The end reason of a run whose VMM died.
fn end_reason(reason: DeathReason) -> &'static str {
    match reason {
        DeathReason::OomKilled => "oom_killed",
        DeathReason::VmmExited => "vmm_exited",
        DeathReason::BackingLost => BACKING_LOST,
    }
}

#[cfg(test)]
#[path = "death.test.rs"]
mod tests;
