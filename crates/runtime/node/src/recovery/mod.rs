//! Restart and adoption: a restarted control process rebuilds its view from the node store and
//! the live VMMs, and ends no sandbox a caller was answered about.
//!
//! Inventory reads the unrecorded kills, discovers the live VMMs, adopts each whose owner claim
//! verifies and names its row's sandbox, tenant and execution generation, finishes or unwinds
//! every operation a crash interrupted by the evidence each row gives, holds the VMMs no row
//! accounts for, and rebuilds the launch ledger. A sandbox of role `build` is ended instead,
//! since the restart forgot its build. The captures that must run again run next, under recovery
//! access. The settling phase then asks every adopted guest whether it is usable; only an answer
//! that proves it unusable quarantines. The node serves once every guest answered once or the
//! settling deadline passed. The interrupted resumes and rollbacks are finished beside that
//! ([`finish`]): their guests need the mount ledger and the egress workers.

pub(crate) mod finish;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use agentrun_error::{Disposition, ErrorExt, InternalCode};
use agentrun_identity::{
    BackendId, ExecutionGeneration, ExecutionId, OperationId, SandboxId, SemanticDigest, Tenancy,
};
use agentrun_launch::StartKind as PlanStart;
use agentrun_node_store::{
    CancelEnd, CancelRecord, NodeState, OperationEntry, OperationPhase, RestoreAttempt,
    SandboxEntry, SandboxRole, WriterUse,
};
use agentrun_vmm_driver::discovery::{AdoptionExpectation, DiscoveredVm, remove_run_dir};
use agentrun_vmm_driver::{Capture, CaptureForm, Driver, MemoryForm, Vm};
use snafu::ResultExt;

use crate::clock::after_secs;
use crate::engine::{
    Access, Core, Engine, ErrorRecord, FenceReason, GateState, LiveVm, OperationRequest, Phase,
    StartGuard, advance, applied, failed, next_generation,
};
use crate::entry::capture::{Captured, remove_checkpoint, sealed_on_disk, unmake_checkpoint};
use crate::entry::pause::{
    PauseRun, commit_pause, end_recorded, record_pause, release_servers, run_pause,
};
use crate::entry::resume::{OwnRestore, restore_own};
use crate::entry::snapshot::{SnapshotRun, run_snapshot, seal_snapshot};
use crate::entry::{end_run, ended_draft};
use crate::error::{EngineError, Result, StoreSnafu};
use crate::recovery::finish::Unfinished;
use crate::restore::describe;
use crate::subsystems::{CancelFlag, GuestError};

/// What inventory found and did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InventoryReport {
    /// VMMs adopted for their rows.
    pub adopted: usize,
    /// Rows quarantined.
    pub quarantined: usize,
    /// Runs ended: interrupted creates, finished kills, unrecorded kills.
    pub ended: usize,
    /// Captures sealed from what a crash left on disk.
    pub sealed: usize,
    /// Captures and restores run again.
    pub rerun: usize,
    /// Interrupted resumes and rollbacks left to be finished beside the serving.
    pub unfinished: usize,
    /// Of those, the runs already committed on their adopted VM.
    pub finalized: usize,
    /// VMMs no row accounts for.
    pub unaccounted: usize,
    /// Launches that could not be planned again.
    pub unreserved: usize,
    /// Run directories of VMMs that are gone, removed.
    pub gone_removed: usize,
    /// What the delta roots held that no live process and no live run owns, removed: chain
    /// directories, holds whose owner is gone, pins and partial folds.
    pub deltas_swept: usize,
    /// Operations whose sandbox is gone, recorded.
    pub orphan_operations: usize,
    /// The flat memory catalog's reconcile.
    pub flat_memory: crate::flat::ReconcileReport,
}

/// What the settling phase found.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SettleReport {
    /// Guests that answered.
    pub answered: usize,
    /// Guests that disqualified themselves: quarantined.
    pub disqualified: usize,
    /// Guests still unanswered: they stay gated and are asked again.
    pub unanswered: usize,
}

/// Work that runs after inventory, under recovery access.
enum Deferred {
    Pause(Arc<SandboxEntry>, PauseRun),
    Snapshot(Arc<SandboxEntry>, SnapshotRun),
    /// A guest that a move held stopped and that was on its way back to running.
    GoesBack(Arc<SandboxEntry>),
    Resize(Arc<SandboxEntry>, OperationEntry),
    /// A live network policy update, settled by the kernel's evidence.
    PolicyUpdate(Arc<SandboxEntry>, OperationEntry),
}

