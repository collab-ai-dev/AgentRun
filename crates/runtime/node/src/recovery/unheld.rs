//! The rows whose recovery told nothing, and the VMMs that have no row.
//!
//! A restart judges each row by evidence. A call that failed is none: a VMM that writes its
//! guest's memory answers nobody meanwhile, a loaded host answers late, a store refuses a write
//! for a moment. The row then stays as the previous process left it, its sandbox gated
//! ([`GateState::Unheld`]) with its charge and its network, and its recovery is made again, whole,
//! on the sandbox's own clock, for as long as it takes. The rest of the node does not wait for it.
//!
//! No VMM leaves the recovery without an owner: each that the discovery found is held for its
//! row, waits with one that is recovered again, exits, or is unaccounted for, which closes the
//! admission until the sweep has ended it.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use agentrun_identity::{BackendId, OperationId, SandboxId};
use agentrun_launch::StartKind as PlanStart;
use agentrun_node_store::{OperationEntry, SandboxEntry, SandboxRole, StoreError, WriterUse};
use agentrun_vmm_driver::discovery::{DiscoveredVm, UnownedReason, UnownedVmm};
use agentrun_vmm_driver::{Driver, DriverError};
use ahash::AHashSet;
use parking_lot::Mutex;
use snafu::ResultExt;

use super::{Deferred, InventoryReport};
use crate::engine::{Access, Core, Engine, FenceReason, GateState, HeldBack, Intent, Phase};
use crate::entry::ended_draft;
use crate::error::{EngineError, HaltedSnafu, Result, StoreSnafu};
use crate::metrics::METRICS;
use crate::progress::RECOVERY;
use crate::recovery::finish::Unfinished;

/// The wait after the first failure of a step that the whole node waits for; it doubles to
/// [`LONGEST_NODE_WAIT`].
const FIRST_NODE_WAIT: Duration = Duration::from_secs(1);
const LONGEST_NODE_WAIT: Duration = Duration::from_secs(30);
/// How often such a wait looks whether the process stops.
const WAIT_SLICE: Duration = Duration::from_millis(50);

/// The sandboxes recovered again at once.
const PARALLEL: usize = 4;

/// The VMMs with no trustworthy claim, and why.
pub(super) type Unowned = HashMap<BackendId, UnownedReason>;

/// What the start found of one row.
pub(super) struct Evidence<'a> {
    /// The live VMMs whose claim names its sandbox.
    pub vmms: Vec<DiscoveredVm>,
    /// Its operations in flight.
    pub operations: Vec<OperationEntry>,
    pub unowned: &'a Unowned,
    /// Whether an earlier try found a VM of the sandbox.
    pub saw_a_vm: bool,
}

/// Whether `error` proves nothing of what was asked, so that another try may tell. Any other
/// error is an answer: a claim that names another run, a record that does not decode.
pub(super) fn tells_nothing(error: &EngineError) -> bool {
    match error {
        EngineError::Recovering { .. } => true,
        EngineError::Io { error, .. } => error.kind() != std::io::ErrorKind::NotFound,
        EngineError::Store { source, .. } => {
            !source.is_corrupt()
                && matches!(
                    source,
                    StoreError::Sqlite { .. } | StoreError::Degraded { .. } | StoreError::Io { .. }
                )
        }
        EngineError::Driver { source, .. } => match source {
            DriverError::Failed { .. }
            | DriverError::Io { .. }
            | DriverError::TimedOut { .. }
            | DriverError::Backend { .. } => true,
            DriverError::Unsupported { .. }
            | DriverError::StaleEndpoint { .. }
            | DriverError::Description { .. }
            | DriverError::AdoptionRefused { .. }
            | DriverError::CpuTemplate { .. } => false,
        },
        _ => false,
    }
}

