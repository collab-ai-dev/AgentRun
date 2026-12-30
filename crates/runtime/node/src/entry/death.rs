//! A VMM that exits. Every exit of a VMM a row holds releases the VMM's launch and what it kept
//! charged, and waits for no sandbox to do it: the operation that ended the VMM may hold its
//! sandbox for as long as it seals what the VMM wrote.
//!
//! It is a death only where the handle is filed and no operation holds it: a `running`,
//! `snapshotting` or `forking` row (or idle stock) that names the VMM ends its run, with
//! `oom_killed` where the VMM's cgroup leaf counts an OOM kill and `vmm_exited` otherwise. A row
//! that names another VMM, or that an operation moved on, is left as it is.

use std::time::{Duration, Instant};

use agentrun_identity::{OperationId, SandboxId};
use agentrun_node_store::NodeState;
use agentrun_vmm_driver::Driver;

use crate::engine::{Access, Engine, Exit};
use crate::entry::end_run;
use crate::metrics::{DeathReason, METRICS};

/// How long a judgment waits for one sandbox before it turns to the next.
const DEATH_PATIENCE: Duration = Duration::from_millis(20);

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
    pub fn handle_exit(&self, exit: Exit) {
        let core = &self.core;
        if core.check_alive().is_err() {
            return;
        }
        core.release_exit(&exit);
        core.release_outlived(&exit.backend_id);
        // Told whatever the row: the run may have ended and its row gone already.
        core.network
            .vmm_exited(exit.sandbox, exit.generation.0, exit.backend_id);
        // An operation that holds the handle ends the VM itself, or files the handle again and
        // asks then. A move's rounds do so at once.
        core.haste.exited(&exit.sandbox, exit.backend_id);
        if (core.live.filed(&exit.sandbox)).is_some_and(|(filed, _)| filed == exit.backend_id) {
            core.deaths.push(exit);
        }
    }

    /// Ends the run of a VMM that died, under its sandbox's lock.
    fn judge_exit(&self, exit: Exit) {
        let core = &self.core;
        let Some(entry) = core.row(&exit.sandbox) else {
            return;
        };
        let dies = matches!(
            entry.state,
            NodeState::Running | NodeState::Snapshotting | NodeState::Forking | NodeState::Warm
        );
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
        let (reason, label) = if oom {
            ("oom_killed", DeathReason::OomKilled)
        } else {
            ("vmm_exited", DeathReason::VmmExited)
        };
        tracing::warn!(
            sandbox = %exit.sandbox,
            backend_id = %exit.backend_id,
            status = %exit.status,
            reason,
            "a VMM exited; its run ends"
        );
        let operation = OperationId::new_create();
        let stock = entry.state == NodeState::Warm;
        match end_run(core, &entry, &operation, None, Some(reason), false) {
            Ok(_) => {
                METRICS.vmm_deaths_total.with(label).inc();
                if stock {
                    METRICS.warm_vmm_exits_total.inc();
                }
            }
            Err(error) => {
                tracing::error!(sandbox = %exit.sandbox, %error, "a dead VMM's run did not end");
            }
        }
    }
}