impl<D: Driver + 'static> Engine<D> {
    /// Recovers and settles: inventory, the work it left, the interrupted resumes, then the
    /// settling phase within the settling deadline. The node serves afterwards. A node with a
    /// mount plane to reconcile runs the steps itself, and its background loops finish the
    /// resumes.
    pub fn start(&self) -> Result<(InventoryReport, SettleReport)> {
        let mut inventory = self.recover()?;
        let finished = self.finish_resumes();
        inventory.finalized += finished.finalized;
        inventory.rerun += finished.rerun;
        let settled = self.settle(self.core.settings.settle_deadline);
        Ok((inventory, settled))
    }

    /// Takes inventory. Every route but health is refused meanwhile; afterwards the node is in the
    /// settling phase with admission still closed (`recovering`).
    pub fn recover(&self) -> Result<InventoryReport> {
        let core = &self.core;
        core.check_alive()?;
        *core.phase.lock() = Phase::Inventory;
        core.fence.close(FenceReason::Recovering);
        core.gate.begin_inventory();
        core.recovered.store(false, Ordering::Release);
        core.unfinished.lock().clear();
        let mut report = InventoryReport::default();
        // What each row's start admitted of its mounts, before a capture or a resume reads it.
        for entry in core.store.live_rows() {
            if let Some(mounts) = crate::entry::slots::mounts_of(&entry) {
                core.mounts.restore(entry.sandbox_id, &mounts);
            }
        }
        let deferred = self.inventory(&mut report)?;
        // The flat memory catalog is rebuilt from its files once every adopted execution took
        // the lease of the image it maps, and before anything is offered, built or evicted.
        report.flat_memory = core.flat.reconcile();
        // Attachments of a sandbox whose row ended or went while nothing tore them down.
        for sandbox in core.mounts.holders() {
            let orphaned = core
                .row(&sandbox)
                .is_none_or(|entry| entry.state == NodeState::Ended);
            if orphaned {
                match core.mounts.release(sandbox) {
                    Ok(()) => {
                        tracing::info!(%sandbox, "an orphaned sandbox's mounts were torn down")
                    }
                    Err(error) => {
                        tracing::warn!(%sandbox, %error, "an orphaned sandbox's mounts were not torn down")
                    }
                }
            }
        }
        core.gate.end_inventory();
        *core.phase.lock() = Phase::Settling;
        // Every row is known now, and its VM filed: what each SDK daemon lacks is due.
        self.watch_envd_rows();
        for work in deferred {
            self.run_deferred(work, &mut report);
        }
        self.name_archives();
        // A guest a frozen cut left paused or frozen answers no settling ask.
        self.mend_cuts();
        // After the open rows and the frozen cuts: a guest that a cut of two disks left
        // stopped runs again, before anything asks it.
        let ran = self.resume_stopped_cuts();
        if ran > 0 {
            tracing::info!(ran, "guests that a cut of two disks left stopped run again");
        }
        self.rebuild_stock();
        let restated = crate::entry::admit::reconcile_admissions(core);
        if restated > 0 {
            tracing::info!(restated, "open admissions told to the network plane again");
        }
        // Once every admission stands as recorded, a spent mark epoch is retired.
        crate::entry::epoch::retire_at_start(core, crate::entry::epoch::RETIRED_WAIT);
        crate::entry::network_mend::owe_at_start(core);
        report.unfinished = core.unfinished.lock().len();
        // Every step above read the admissions and rows as the previous process left them.
        core.recovered.store(true, Ordering::Release);
        tracing::info!(?report, "inventory ended");
        Ok(report)
    }

    fn inventory(&self, report: &mut InventoryReport) -> Result<Vec<Deferred>> {
        let core = &self.core;
        if let Err(error) = core.driver.reclaim_pool_leftovers()
            && error.disposition() != Disposition::NotApplied
        {
            tracing::warn!(%error, "pool stock a previous process left was not reclaimed");
        }
        let found = self.discover()?;
        for gone in &found.gone {
            if remove_run_dir(&gone.run_dir).is_ok() {
                report.gone_removed += 1;
            }
        }
        // Before anything restores, captures or pins: what a gone VMM or a crashed capture
        // left in the delta roots belongs to no one now.
        report.deltas_swept = self.sweep_delta_roots(&found);
        self.core.leave_old_imports();
        let mut owned: HashMap<SandboxId, Vec<DiscoveredVm>> = HashMap::new();
        for vm in found.owned {
            owned
                .entry(vm.manifest.owner_lease.sandbox_id)
                .or_default()
                .push(vm);
        }
        self.end_open_restores()?;
        let unowned: Vec<BackendId> = found.unowned.iter().map(|vm| vm.backend_id).collect();
        let mut in_flight: HashMap<SandboxId, Vec<OperationEntry>> = HashMap::new();
        for shard in core.store.shards() {
            for operation in shard.journal().in_flight().context(StoreSnafu)? {
                // The open row of a disk version is settled by what its store has, before
                // anything else looks at the sandbox: it stops no other step, and no row with
                // it open is taken for a sandbox with two operations.
                if operation.record.kind == agentrun_node_store::OperationKind::DiskVersion {
                    if let Err(error) = self.settle_version_row(&operation) {
                        tracing::warn!(sandbox = %operation.record.sandbox_id, operation = %operation.operation_id, %error, "the open row of a disk version is not settled; the next start asks again");
                    }
                    continue;
                }
                in_flight
                    .entry(operation.record.sandbox_id)
                    .or_default()
                    .push(operation);
            }
        }

        // Unrecorded kills are read before any evidence rule: the kill stands.
        let kills = std::mem::take(&mut *core.unrecorded_at_start.lock());
        let mut killed: std::collections::HashSet<SandboxId> = std::collections::HashSet::new();
        for kill in kills {
            let sandbox = kill.sandbox_id;
            killed.insert(sandbox);
            for vm in owned.remove(&sandbox).unwrap_or_default() {
                if let Some(live) = self.adopt(&vm, vm.manifest.owner_lease.generation) {
                    let _ = core.end_vm(kill.operation_id, live);
                }
            }
            if let Some(entry) = core.row(&sandbox) {
                let mut draft = ended_draft(&entry, None, true, core.now_ms())?;
                crate::entry::ended::state_end(core, &mut draft, Some(kill.operation_id));
                if core
                    .commit(
                        &kill.operation_id,
                        WriterUse::Step,
                        sandbox,
                        Some(draft),
                        &[],
                        None,
                    )
                    .is_ok()
                {
                    report.ended += 1;
                    let _ = core.unrecorded.forget(&sandbox);
                    core.gate.kill_recorded(&sandbox);
                }
            }
        }

        let mut deferred = Vec::new();
        for entry in core.store.live_rows() {
            let sandbox = entry.sandbox_id;
            if killed.contains(&sandbox) {
                continue;
            }
            let vmms = owned.remove(&sandbox).unwrap_or_default();
            let operations = in_flight.remove(&sandbox).unwrap_or_default();
            if entry.record.role == Some(SandboxRole::Build) {
                if let Err(error) = self.end_build_row(&entry, vmms, operations, &unowned, report) {
                    tracing::error!(%sandbox, %error, "a build sandbox did not end; it is quarantined");
                    let _ = self.quarantine(&entry, entry.record.backend_id, None, report);
                }
                continue;
            }
            if let Err(error) =
                self.recover_row(&entry, vmms, operations, &unowned, report, &mut deferred)
            {
                tracing::error!(%sandbox, %error, "a row's recovery failed; it is quarantined");
                let _ = self.quarantine(&entry, entry.record.backend_id, None, report);
            }
        }

        // VMMs of no live row: one generation behind an ended row is ended again; any other is
        // held as unaccounted until the sweep ends it.
        for (sandbox, vmms) in owned {
            let ended = core.row_any(&sandbox).ok().flatten();
            for vm in vmms {
                let claim = vm.manifest.owner_lease.generation;
                let behind = ended.as_ref().is_some_and(|row| {
                    row.state == NodeState::Ended
                        && claim.checked_add(1) == Some(row.record.execution_generation.0)
                });
                if behind
                    && let Some(live) = self.adopt(&vm, claim)
                    && core.end_vm(OperationId::new_create(), live).is_ok()
                {
                    continue;
                }
                core.unaccounted.lock().insert(vm.backend_id);
                report.unaccounted += 1;
            }
        }
        for backend in unowned {
            let named = core
                .store
                .live_rows()
                .iter()
                .any(|row| row.record.backend_id == Some(backend));
            if !named {
                core.unaccounted.lock().insert(backend);
                report.unaccounted += 1;
            }
        }
        if !core.unaccounted.lock().is_empty() {
            core.fence.close(FenceReason::Unaccounted);
        }

        // Operations whose sandbox is gone.
        for (_, operations) in in_flight {
            for operation in operations {
                let record = failed(
                    &operation.to_draft(),
                    Disposition::Indeterminate,
                    &ErrorRecord::new(
                        agentrun_error::InternalCode::Ambiguous,
                        "the operation's sandbox is gone",
                        true,
                    ),
                    core.now_ms(),
                )?;
                core.commit(
                    &operation.operation_id,
                    WriterUse::Step,
                    operation.record.sandbox_id,
                    None,
                    &[record],
                    None,
                )?;
                report.orphan_operations += 1;
            }
        }

        // The launch ledger from the surviving executions.
        for (sandbox, backend, _) in core.live.sandboxes() {
            let Some(entry) = core.row(&sandbox) else {
                continue;
            };
            let start = if entry.record.start.kind == agentrun_node_store::StartKind::Restore {
                PlanStart::Restore
            } else {
                PlanStart::Boot
            };
            match core.plan_launch(start, entry.record.size.mem_mib()) {
                Ok(lease) => {
                    core.live
                        .with_launch(&backend, |launch| launch.lease = Some(lease));
                }
                Err(refusal) => {
                    tracing::warn!(%sandbox, %refusal, "a surviving launch cannot be planned again");
                    core.unreserved.lock().insert(sandbox);
                    report.unreserved += 1;
                }
            }
        }
        if !core.unreserved.lock().is_empty() {
            core.fence.close(FenceReason::Unreserved);
        }
        Ok(deferred)
    }

    /// Sweeps each delta root as the driver's start does: every pin and partial fold, each
    /// hold whose owner is gone, and each chain directory that no live VMM process and no live
    /// run owns. A process's directory lives while the discovery found its VMM, owned or not, or
    /// its run directory stands, or while a pause of its run is not decided; a run's
    /// `<sandbox>.g<generation>` while a discovered VMM claims its sandbox, or while that is the
    /// run its row is at: a paused row has none, its disks are in its checkpoint's hold. A name
    /// of neither form is kept. Answers how many went.
    fn sweep_delta_roots(&self, found: &agentrun_vmm_driver::discovery::Discovery) -> usize {
        let core = &self.core;
        let run_dirs = core
            .settings
            .system_dir
            .join(agentrun_vmm_driver::jail::run_dir::VMS_DIR);
        let claimed: std::collections::HashSet<SandboxId> = found
            .owned
            .iter()
            .map(|vm| vm.manifest.owner_lease.sandbox_id)
            .collect();
        // A VMM the discovery found is alive whatever its run directory reads now: its
        // directory holds the deltas it writes.
        let running: std::collections::HashSet<BackendId> = found
            .owned
            .iter()
            .map(|vm| vm.backend_id)
            .chain(found.unowned.iter().map(|vmm| vmm.backend_id))
            .collect();
        // The disks of a pause that was cut short are in the directory of its VMM alone until its
        // checkpoint holds them, also where the VMM is gone. The row's recovery removes it.
        let pausing: std::collections::HashSet<BackendId> = core
            .store
            .live_rows()
            .iter()
            .filter(|row| matches!(row.state, NodeState::Pausing | NodeState::Quarantined))
            .filter_map(|row| row.record.backend_id)
            .collect();
        let lives = |name: &str| {
            if let Ok(backend) = name.parse::<BackendId>() {
                return running.contains(&backend)
                    || pausing.contains(&backend)
                    || run_dirs.join(name).exists();
            }
            match run_of_name(name) {
                Some((sandbox, generation)) => {
                    claimed.contains(&sandbox)
                        || core.row(&sandbox).is_some_and(|entry| {
                            generation >= entry.record.execution_generation
                                && !matches!(
                                    entry.state,
                                    NodeState::Ended | NodeState::Paused | NodeState::Archiving
                                )
                        })
                }
                None => true,
            }
        };
        let mut swept = 0;
        for root in core.shards.roots() {
            let report = agentrun_chains::recovery::sweep_at_start(root, lives);
            let count = report.vms.len()
                + report.holds.len()
                + report.pins.len()
                + report.partial_folds.len();
            if count > 0 || !report.temporaries.is_empty() {
                tracing::info!(
                    root = %root.path().display(),
                    vms = report.vms.len(),
                    holds = report.holds.len(),
                    pins = report.pins.len(),
                    partial_folds = report.partial_folds.len(),
                    temporaries = report.temporaries.len(),
                    "removed the deltas a previous process left"
                );
            }
            for reason in &report.failed {
                tracing::warn!(
                    root = %root.path().display(),
                    reason,
                    "the sweep of the start left a name behind and went on; the next start asks again"
                );
            }
            swept += count;
        }
        swept
    }

    /// Discovers the live VMMs, retrying a discovery that fails retryably, 1 s doubling to 30 s.
    fn discover(&self) -> Result<agentrun_vmm_driver::discovery::Discovery> {
        let core = &self.core;
        let mut wait = Duration::from_secs(1);
        let mut tries = 0;
        loop {
            match core.driver.discover() {
                Ok(found) => return Ok(found),
                Err(error) if error.retry_after().is_some() && tries < 8 => {
                    tracing::warn!(%error, ?wait, "discovery failed; it is asked again");
                    std::thread::sleep(wait);
                    wait = (wait * 2).min(core.settings.discovery_retry_max);
                    tries += 1;
                }
                Err(error) => {
                    return Err(EngineError::Driver {
                        operation: "discover",
                        source: error,
                        location: snafu::location!(),
                    });
                }
            }
        }
    }

    /// Adopts a discovered VMM at the claim's generation; none where the driver refuses.
    fn adopt(&self, vm: &DiscoveredVm, generation: u64) -> Option<LiveVm<D::Vm>> {
        let claim = &vm.manifest.owner_lease;
        crate::kp::kp_ad1(&claim.sandbox_id);
        let expect = AdoptionExpectation {
            sandbox_id: claim.sandbox_id,
            tenant: claim.tenant,
            generation,
            io_engine: None,
            track_dirty_pages: None,
            vmm_uid: None,
        };
        match self.core.driver.adopt(vm, &expect) {
            Ok(adopted) => Some(LiveVm {
                backend_id: adopted.backend_id(),
                generation: ExecutionGeneration(generation),
                vm: adopted,
            }),
            Err(error) => {
                tracing::warn!(backend_id = %vm.backend_id, %error, "a VMM is not adopted");
                None
            }
        }
    }

    /// Files an adopted VMM for its row and watches its exit.
    fn hold(&self, sandbox: SandboxId, live: LiveVm<D::Vm>, report: &mut InventoryReport) {
        self.core
            .launched_adopted(sandbox, live.generation, &live.vm);
        self.core.live.file(sandbox, live);
        report.adopted += 1;
    }

    /// [`Engine::hold`] for a VMM whose exit is watched already, its sandbox gated until the work
    /// that its row left ran.
    fn file_adopted(&self, sandbox: SandboxId, live: LiveVm<D::Vm>, report: &mut InventoryReport) {
        self.core.live.file(sandbox, live);
        self.core.gate.gate(sandbox, GateState::Unsettled);
        report.adopted += 1;
    }

    /// Removes what was laid out for the run of `entry`, whose VMM a previous process saw the last
    /// of: its row has its checkpoint now.
    fn release_layout(&self, entry: &SandboxEntry) {
        let Some(backend) = entry.record.backend_id else {
            return;
        };
        if let Err(error) = self.core.assembly.release(entry.sandbox_id, backend) {
            tracing::warn!(sandbox = %entry.sandbox_id, %backend, %error, "the layout of a paused run whose VMM is gone was not released");
        }
    }

    /// Runs the guest of an adopted VM again that a previous process left in the middle of a
    /// capture into `directory`, or its staging directory: a stopped guest answers nothing that
    /// the capture's steps ask it, and its disks may be sealed. One that cannot be given back
    /// quarantines the row.
    fn give_back_stopped(
        &self,
        entry: &Arc<SandboxEntry>,
        operation: OperationId,
        directory: &Path,
        staging: &Path,
    ) -> Result<()> {
        let core = &self.core;
        let sandbox = entry.sandbox_id;
        let dir = if directory.exists() {
            directory
        } else {
            staging
        };
        unmake_checkpoint(core, dir);
        let Some((given, generation)) = core.live.with(&sandbox, |live| {
            (
                core.driver.resume_stopped(operation, &live.vm, dir),
                live.generation,
            )
        }) else {
            return Err(EngineError::recovering(format!(
                "sandbox {sandbox}: the node does not hold its VM"
            )));
        };
        given.map_err(|source| EngineError::Driver {
            operation: "resume a stopped capture",
            source,
            location: snafu::location!(),
        })?;
        if let Err(error) = core.assembly.ran_again(sandbox, generation) {
            // The guest runs; its next capture finds no open writer and is refused.
            tracing::warn!(%sandbox, %error, "no memory writer stands for the next capture");
        }
        if let Err(error) = remove_checkpoint(core, operation, dir) {
            tracing::warn!(%sandbox, %error, "the files of an interrupted capture stay for the sweep");
        }
        Ok(())
    }

    /// The evidence of one row, by its state.
    fn recover_row(
        &self,
        entry: &Arc<SandboxEntry>,
        vmms: Vec<DiscoveredVm>,
        operations: Vec<OperationEntry>,
        unowned: &[BackendId],
        report: &mut InventoryReport,
        deferred: &mut Vec<Deferred>,
    ) -> Result<()> {
        let core = &self.core;
        let sandbox = entry.sandbox_id;
        let generation = entry.record.execution_generation.0;
        if operations.len() > 1 || vmms.len() > 1 {
            let backend = vmms.first().map(|vm| vm.backend_id);
            for vm in &vmms {
                core.unaccounted.lock().insert(vm.backend_id);
            }
            return self.quarantine(entry, backend, operations.first(), report);
        }
        let operation = operations.into_iter().next();
        let request = match &operation {
            Some(operation) => match OperationRequest::of(operation) {
                Ok(request) => Some(request),
                Err(_) => {
                    return self.quarantine(
                        entry,
                        entry.record.backend_id,
                        Some(operation),
                        report,
                    );
                }
            },
            None => None,
        };
        let vm = vmms.into_iter().next();
        // A live VMM the row names that no trustworthy claim owns quarantines it.
        if vm.is_none()
            && let Some(backend) = entry.record.backend_id
            && unowned.contains(&backend)
        {
            return self.quarantine(entry, Some(backend), operation.as_ref(), report);
        }
        match entry.state {
            NodeState::Creating | NodeState::Restoring => {
                self.end_interrupted_create(entry, vm, report)
            }
            NodeState::Warm => {
                match vm.filter(|vm| vm.manifest.owner_lease.generation == generation) {
                    // Stock whose egress is withheld holds no admission, which alone names a
                    // run's slot once a process was killed: a take would give its guest a slot
                    // its VMM is not on.
                    Some(vm)
                        if crate::entry::admit::binding_of(entry).is_some()
                            && core.network.lost_slot(sandbox, generation) =>
                    {
                        self.end_stock(entry, &vm, report)
                    }
                    Some(vm) => {
                        if let Some(live) = self.adopt(&vm, generation) {
                            self.hold(sandbox, live, report);
                            core.gate.gate(sandbox, GateState::Unsettled);
                            Ok(())
                        } else {
                            self.quarantine(entry, Some(vm.backend_id), None, report)
                        }
                    }
                    None => {
                        core.store
                            .shard_for(&sandbox)
                            .write(WriterUse::Step, |txn| txn.delete_row(&sandbox))
                            .context(StoreSnafu)?;
                        report.ended += 1;
                        Ok(())
                    }
                }
            }
            NodeState::Running => {
                let adopted = vm
                    .filter(|vm| vm.manifest.owner_lease.generation == generation)
                    .and_then(|vm| self.adopt(&vm, generation));
                let Some(live) = adopted else {
                    return self.quarantine(
                        entry,
                        entry.record.backend_id,
                        operation.as_ref(),
                        report,
                    );
                };
                self.hold(sandbox, live, report);
                core.gate.gate(sandbox, GateState::Unsettled);
                if entry.record.runs_again {
                    // Its guest was on its way back from a move: whatever else the row left
                    // waits for a guest that runs.
                    if let Some(operation) = &operation {
                        self.fail_operation(operation, Disposition::NotApplied)?;
                    }
                    deferred.push(Deferred::GoesBack(Arc::clone(entry)));
                    return Ok(());
                }
                match (request, operation) {
                    (Some(OperationRequest::Pause { .. }), Some(operation)) => {
                        deferred.push(Deferred::Pause(
                            Arc::clone(entry),
                            PauseRun::of(&operation)?,
                        ));
                    }
                    (Some(OperationRequest::Resize { .. }), Some(operation)) => {
                        deferred.push(Deferred::Resize(Arc::clone(entry), operation));
                    }
                    (Some(OperationRequest::NetworkPolicy { .. }), Some(operation)) => {
                        deferred.push(Deferred::PolicyUpdate(Arc::clone(entry), operation));
                    }
                    (Some(_), Some(operation)) => {
                        self.fail_operation(&operation, Disposition::Indeterminate)?;
                    }
                    _ => {}
                }
                Ok(())
            }
            NodeState::Pausing => {
                let (Some(OperationRequest::Pause { .. }), Some(operation)) = (request, operation)
                else {
                    return self.quarantine(entry, entry.record.backend_id, None, report);
                };
                let run = PauseRun::of(&operation)?;
                let adopted = vm
                    .filter(|vm| vm.manifest.owner_lease.generation == generation)
                    .and_then(|vm| self.adopt(&vm, generation));
                if let Some(live) = &adopted {
                    core.launched_adopted(sandbox, live.generation, &live.vm);
                }
                if sealed_on_disk(core, &run.directory, &run.staging) {
                    // A VMM that dies meanwhile keeps its layout until the seal took the disks.
                    let _release = adopted
                        .as_ref()
                        .map(|live| core.hold_release(live.backend_id));
                    let captured = captured_on_disk(
                        core,
                        &run.directory,
                        CaptureForm::Ends,
                        core.assembly
                            .memory_form(sandbox, ExecutionGeneration(generation)),
                        run.drops_scratch(),
                    )?;
                    match (record_pause(&self.core, entry, &run, &captured), adopted) {
                        (Ok(recorded), adopted) => {
                            let exiting = adopted.as_ref().map(|live| live.backend_id);
                            match adopted {
                                Some(live) => {
                                    end_recorded(core, sandbox, run.operation.operation_id, live);
                                }
                                None => release_servers(core, sandbox),
                            }
                            commit_pause(&self.core, entry, &run, &captured, recorded, exiting)?;
                            if exiting.is_none() {
                                // No exit of a VMM is left whose release would do it.
                                self.release_layout(entry);
                            }
                            report.sealed += 1;
                        }
                        (Err(error), Some(live)) => {
                            // The guest is whole in its stopped VM: it runs again, and the pause
                            // after it.
                            tracing::warn!(%sandbox, %error, "an interrupted pause's checkpoint was not recorded; the pause runs again");
                            self.file_adopted(sandbox, live, report);
                            deferred.push(Deferred::Pause(Arc::clone(entry), run));
                        }
                        // The checkpoint and the disks of the VMM that is gone stay as they are.
                        (Err(error), None) => return Err(error),
                    }
                    return Ok(());
                }
                match adopted {
                    Some(live) => {
                        self.file_adopted(sandbox, live, report);
                        deferred.push(Deferred::Pause(Arc::clone(entry), run));
                        Ok(())
                    }
                    None => self.quarantine(entry, None, Some(&operation), report),
                }
            }
            NodeState::Snapshotting | NodeState::Forking => {
                let (Some(OperationRequest::ForkSource { .. }), Some(operation)) =
                    (request, operation)
                else {
                    return self.quarantine(entry, entry.record.backend_id, None, report);
                };
                let run = SnapshotRun::of(&operation)?;
                let adopted = vm
                    .filter(|vm| vm.manifest.owner_lease.generation == generation)
                    .and_then(|vm| self.adopt(&vm, generation));
                let Some(live) = adopted else {
                    return self.quarantine(entry, None, Some(&operation), report);
                };
                self.hold(sandbox, live, report);
                core.gate.gate(sandbox, GateState::Unsettled);
                if sealed_on_disk(core, &run.directory, &run.staging) {
                    // The process may have ended between the checkpoint's last file and the
                    // resume of its guest.
                    let resumed = core.live.with(&sandbox, |live| {
                        core.driver.unsuspend(run.operation.operation_id, &live.vm)
                    });
                    if let Some(Err(error)) = resumed {
                        tracing::error!(%sandbox, %error, "the guest of a taken snapshot does not run again");
                        return self.quarantine(
                            entry,
                            entry.record.backend_id,
                            Some(&operation),
                            report,
                        );
                    }
                    // A snapshot's guest runs on: its disks were cut, not sealed in place.
                    // Any snapshot may be a fork's source: it drops the scratch disks.
                    let captured = captured_on_disk(
                        core,
                        &run.directory,
                        CaptureForm::Resumes,
                        core.assembly
                            .memory_form(sandbox, ExecutionGeneration(generation)),
                        true,
                    )?;
                    seal_snapshot(&self.core, entry, &run, &captured)?;
                    // Its guest unmounted for the cut, and the process that would have had it
                    // mount again ended: only that one knew whether it had.
                    core.network_mends.owe_mounts(
                        sandbox,
                        crate::entry::capture_mounts::cut_from(core, sandbox),
                    );
                    report.sealed += 1;
                    return Ok(());
                }
                deferred.push(Deferred::Snapshot(Arc::clone(entry), run));
                Ok(())
            }
            NodeState::Resuming | NodeState::RollingBack => {
                let Some(operation) = operation else {
                    return self.quarantine(entry, entry.record.backend_id, None, report);
                };
                if entry.record.warm.is_some() && entry.take_operation_id.is_none() {
                    // A take of frozen stock a crash interrupted: the stock is discarded.
                    if let Some(vm) = vm
                        && let Some(live) = self.adopt(&vm, vm.manifest.owner_lease.generation)
                    {
                        core.launched_adopted(sandbox, live.generation, &live.vm);
                        core.live.file(sandbox, live);
                    }
                    self.fail_operation(&operation, Disposition::NotApplied)?;
                    return match end_run(
                        &self.core,
                        entry,
                        &operation.operation_id,
                        None,
                        Some("take_interrupted"),
                        true,
                    ) {
                        Ok(_) => {
                            report.ended += 1;
                            Ok(())
                        }
                        Err(_) => self.quarantine(entry, entry.record.backend_id, None, report),
                    };
                }
                let directory = match (&request, &entry.record.snapshot) {
                    (
                        Some(OperationRequest::Resume { .. } | OperationRequest::Rollback { .. }),
                        Some(snapshot),
                    ) => PathBuf::from(&snapshot.directory),
                    _ => {
                        return self.quarantine(
                            entry,
                            entry.record.backend_id,
                            Some(&operation),
                            report,
                        );
                    }
                };
                match vm {
                    Some(vm)
                        if vm.manifest.owner_lease.generation == generation
                            && crate::entry::disk_pause::is_cold(entry) =>
                    {
                        // A boot over a checkpoint's disks interrupted after its VM started: the
                        // guest never received its environment and application, so nothing
                        // finalizes it.
                        if let Some(live) = self.adopt(&vm, generation) {
                            core.launched_adopted(sandbox, live.generation, &live.vm);
                            core.live.file(sandbox, live);
                        }
                        self.quarantine(entry, Some(vm.backend_id), Some(&operation), report)
                    }
                    Some(vm) if vm.manifest.owner_lease.generation == generation => {
                        let Some(live) = self.adopt(&vm, generation) else {
                            return self.quarantine(
                                entry,
                                Some(vm.backend_id),
                                Some(&operation),
                                report,
                            );
                        };
                        // The restored VM survived: its guest gets its mounts, and its run is
                        // committed after that.
                        self.hold(sandbox, live, report);
                        core.leave_unfinished(Unfinished::Adopted {
                            row: Arc::clone(entry),
                            operation,
                        });
                        Ok(())
                    }
                    Some(vm) => {
                        // The run the rollback replaced: it is ended before the restore again.
                        if let Some(live) = self.adopt(&vm, vm.manifest.owner_lease.generation)
                            && let Err((handle, _)) = core.end_vm(operation.operation_id, live)
                        {
                            if let Some(live) = handle {
                                core.live.file(sandbox, live);
                            }
                            return self.quarantine(
                                entry,
                                Some(vm.backend_id),
                                Some(&operation),
                                report,
                            );
                        }
                        core.leave_unfinished(Unfinished::Again {
                            row: Arc::clone(entry),
                            operation,
                            directory,
                        });
                        Ok(())
                    }
                    None => {
                        core.leave_unfinished(Unfinished::Again {
                            row: Arc::clone(entry),
                            operation,
                            directory,
                        });
                        Ok(())
                    }
                }
            }
            NodeState::Killing => {
                let Some(operation) = operation else {
                    return self.quarantine(entry, entry.record.backend_id, None, report);
                };
                if let Some(vm) = vm
                    && let Some(live) = self.adopt(&vm, vm.manifest.owner_lease.generation)
                {
                    core.launched_adopted(sandbox, live.generation, &live.vm);
                    core.live.file(sandbox, live);
                }
                let draft = operation.to_draft();
                match end_run(
                    &self.core,
                    entry,
                    &operation.operation_id,
                    Some(&draft),
                    None,
                    true,
                ) {
                    Ok(_) => {
                        report.ended += 1;
                        Ok(())
                    }
                    Err(_) => {
                        self.quarantine(entry, entry.record.backend_id, Some(&operation), report)
                    }
                }
            }
            NodeState::Paused | NodeState::Archiving => {
                if let Some(operation) = &operation {
                    self.fail_operation(operation, Disposition::NotApplied)?;
                }
                let Some(vm) = vm else {
                    return Ok(());
                };
                let claim = vm.manifest.owner_lease.generation;
                if claim == generation || claim.checked_add(1) == Some(generation) {
                    // A VMM of the paused run still exits: it is ended again and the row stays.
                    if let Some(live) = self.adopt(&vm, claim) {
                        let backend = live.backend_id;
                        tracing::info!(%sandbox, vm = %backend, "a paused sandbox is kept on its checkpoint: the VM its pause or its move held is ended");
                        let full = core.with_book(|book| {
                            book.charge_in(&entry.record, agentrun_node_store::ChargeClass::Full)
                        });
                        if core.end_vm(OperationId::new_create(), live).is_err() {
                            core.with_book(|book| book.keep_exiting(sandbox, backend, full));
                            core.unaccounted.lock().insert(backend);
                        }
                    }
                    return Ok(());
                }
                self.quarantine(entry, Some(vm.backend_id), None, report)
            }
            NodeState::Quarantined => {
                if let Some(vm) = vm
                    && let Some(live) = self.adopt(&vm, vm.manifest.owner_lease.generation)
                {
                    core.launched_adopted(sandbox, live.generation, &live.vm);
                    core.live.file(sandbox, live);
                }
                Ok(())
            }
            NodeState::Ended => Ok(()),
        }
    }

    /// A row of role `build` is ended, not recovered, whatever its state: the restart forgot
    /// its build, whose operation then has no disposition. Its VMM is adopted and ended with
    /// the run (its network and mounts released), each operation in flight fails `not_applied`
    /// (nothing it sealed is recorded), and the row goes, as a build drops the row of the
    /// sandbox it ended, so a build asked again starts afresh. A VMM the node cannot end or
    /// cannot verify quarantines the row.
    fn end_build_row(
        &self,
        entry: &Arc<SandboxEntry>,
        vmms: Vec<DiscoveredVm>,
        operations: Vec<OperationEntry>,
        unowned: &[BackendId],
        report: &mut InventoryReport,
    ) -> Result<()> {
        let core = &self.core;
        let sandbox = entry.sandbox_id;
        if vmms.len() > 1 {
            let backend = vmms.first().map(|vm| vm.backend_id);
            for vm in &vmms {
                core.unaccounted.lock().insert(vm.backend_id);
            }
            return self.quarantine(entry, backend, operations.first(), report);
        }
        if entry.state == NodeState::Ended && vmms.is_empty() && operations.is_empty() {
            // A build that ended its sandbox and did not drop the row.
            core.store
                .shard_for(&sandbox)
                .write(WriterUse::Step, |txn| txn.delete_row(&sandbox))
                .context(StoreSnafu)?;
            return Ok(());
        }
        match vmms.into_iter().next() {
            Some(vm) => {
                let Some(live) = self.adopt(&vm, vm.manifest.owner_lease.generation) else {
                    return self.quarantine(entry, Some(vm.backend_id), operations.first(), report);
                };
                // Filed with its launch, so its exit releases what its start laid out.
                core.launched_adopted(sandbox, live.generation, &live.vm);
                core.live.file(sandbox, live);
            }
            None => {
                if let Some(backend) = entry.record.backend_id
                    && unowned.contains(&backend)
                {
                    return self.quarantine(entry, Some(backend), operations.first(), report);
                }
            }
        }
        for operation in &operations {
            self.fail_operation(operation, Disposition::NotApplied)?;
        }
        // No end reason, as a build's own end of its sandbox records none.
        let operation = OperationId::new_create();
        if let Err(error) = end_run(core, entry, &operation, None, None, true) {
            tracing::warn!(%sandbox, %error, "a build sandbox's VMM did not end");
            return self.quarantine(entry, entry.record.backend_id, None, report);
        }
        core.store
            .shard_for(&sandbox)
            .write(WriterUse::Step, |txn| txn.delete_row(&sandbox))
            .context(StoreSnafu)?;
        tracing::info!(%sandbox, "a build sandbox the restart found was ended");
        report.ended += 1;
        Ok(())
    }

    /// Warm stock whose network slot was lost with the earlier process is ended: its VMM is
    /// killed and its row removed, and the stock's refill builds another.
    fn end_stock(
        &self,
        entry: &Arc<SandboxEntry>,
        vm: &DiscoveredVm,
        report: &mut InventoryReport,
    ) -> Result<()> {
        let core = &self.core;
        let sandbox = entry.sandbox_id;
        let backend = vm.backend_id;
        let ended = match self.adopt(vm, vm.manifest.owner_lease.generation) {
            Some(live) => match core.end_vm(OperationId::new_create(), live) {
                Ok(()) => true,
                Err((handle, _)) => {
                    if let Some(live) = handle {
                        core.live.file(sandbox, live);
                    }
                    false
                }
            },
            None => false,
        };
        if !ended {
            return self.quarantine(entry, Some(backend), None, report);
        }
        tracing::info!(%sandbox, "warm stock whose network slot an earlier process lost is ended");
        core.store
            .shard_for(&sandbox)
            .write(WriterUse::Step, |txn| txn.delete_row(&sandbox))
            .context(StoreSnafu)?;
        report.ended += 1;
        Ok(())
    }

    /// A `creating` or `restoring` row is ended, not recovered: its VMM is killed, and the
    /// attempt is recorded cancelled, `ambiguous` where a VM of it was ever recorded.
    fn end_interrupted_create(
        &self,
        entry: &Arc<SandboxEntry>,
        vm: Option<DiscoveredVm>,
        report: &mut InventoryReport,
    ) -> Result<()> {
        let core = &self.core;
        let sandbox = entry.sandbox_id;
        let mut vm_recorded = entry.record.backend_id.is_some();
        if let Some(vm) = vm {
            vm_recorded = true;
            let backend = vm.backend_id;
            let ended = match self.adopt(&vm, vm.manifest.owner_lease.generation) {
                Some(live) => match core.end_vm(OperationId::new_create(), live) {
                    Ok(()) => true,
                    Err((handle, _)) => {
                        if let Some(live) = handle {
                            core.live.file(sandbox, live);
                        }
                        false
                    }
                },
                None => false,
            };
            if !ended {
                if entry.record.tenancy == Tenancy::BIRTH {
                    self.record_cancel(entry, CancelEnd::Ambiguous)?;
                }
                return self.quarantine(entry, Some(backend), None, report);
            }
        }
        let end = if vm_recorded {
            CancelEnd::Ambiguous
        } else {
            CancelEnd::Cancelled
        };
        // An archived restore never ran here: its row ends as a start that failed ends it, and
        // the sandbox stays archived. Its tenancy is over, a later one is welcome.
        let restore = entry.record.tenancy != Tenancy::BIRTH;
        if restore {
            self.end_interrupted_restore(entry)?;
        } else {
            self.record_cancel(entry, end)?;
        }
        let draft = ended_draft(entry, Some("cancelled"), !restore, core.now_ms())?;
        core.commit(
            &OperationId::new_create(),
            WriterUse::Step,
            sandbox,
            Some(draft),
            &[],
            None,
        )?;
        report.ended += 1;
        Ok(())
    }

    /// Fails the restores a previous process had taken on and had written no row for: nothing of
    /// them is left, and their callers' connections are gone.
    fn end_open_restores(&self) -> Result<()> {
        let failure = restarted().to_text();
        for shard in self.core.store.shards() {
            let open = shard
                .read(|view| view.any_open_restore_attempt())
                .context(StoreSnafu)?;
            if open {
                shard
                    .write(WriterUse::Refusal, |txn| {
                        txn.fail_open_restore_attempts(&failure)
                    })
                    .context(StoreSnafu)?;
            }
        }
        Ok(())
    }

    /// Records that the restore a previous process was starting under `entry` failed.
    fn end_interrupted_restore(&self, entry: &SandboxEntry) -> Result<()> {
        let core = &self.core;
        let sandbox = entry.sandbox_id;
        let digest = entry
            .record
            .create_digest
            .unwrap_or_else(|| SemanticDigest::of_bytes(sandbox.to_string().as_bytes()));
        let attempt = RestoreAttempt {
            sandbox_id: sandbox,
            tenancy: entry.record.tenancy,
            digest,
            keep_until_ms: after_secs(
                core.now_ms(),
                crate::entry::unarchive::LONGEST_LEASE.as_secs(),
            ),
            failure: Some(restarted().to_text()),
        };
        core.store
            .shard_for(&sandbox)
            .write(WriterUse::Refusal, |txn| txn.put_restore_attempt(&attempt))
            .context(StoreSnafu)
    }

    fn record_cancel(&self, entry: &SandboxEntry, end: CancelEnd) -> Result<()> {
        let core = &self.core;
        let keep = core
            .settings
            .create_operation_lifetime
            .saturating_add(core.settings.max_create_budget)
            .as_secs();
        let record = CancelRecord {
            sandbox_id: entry.sandbox_id,
            placement_operation_id: entry.placement_operation_id,
            keep_until_ms: after_secs(core.now_ms(), keep),
            ended: Some(end),
        };
        core.store
            .shard_for(&entry.sandbox_id)
            .write(WriterUse::Cancellation, |txn| txn.put_cancellation(&record))
            .context(StoreSnafu)
    }

    /// Quarantines a row: the node cannot prove that no VM runs under it. It keeps its charge
    /// and names its VMM where known; an operation in flight ends in doubt.
    fn quarantine(
        &self,
        entry: &Arc<SandboxEntry>,
        backend: Option<BackendId>,
        operation: Option<&OperationEntry>,
        report: &mut InventoryReport,
    ) -> Result<()> {
        let core = &self.core;
        let sandbox = entry.sandbox_id;
        tracing::error!(%sandbox, state = %entry.state, ?backend, "quarantined at recovery");
        let mut draft = entry.to_draft();
        draft.state = NodeState::Quarantined;
        draft.updated_at_ms = core.now_ms();
        draft.record.backend_id = backend.or(entry.record.backend_id);
        let records = match operation {
            Some(operation) => vec![failed(
                &operation.to_draft(),
                Disposition::Indeterminate,
                &ErrorRecord::new(
                    agentrun_error::InternalCode::Ambiguous,
                    "the node cannot prove what the operation did",
                    true,
                ),
                core.now_ms(),
            )?],
            None => Vec::new(),
        };
        let id = operation.map_or_else(OperationId::new_create, |operation| operation.operation_id);
        core.commit(&id, WriterUse::Step, sandbox, Some(draft), &records, None)?;
        core.gate.open(&sandbox);
        report.quarantined += 1;
        Ok(())
    }

    fn fail_operation(&self, operation: &OperationEntry, disposition: Disposition) -> Result<()> {
        let core = &self.core;
        let record = failed(
            &operation.to_draft(),
            disposition,
            &ErrorRecord::new(
                agentrun_error::InternalCode::Ambiguous,
                "a restart interrupted the operation",
                true,
            ),
            core.now_ms(),
        )?;
        core.commit(
            &operation.operation_id,
            WriterUse::Step,
            operation.record.sandbox_id,
            None,
            &[record],
            None,
        )?;
        Ok(())
    }

    /// Runs one piece of work inventory left, under recovery access; the sandbox stays gated
    /// until it ends.
    fn run_deferred(&self, work: Deferred, report: &mut InventoryReport) {
        let core = &self.core;
        let sandbox = match &work {
            Deferred::Pause(entry, _)
            | Deferred::Snapshot(entry, _)
            | Deferred::GoesBack(entry)
            | Deferred::Resize(entry, _)
            | Deferred::PolicyUpdate(entry, _) => entry.sandbox_id,
        };
        let Ok(_lock) = core.lock(sandbox, Access::Recovery) else {
            return;
        };
        let outcome = match work {
            Deferred::Pause(entry, run) => {
                let operation = run.operation.operation_id;
                let given = match entry.state {
                    NodeState::Pausing => {
                        self.give_back_stopped(&entry, operation, &run.directory, &run.staging)
                    }
                    _ => Ok(()),
                };
                match given {
                    Ok(()) => run_pause(&self.core, &entry, &run).map(|_| ()),
                    Err(error) => self.not_given_back(&entry, operation, error, report),
                }
            }
            Deferred::Snapshot(entry, run) => {
                let operation = run.operation.operation_id;
                match self.give_back_stopped(&entry, operation, &run.directory, &run.staging) {
                    Ok(()) => run_snapshot(&self.core, &entry, &run).map(|_| ()),
                    Err(error) => self.not_given_back(&entry, operation, error, report),
                }
            }
            Deferred::GoesBack(entry) => self.finish_going_back(&entry, report),
            Deferred::Resize(entry, operation) => self.rerun_resize(&entry, &operation),
            Deferred::PolicyUpdate(entry, operation) => {
                self.settle_interrupted_update(&entry, &operation)
            }
        };
        report.rerun += 1;
        match outcome {
            Ok(()) => {}
            Err(error) => {
                tracing::warn!(%sandbox, %error, "recovery's work ended in failure");
            }
        }
        let running = core.row(&sandbox).is_some_and(|row| {
            row.state == NodeState::Running && core.live.filed(&sandbox).is_some()
        });
        if running {
            core.gate.gate(sandbox, GateState::Unsettled);
        } else {
            core.gate.open(&sandbox);
        }
    }

    /// Runs the guest again that a previous process was giving back to a VM held for a move, or
    /// goes on where it runs already.
    fn finish_going_back(
        &self,
        entry: &Arc<SandboxEntry>,
        report: &mut InventoryReport,
    ) -> Result<()> {
        let core = &self.core;
        let sandbox = entry.sandbox_id;
        let operation = OperationId::new_create();
        let Some(snapshot) = &entry.record.snapshot else {
            return Err(EngineError::invalid(
                "a row on its way back names no checkpoint",
            ));
        };
        let directory = PathBuf::from(&snapshot.directory);
        if let Err(error) = self.give_back_stopped(entry, operation, &directory, &directory) {
            return self.not_given_back(entry, operation, error, report);
        }
        let Some(live) = core.live.take(&sandbox) else {
            return Err(EngineError::recovering(format!(
                "sandbox {sandbox}: the node does not hold its VM"
            )));
        };
        self.went_on(entry, live, operation);
        Ok(())
    }

    /// Quarantines the row of a guest that [`Engine::give_back_stopped`] could not run again, and
    /// answers why.
    fn not_given_back(
        &self,
        entry: &Arc<SandboxEntry>,
        operation: OperationId,
        error: EngineError,
        report: &mut InventoryReport,
    ) -> Result<()> {
        let open = self
            .core
            .store
            .shard_for(&entry.sandbox_id)
            .journal()
            .get(&operation)
            .context(StoreSnafu)?;
        self.quarantine(entry, entry.record.backend_id, open.as_ref(), report)?;
        Err(error)
    }

    /// A grow interrupted after its charge: the stored request runs again, which brings the host
    /// and the guest to the size the row is charged for.
    fn rerun_resize(&self, entry: &Arc<SandboxEntry>, operation: &OperationEntry) -> Result<()> {
        let core = &self.core;
        let sandbox = entry.sandbox_id;
        let Some(live) = core.live.take(&sandbox) else {
            return Ok(());
        };
        let resized = core.driver.resize(
            operation.operation_id,
            &live.vm,
            agentrun_vmm_driver::ResizeRequest {
                target: entry.record.size,
                deadline: Instant::now() + core.settings.resize_bound,
                limits: None,
            },
        );
        core.live.file(sandbox, live);
        let now = core.now_ms();
        let record = match resized {
            Ok(resized) => applied(
                &operation.to_draft(),
                Some(serde_json::json!({
                    "vcpus": resized.reached.vcpus(),
                    "mem_mib": resized.reached.mem_mib(),
                })),
                now,
            ),
            Err(error) => {
                tracing::warn!(%sandbox, %error, "an interrupted resize did not run again");
                return Ok(());
            }
        };
        core.commit(
            &operation.operation_id,
            WriterUse::Step,
            sandbox,
            None,
            &[record],
            None,
        )?;
        Ok(())
    }

    /// An interrupted resume or rollback with no VM adopted restores again from the row's
    /// checkpoint at the next generation.
    fn restore_again(
        &self,
        row: &Arc<SandboxEntry>,
        operation: &OperationEntry,
        directory: &Path,
    ) -> Result<()> {
        let core = &self.core;
        let sandbox = row.sandbox_id;
        let restoring = advance(&operation.to_draft(), OperationPhase::Restoring);
        if describe(core, directory).is_none() {
            // The checkpoint's files are gone: the run ends.
            let now = core.now_ms();
            let draft = ended_draft(row, Some("checkpoint_unavailable"), true, now)?;
            let record = failed(
                &restoring,
                Disposition::NotApplied,
                &ErrorRecord::new(
                    agentrun_error::InternalCode::ArtifactUnavailable,
                    "the checkpoint's files are gone",
                    false,
                ),
                now,
            )?;
            core.commit(
                &operation.operation_id,
                WriterUse::Step,
                sandbox,
                Some(draft),
                &[record],
                None,
            )?;
            return Ok(());
        }
        let generation = next_generation(row.record.execution_generation)?;
        let mut again = row.to_draft();
        again.record.execution_generation = generation;
        again.updated_at_ms = core.now_ms();
        let row = core
            .commit(
                &operation.operation_id,
                WriterUse::Step,
                sandbox,
                Some(again),
                std::slice::from_ref(&restoring),
                None,
            )?
            .ok_or_else(|| EngineError::invalid("a restore's commit wrote no row"))?;
        // The refills make way for it, as for the resume or the rollback it finishes.
        let _hot = crate::entry::HotWork::begin(core);
        let mut guard = StartGuard::new(core);
        if let Ok(lease) = core.plan_launch(PlanStart::Restore, row.record.size.mem_mib()) {
            guard.hold_lease(lease);
        }
        let restore = OwnRestore {
            row: &row,
            operation: &restoring,
            directory: directory.to_path_buf(),
            execution: ExecutionId::of_local_resume(operation.operation_id),
            deadline: Instant::now() + core.settings.max_create_budget,
        };
        restore_own(&self.core, &restore, guard).map(|_| ())
    }

    /// The settling phase: every adopted running guest is asked, 16 at a time, until each
    /// answered once or `within` passed. The node then serves; a guest that has not answered
    /// stays gated on its own and is asked again by [`Engine::settle_pass`].
    pub fn settle(&self, within: Duration) -> SettleReport {
        let core = &self.core;
        let deadline = Instant::now() + within;
        let mut total = SettleReport::default();
        let mut wait = Duration::from_millis(100);
        loop {
            let pass = self.settle_pass(deadline);
            total.answered += pass.answered;
            total.disqualified += pass.disqualified;
            total.unanswered = pass.unanswered;
            if pass.unanswered == 0 || Instant::now() >= deadline {
                break;
            }
            std::thread::sleep(wait.min(deadline.saturating_duration_since(Instant::now())));
            wait = (wait * 2).min(Duration::from_secs(300));
        }
        if core.check_alive().is_ok() {
            *core.phase.lock() = Phase::Serving;
            core.fence.clear(FenceReason::Recovering);
        }
        total
    }

    /// One settling pass: each gated guest is asked once, bounded by `until` and by the probe's
    /// bound. An answer opens its gate; a guest that disqualified itself is quarantined.
    pub fn settle_pass(&self, until: Instant) -> SettleReport {
        let core = &self.core;
        let gated: Vec<SandboxId> = core
            .gate
            .gated()
            .into_iter()
            .filter(|(_, state)| *state == GateState::Unsettled)
            .map(|(sandbox, _)| sandbox)
            .collect();
        self.settle_guests(gated, until)
    }

    /// Asks each guest of `gated` once, as [`Engine::settle_pass`] does.
    fn settle_guests(&self, gated: Vec<SandboxId>, until: Instant) -> SettleReport {
        let core = &self.core;
        let mut report = SettleReport::default();
        let mut targets = Vec::new();
        for sandbox in gated {
            let target = core.row(&sandbox).and_then(|entry| {
                let (backend, generation) = core.live.filed(&sandbox)?;
                core.target(&entry, backend, generation)
            });
            match target {
                Some(target) => targets.push(target),
                None => core.gate.open(&sandbox),
            }
        }
        let concurrency = core.settings.settle_concurrency.max(1);
        let bound = core.settings.agent_probe_check_bound;
        for chunk in targets.chunks(concurrency) {
            let answers: Vec<(SandboxId, std::result::Result<(), GuestError>)> =
                std::thread::scope(|scope| {
                    let asks: Vec<_> = chunk
                        .iter()
                        .map(|target| {
                            let guest = Arc::clone(&core.guest);
                            let deadline = (Instant::now() + bound).min(until.max(Instant::now()));
                            scope.spawn(move || {
                                let cancel = CancelFlag::new();
                                (
                                    target.sandbox_id,
                                    guest
                                        // The node gated this guest when it started it.
                                        .wait_ready(
                                            target,
                                            None,
                                            &agentrun_guest_wire::ReadyExpectation::default(),
                                            deadline,
                                            &cancel,
                                        )
                                        .map(|_| ()),
                                )
                            })
                        })
                        .collect();
                    asks.into_iter().filter_map(|ask| ask.join().ok()).collect()
                });
            for (sandbox, answer) in answers {
                match answer {
                    Ok(()) => {
                        core.gate.open(&sandbox);
                        report.answered += 1;
                    }
                    Err(GuestError::Disqualified { reason }) => {
                        report.disqualified += 1;
                        self.disqualify(sandbox, &reason);
                    }
                    Err(_) => report.unanswered += 1,
                }
            }
        }
        report
    }

    fn disqualify(&self, sandbox: SandboxId, reason: &str) {
        let core = &self.core;
        let Ok(_lock) = core.lock(sandbox, Access::Recovery) else {
            return;
        };
        let Some(entry) = core.row(&sandbox) else {
            return;
        };
        tracing::error!(%sandbox, reason, "a guest disqualified itself: quarantined");
        let mut draft = entry.to_draft();
        draft.state = NodeState::Quarantined;
        draft.updated_at_ms = core.now_ms();
        draft.record.end_reason = Some(format!("guest disqualified: {reason}"));
        if let Err(error) = core.commit(
            &OperationId::new_create(),
            WriterUse::Step,
            sandbox,
            Some(draft),
            &[],
            None,
        ) {
            tracing::error!(%sandbox, %error, "a disqualified guest's row was not quarantined");
        }
        core.gate.open(&sandbox);
    }
}