/// Refuses to judge a row by the VMM it names where that one could not be looked at.
pub(super) fn in_doubt(
    sandbox: SandboxId,
    backend: BackendId,
    reason: &UnownedReason,
) -> Result<()> {
    match reason {
        UnownedReason::InDoubt(why) => Err(EngineError::recovering(format!(
            "sandbox {sandbox}: its VMM {backend} could not be looked at: {why}"
        ))),
        _ => Ok(()),
    }
}

impl<D: Driver + 'static> Engine<D> {
    /// Makes `step`, which the whole recovery waits for, until it tells: a failure that proves
    /// nothing is waited out, 1 s doubling to 30 s, for as long as it takes. A node that gave up
    /// would run on with no sandbox reachable.
    pub(super) fn until_it_tells<R>(&self, what: &str, step: impl Fn() -> Result<R>) -> Result<R> {
        let core = &self.core;
        let mut wait = FIRST_NODE_WAIT;
        loop {
            core.progress.moved(RECOVERY, what);
            let error = match step() {
                Err(error) if tells_nothing(&error) => error,
                told => return told,
            };
            METRICS.recovery_waits_total.inc();
            tracing::warn!(%error, ?wait, "the recovery cannot {what}; it is tried again");
            core.progress.moved(RECOVERY, format!("waits to {what}"));
            let until = Instant::now() + wait;
            while Instant::now() < until {
                core.check_alive()?;
                if core.recovery_stopped.load(Ordering::Acquire) {
                    return HaltedSnafu.fail();
                }
                std::thread::sleep(WAIT_SLICE.min(until.saturating_duration_since(Instant::now())));
            }
            wait = (wait * 2).min(LONGEST_NODE_WAIT);
        }
    }

    /// Recovers one row, or gates its sandbox for another try where a call told nothing. A row
    /// whose evidence contradicts itself is quarantined.
    pub(super) fn recover_or_put_off(
        &self,
        entry: &Arc<SandboxEntry>,
        evidence: Evidence<'_>,
        report: &mut InventoryReport,
        deferred: &mut Vec<Deferred>,
    ) {
        let core = &self.core;
        let sandbox = entry.sandbox_id;
        let before = core.gate.held_back(&sandbox).unwrap_or_default();
        let after = HeldBack {
            tries: before.tries,
            saw_a_vm: evidence.saw_a_vm || !evidence.vmms.is_empty(),
        };
        let build = entry.record.role == Some(SandboxRole::Build);
        let recovered = if build {
            self.end_build_row(entry, evidence, report)
        } else {
            self.recover_row(entry, evidence, report, deferred)
        };
        let recovered = match recovered {
            Err(error) if !tells_nothing(&error) => {
                tracing::error!(%sandbox, %error, "a row's recovery failed; it is quarantined");
                self.quarantine(entry, entry.record.backend_id, None, report)
            }
            told => told,
        };
        match recovered {
            // What it owes now has a gate of its own.
            Ok(()) => {
                core.gate.settled(&sandbox, GateState::Unheld);
            }
            Err(error) => {
                report.unheld += 1;
                let why = error.to_string();
                let wait = core.gate.hold_back(sandbox, after, Instant::now(), why);
                tracing::warn!(%sandbox, state = %entry.state, tries = after.tries + 1, ?wait, %error, "a row's recovery told nothing; it is made again");
            }
        }
    }

    /// Recovers the sandboxes again whose recovery told nothing and that are due; answers how
    /// many of them the node knows about now.
    pub fn recover_unheld(&self) -> usize {
        self.recover_unheld_at(Instant::now())
    }

    pub(crate) fn recover_unheld_at(&self, now: Instant) -> usize {
        let core = &self.core;
        if *core.phase.lock() == Phase::Inventory || core.check_alive().is_err() {
            return 0;
        }
        let due: Vec<SandboxId> = core
            .gate
            .due(GateState::Unheld, now)
            .into_iter()
            .filter(|sandbox| (core.gate).begin_try(sandbox, GateState::Unheld, Instant::now()))
            .collect();
        if due.is_empty() {
            return 0;
        }
        // One look for all of them: it reads each VMM's files once.
        let found = match core.driver.discover() {
            Ok(found) => found,
            Err(error) => {
                for sandbox in due {
                    let why = format!("the VMMs could not be listed: {error}");
                    core.gate
                        .put_off(sandbox, GateState::Unheld, Instant::now(), why);
                }
                return 0;
            }
        };
        let unowned: Unowned = (found.unowned.into_iter())
            .map(|vmm| (vmm.backend_id, vmm.reason))
            .collect();
        let mut owned: HashMap<SandboxId, Vec<DiscoveredVm>> = HashMap::new();
        for vm in found.owned {
            let sandbox = vm.manifest.owner_lease.sandbox_id;
            owned.entry(sandbox).or_default().push(vm);
        }
        let workers = PARALLEL.min(due.len());
        let work: Vec<_> = (due.into_iter())
            .map(|sandbox| (sandbox, owned.remove(&sandbox).unwrap_or_default()))
            .collect();
        let (work, told) = (Mutex::new(work), Mutex::new(0));
        std::thread::scope(|scope| {
            for _ in 0..workers {
                scope.spawn(|| {
                    loop {
                        let next = work.lock().pop();
                        let Some((sandbox, vmms)) = next else {
                            return;
                        };
                        if self.recover_again(sandbox, vmms, &unowned) {
                            *told.lock() += 1;
                        }
                    }
                });
            }
        });
        told.into_inner()
    }

    /// Recovers one sandbox again, and gives it what the start gave the others after their
    /// recovery. Answers whether the node knows about it now.
    fn recover_again(
        &self,
        sandbox: SandboxId,
        vmms: Vec<DiscoveredVm>,
        unowned: &Unowned,
    ) -> bool {
        let core = &self.core;
        let Ok(_lock) = core.lock(sandbox, Access::Recovery) else {
            return false;
        };
        // A kill may have ended it while this try waited for the lock.
        let Some(before) = core.gate.held_back(&sandbox) else {
            return true;
        };
        let Some(entry) = core.row(&sandbox) else {
            core.gate.open(&sandbox);
            return true;
        };
        let operations = match core.open_operations(sandbox) {
            Ok(operations) => operations,
            Err(error) => {
                let why = error.to_string();
                core.gate
                    .put_off(sandbox, GateState::Unheld, Instant::now(), why);
                return false;
            }
        };
        let evidence = Evidence {
            vmms,
            operations,
            unowned,
            saw_a_vm: before.saw_a_vm,
        };
        let mut report = InventoryReport::default();
        let mut deferred = Vec::new();
        self.recover_or_put_off(&entry, evidence, &mut report, &mut deferred);
        if core.gate.state(&sandbox) == Some(GateState::Unheld) {
            return false;
        }
        if let Some((backend, _)) = core.live.filed(&sandbox) {
            self.plan_survivor(sandbox, backend);
        }
        if let Some(row) = core.row(&sandbox) {
            self.recheck_envd(&row);
        }
        // The guest that a cut left stopped runs again before anything asks it.
        self.mend_cuts_of(Some(sandbox));
        if deferred.is_empty() {
            self.resume_stopped_cuts_of(Some(sandbox));
        }
        self.leave(deferred, &mut report);
        self.restock(sandbox);
        tracing::info!(%sandbox, tries = before.tries + 1, ?report, "a sandbox that the restart could not judge is recovered");
        true
    }

    /// Leaves each piece of work to be finished beside the serving. A policy update is settled at
    /// once: it asks the kernel alone, and what the network plane is told next hangs on it.
    pub(super) fn leave(&self, deferred: Vec<Deferred>, report: &mut InventoryReport) {
        for work in deferred {
            if matches!(work, Deferred::PolicyUpdate(..)) {
                self.run_deferred(work, report);
            } else {
                self.core.leave_unfinished(Unfinished::Owed(work));
            }
        }
    }

    /// Ends each VMM of `unowned` that no file and no row names: a start that was cut off before
    /// it named it. Answers those left, with why nobody owns them.
    pub(super) fn end_nameless(
        &self,
        unowned: Vec<UnownedVmm>,
        report: &mut InventoryReport,
    ) -> Unowned {
        let named = self.named_vmms();
        let mut left = Unowned::new();
        for vmm in unowned {
            let backend = vmm.backend_id;
            if vmm.reason == UnownedReason::NoManifest && !named.contains(&backend) {
                match self.core.driver.end_nameless(backend) {
                    Ok(()) => {
                        report.nameless_ended += 1;
                        continue;
                    }
                    Err(error) => {
                        tracing::warn!(%backend, %error, "a VMM that a start left unnamed did not end; the sweep ends it");
                    }
                }
            }
            left.insert(backend, vmm.reason);
        }
        if report.nameless_ended > 0 {
            METRICS
                .nameless_vmms_ended_total
                .add(u64::try_from(report.nameless_ended).unwrap_or(u64::MAX));
            tracing::warn!(
                ended = report.nameless_ended,
                "ended the VMMs that a start left before it named them"
            );
        }
        left
    }

    /// The VMMs that a live row names.
    pub(super) fn named_vmms(&self) -> AHashSet<BackendId> {
        (self.core.store.live_rows().iter())
            .filter_map(|row| row.record.backend_id)
            .collect()
    }

    /// Ends a discovered VMM, whatever its API and its guest say; true proves that no VM of it
    /// runs.
    pub(super) fn end_found(&self, vm: &DiscoveredVm, operation: OperationId) -> bool {
        let core = &self.core;
        let sandbox = vm.manifest.owner_lease.sandbox_id;
        // The handle that an earlier try of the same VMM left.
        let filed = (core.live.filed(&sandbox))
            .filter(|(backend, _)| *backend == vm.backend_id)
            .and_then(|_| core.live.take(&sandbox));
        let Some(live) = filed.or_else(|| self.adopt_to_end(vm)) else {
            return false;
        };
        match core.end_vm(operation, live) {
            Ok(()) => {
                core.ended_vmms.lock().insert(vm.backend_id);
                true
            }
            Err((_, error)) => {
                tracing::warn!(%sandbox, backend = %vm.backend_id, %error, "a VMM that is to end does not");
                false
            }
        }
    }

    /// Holds a discovered VMM for a call that ends it, whatever its API and its guest say;
    /// whether it is held.
    pub(super) fn hold_to_end(&self, vm: &DiscoveredVm) -> bool {
        let core = &self.core;
        let sandbox = vm.manifest.owner_lease.sandbox_id;
        if (core.live.filed(&sandbox)).is_some_and(|(backend, _)| backend == vm.backend_id) {
            return true;
        }
        let Some(live) = self.adopt_to_end(vm) else {
            return false;
        };
        core.launched_adopted(sandbox, live.generation, &live.vm);
        core.file(sandbox, live);
        true
    }

    /// Records a kill that the store refused before the restart; whether it is recorded. Where
    /// `exiting` is a VMM of the sandbox that did not end, the run's charge stays with it. What
    /// is not recorded here the sweep records.
    pub(super) fn record_kill(
        &self,
        entry: &SandboxEntry,
        kill: OperationId,
        exiting: Option<BackendId>,
    ) -> bool {
        let core = &self.core;
        let sandbox = entry.sandbox_id;
        let recorded = ended_draft(entry, None, true, core.now_ms()).and_then(|mut draft| {
            crate::entry::ended::state_end(core, &mut draft, Some(kill));
            let intent = exiting.map(|exiting| Intent {
                admission: None,
                exiting: Some(exiting),
            });
            core.commit(&kill, WriterUse::Step, sandbox, Some(draft), &[], intent)
        });
        if let Err(error) = recorded {
            tracing::warn!(%sandbox, %error, "an unrecorded kill is not recorded yet; the sweep records it");
            return false;
        }
        if let Err(error) = core.unrecorded.forget(&sandbox) {
            tracing::warn!(%sandbox, %error, "a recorded kill's file was not removed");
        }
        core.gate.kill_recorded(&sandbox);
        true
    }

    /// Plans the launch of a VMM that survived its control process again; false where the ledger
    /// has no room for it, which closes the admission until the sweep plans it.
    pub(super) fn plan_survivor(&self, sandbox: SandboxId, backend: BackendId) -> bool {
        let core = &self.core;
        let Some(entry) = core.row(&sandbox) else {
            return true;
        };
        // A try before may have planned it.
        if core
            .live
            .with_launch(&backend, |launch| launch.lease.is_some())
            != Some(false)
        {
            return true;
        }
        let start = if entry.record.start.kind == agentrun_node_store::StartKind::Restore {
            PlanStart::Restore
        } else {
            PlanStart::Boot
        };
        match core.plan_launch(start, entry.record.size.mem_mib()) {
            Ok(lease) => {
                core.live
                    .with_launch(&backend, |launch| launch.lease = Some(lease));
                true
            }
            Err(refusal) => {
                tracing::warn!(%sandbox, %refusal, "a surviving launch cannot be planned again");
                core.unreserved.lock().insert(sandbox);
                core.fence.close(FenceReason::Unreserved);
                false
            }
        }
    }

    /// Checks that each VMM of `discovered` has an owner, and calls the others unaccounted for.
    pub(super) fn name_the_rest(
        &self,
        discovered: &[(BackendId, Option<SandboxId>)],
        report: &mut InventoryReport,
    ) {
        let core = &self.core;
        let named = self.named_vmms();
        let ended = std::mem::take(&mut *core.ended_vmms.lock());
        for (backend, sandbox) in discovered {
            let owned = ended.contains(backend)
                || named.contains(backend)
                || core.unaccounted.lock().contains(backend)
                || sandbox.is_some_and(|sandbox| {
                    (core.live.filed(&sandbox)).is_some_and(|(held, _)| held == *backend)
                        || core.gate.state(&sandbox) == Some(GateState::Unheld)
                })
                || core.live.with_launch(backend, |_| ()).is_some()
                || core.with_book(|book| book.exiting(backend)).is_some();
            if !owned {
                tracing::error!(%backend, ?sandbox, "the recovery left a VMM with no owner; it is unaccounted for");
                core.unaccounted.lock().insert(*backend);
                report.unaccounted += 1;
            }
        }
    }
}

impl<D: Driver + 'static> Core<D> {
    /// The operations of a sandbox that are in flight, the open rows of its disk versions apart.
    fn open_operations(&self, sandbox: SandboxId) -> Result<Vec<OperationEntry>> {
        let open = self
            .store
            .shard_for(&sandbox)
            .journal()
            .in_flight()
            .context(StoreSnafu)?;
        Ok(open
            .into_iter()
            .filter(|operation| {
                operation.record.sandbox_id == sandbox
                    && operation.record.kind != agentrun_node_store::OperationKind::DiskVersion
            })
            .collect())
    }

    /// The VMM `backend` is gone: nobody has to account for it, and what it kept charged goes
    /// back.
    pub(crate) fn account_for(&self, backend: BackendId) {
        self.unaccounted.lock().remove(&backend);
        self.with_book(|book| book.release_exited(backend));
    }

    /// Whether the recovery of a sandbox told nothing yet: its VMM may run, and only the
    /// recovery, or a kill, decides about it.
    pub(crate) fn is_unheld(&self, sandbox: &SandboxId) -> bool {
        self.gate.state(sandbox) == Some(GateState::Unheld)
    }
}

#[cfg(test)]
#[path = "unheld.test.rs"]
mod tests;