/// How a restore ended that a previous process had under way.
fn restarted() -> ErrorRecord {
    ErrorRecord::new(
        InternalCode::Cancelled,
        "the node restarted while the restore was under way",
        true,
    )
}

/// The capture a crash left sealed on disk, as its backend describes it: `form` says whether its
/// guest ended (disks sealed in place) or ran on (disks cut), `drops_scratch` whether the
/// capture dropped the scratch disks, as its operation chose.
fn captured_on_disk<D: Driver + 'static>(
    core: &Core<D>,
    directory: &Path,
    form: CaptureForm,
    memory: MemoryForm,
    drops_scratch: bool,
) -> Result<Captured> {
    let description =
        describe(core, directory).ok_or_else(|| EngineError::ArtifactUnavailable {
            what: format!("the checkpoint in {}", directory.display()),
            location: snafu::location!(),
        })?;
    Ok(Captured {
        capture: Capture {
            form,
            dir: directory.to_path_buf(),
            files: Vec::new(),
            memory,
            memory_bytes: description.memory_bytes(),
            disks: Vec::new(),
            description,
            given_back: Vec::new(),
            drops_scratch,
        },
        directory: directory.to_path_buf(),
    })
}

/// The run that a chain directory's name `<sandbox>.g<generation>` names.
fn run_of_name(name: &str) -> Option<(SandboxId, ExecutionGeneration)> {
    let (sandbox, generation) = name.rsplit_once(".g")?;
    Some((
        sandbox.parse().ok()?,
        ExecutionGeneration(generation.parse().ok()?),
    ))
}

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;
