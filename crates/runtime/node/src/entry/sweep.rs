//! The lifecycle sweep: the write probe, unrecorded kills, unaccounted VMMs, unreserved
//! launches, expiry, idle pause and own pauses waiting for a retry, unclaimed checkpoints, the
//! custody of peer imports, the exports of artifacts with no row, the publication store's
//! retirement, history retention and lock pruning.
//!
//! The sweep never ends a sandbox with a create or restore in flight, never writes a terminal
//! state for a VM whose kill was ambiguous, and passes over a sandbox whose lock another call
//! holds: the next sweep comes back to it.

use std::os::unix::fs::MetadataExt as _;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};
use std::{fs, io};

use agentrun_identity::{OperationId, OwnPauseCause, SandboxId};
use agentrun_launch::StartKind as PlanStart;
use agentrun_mounts::CaptureKind;
use agentrun_node_store::{
    ExpiryAction, HistoryReport, NodeState, OperationPhase, ProbeOutcome, SandboxEntry, WriterUse,
};
use agentrun_vmm_driver::Driver;
use agentrun_vmm_driver::discovery::{AdoptionExpectation, UnownedReason};

use crate::engine::{Engine, FenceReason, OperationRequest, OwnPauseRetry, applied, begin, replay};
use crate::entry::capture::remove_checkpoint;
use crate::entry::pause::{prepare_pause, run_pause};
use crate::entry::{end_run, ended_draft};
use crate::error::{EngineError, Result};
use crate::metrics::METRICS;

/// What one pass of the sweep did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SweepReport {
    /// The write probe's outcome.
    pub probe: Option<ProbeOutcome>,
    /// Unrecorded kills recorded.
    pub unrecorded_recorded: usize,
    /// VMMs no row accounts for that were ended.
    pub unaccounted_ended: usize,
    /// Launches re-planned and admitted.
    pub reserved: usize,
    /// Runs ended at their deadline.
    pub expired: usize,
    /// Own pauses started (expiry and idle).
    pub own_pauses: usize,
    /// Own pauses that failed and wait for their retry.
    pub own_pause_failures: usize,
    /// Checkpoint and staging directories removed.
    pub orphans_removed: usize,
    /// The pass over the unclaimed directories was not whole: a claim or a directory did not
    /// read.
    pub orphans_incomplete: bool,
    /// Holds of sealed deltas whose checkpoint is gone, released past their grace.
    pub holds_released: usize,
    /// Kept copies of committed archives removed past their age.
    pub kept_copies_removed: usize,
    /// Kept copies of moved sandboxes removed on the control plane's word.
    pub unneeded_copies_removed: usize,
    /// History retention's pass.
    pub history: Option<HistoryReport>,
    /// Locks forgotten.
    pub locks_pruned: usize,
    /// The disk guard's pass over the flat memory images.
    pub disk: crate::flat::DiskGuardReport,
    /// The disk's relief: kept copies evicted, archives brought forward, pauses deleted.
    pub relief: crate::entry::ReliefReport,
    /// Ended runs whose anchors the control plane said are gone.
    pub ends_settled: usize,
    /// The reconciliation of the custody of peer imports.
    pub custody: crate::entry::custody::CustodyReport,
    /// Handoff exports reclaimed whose artifact has no row.
    pub exports_reclaimed: usize,
    /// Objects retired from the publication store, the encode cache's included.
    pub retired: usize,
    /// Ended publications whose files were reclaimed, from half their retention on.
    pub ended_reclaimed: usize,
}

impl<D: Driver + 'static> Engine<D> {
    /// The publication store's retirement, the encode cache's aging first: answers how many
    /// objects went.
    fn sweep_publication_store(&self) -> usize {
        let store = match crate::entry::maintenance::publication_store(&self.core.settings) {
            Ok(store) => store,
            Err(error) => {
                tracing::warn!(%error, "the sweep has no publication store");
                return 0;
            }
        };
        let mut report = crate::entry::MaintenanceReport::default();
        self.retire_objects(&store, &mut report);
        report.retired
    }

    /// Reclaims each handoff export whose artifact has no row: answers how many went.
    fn reclaim_orphan_exports(&self) -> usize {
        let core = &self.core;
        let orphans = match crate::entry::publish::orphan_exports(core) {
            Ok(orphans) => orphans,
            Err(error) => {
                tracing::warn!(%error, "the exports were not read");
                return 0;
            }
        };
        let mut reclaimed = 0;
        for artifact in orphans {
            match crate::entry::publish::reclaim_export(core, artifact) {
                Ok(Some(_)) => reclaimed += 1,
                Ok(None) => {}
                Err(error) => {
                    tracing::info!(%artifact, %error, "an export with no row waits for the next sweep");
                }
            }
        }
        reclaimed
    }

    /// One pass of the lifecycle sweep.
    pub fn sweep(&self) -> SweepReport {
        let core = &self.core;
        let mut report = SweepReport::default();
        if core.check_alive().is_err() {
            return report;
        }
        let now = core.now_ms();
        let inbound = self.sweep_inbound();
        if inbound > 0 {
            tracing::info!(inbound, "inbound holds ended at their ceiling or a drain");
        }
        let probe = core.store.write_probe(now);
        match probe {
            ProbeOutcome::Landed => {
                core.fence.clear(FenceReason::StoreDegraded);
            }
            ProbeOutcome::Failed(_) => {
                core.fence.close(FenceReason::StoreDegraded);
            }
            ProbeOutcome::Skipped | ProbeOutcome::Busy => {}
        }
        report.probe = Some(probe);
        if core.store.degraded().is_none() {
            report.unrecorded_recorded = self.record_unrecorded_kills();
        }
        report.unaccounted_ended = self.end_unaccounted();
        report.reserved = self.reserve_unreserved();
        let (expired, own) = self.expire(now);
        report.expired = expired;
        report.own_pauses = own;
        let (idle, failures) = self.idle_pauses(now);
        report.own_pauses += idle;
        report.own_pause_failures = failures;
        let (orphans, whole) = self.remove_orphans();
        report.orphans_removed = orphans;
        report.orphans_incomplete = !whole;
        self.note_orphan_pass(whole);
        // A checkpoint the orphan sweep just removed releases its hold in the same pass.
        report.holds_released = self.release_orphan_holds();
        report.kept_copies_removed = self.remove_kept_copies();
        self.run_stopped_guests();
        self.sweep_disk_versions();
        core.sweep_imports();
        if core.store.degraded().is_none() {
            report.ends_settled = self.report_ends();
            report.unneeded_copies_removed = self.remove_unneeded_copies();
            report.custody = self.reconcile_custody();
            report.exports_reclaimed = self.reclaim_orphan_exports();
            report.retired = self.sweep_publication_store();
        }
        report.disk = self.guard_disk();
        // What the guard could not bring down, the kept copies and the pauses give up.
        report.relief = self.relieve_disk();
        // The reading after eviction sets the disk's pressure.
        self.observe_disk_pressure();
        // An ended publication's files are reclaimed from half its retention on, so one the
        // owners hold back has the rest of it before retention drops its row.
        let retention_ms =
            i64::try_from(core.store.config().terminal_retention.as_millis()).unwrap_or(i64::MAX);
        let half = now.saturating_sub(retention_ms / 2);
        crate::entry::publish::end_untold(core, half);
        self.forget_ended_cuts(now.saturating_sub(retention_ms));
        report.ended_reclaimed = crate::entry::publish::reclaim_ended(core, half);
        match core.store.history_pass(now) {
            Ok(history) => report.history = Some(history),
            Err(error) => tracing::warn!(%error, "history retention failed"),
        }
        report.locks_pruned = core.locks.prune();
        let live: std::collections::HashSet<SandboxId> = core
            .live
            .sandboxes()
            .into_iter()
            .map(|(sandbox, _, _)| sandbox)
            .collect();
        core.probes
            .lock()
            .retain(|sandbox, _| live.contains(sandbox));
        self.keep_revisions_ahead();
        METRICS
            .own_pause_waiting
            .set(i64::try_from(core.own_pauses.lock().len()).unwrap_or(i64::MAX));
        *core.swept.lock() = Some(Instant::now());
        report
    }

    /// Records each kill the store refused once it takes writes.
    fn record_unrecorded_kills(&self) -> usize {
        let core = &self.core;
        let entries = match core.unrecorded.list() {
            Ok(entries) => entries,
            Err(error) => {
                tracing::warn!(%error, "the unrecorded kills do not read");
                return 0;
            }
        };
        let mut recorded = 0;
        for kill in entries {
            let sandbox = kill.sandbox_id;
            let Some(_lock) = core.locks.try_acquire(sandbox) else {
                continue;
            };
            let result = (|| -> Result<()> {
                if let Some(entry) = core.row(&sandbox) {
                    let operation =
                        begin(kill.operation_id, sandbox, &OperationRequest::Kill, None)?;
                    let now = core.now_ms();
                    let mut draft = ended_draft(&entry, None, true, now)?;
                    crate::entry::ended::state_end(core, &mut draft, Some(kill.operation_id));
                    let mut records = Vec::new();
                    if core.operation(&sandbox, &kill.operation_id)?.is_none() {
                        records.push(applied(&operation, None, now));
                    }
                    // A VMM of it that did not end keeps the run's charge until it has.
                    let exiting = entry
                        .record
                        .backend_id
                        .filter(|backend| core.unaccounted.lock().contains(backend));
                    core.commit(
                        &kill.operation_id,
                        WriterUse::Step,
                        sandbox,
                        Some(draft),
                        &records,
                        exiting.map(|exiting| crate::engine::Intent {
                            admission: None,
                            exiting: Some(exiting),
                        }),
                    )?;
                }
                core.unrecorded
                    .forget(&sandbox)
                    .map_err(|error| EngineError::Io {
                        what: "forget an unrecorded kill",
                        path: core.unrecorded.dir().to_path_buf(),
                        error,
                        location: snafu::location!(),
                    })?;
                core.gate.kill_recorded(&sandbox);
                Ok(())
            })();
            match result {
                Ok(()) => recorded += 1,
                Err(error) => {
                    tracing::warn!(%sandbox, %error, "an unrecorded kill is not recorded yet")
                }
            }
        }
        recorded
    }

    /// Ends the VMMs no row accounts for whose claim verifies, and those that no file names; keeps
    /// the fence closed while any lives.
    fn end_unaccounted(&self) -> usize {
        let core = &self.core;
        let backends: Vec<_> = core.unaccounted.lock().iter().copied().collect();
        if backends.is_empty() {
            core.fence.clear(FenceReason::Unaccounted);
            return 0;
        }
        let found = match core.driver.discover() {
            Ok(found) => found,
            Err(error) => {
                tracing::warn!(%error, "discovery failed; unaccounted VMMs stay");
                return 0;
            }
        };
        let mut ended = 0;
        for backend in backends {
            let owned = found.owned.iter().find(|vm| vm.backend_id == backend);
            let unowned = found.unowned.iter().find(|vm| vm.backend_id == backend);
            match owned {
                Some(vm) => {
                    let claim = &vm.manifest.owner_lease;
                    let sandbox = claim.sandbox_id;
                    // Its row is recovered again, and decides about it.
                    if core.is_unheld(&sandbox) {
                        continue;
                    }
                    // A row whose kill stands has given it up.
                    if !core.gate.has_unrecorded_kill(&sandbox)
                        && core
                            .row(&sandbox)
                            .is_some_and(|row| row.record.backend_id == Some(backend))
                    {
                        core.unaccounted.lock().remove(&backend);
                        continue;
                    }
                    let expect = AdoptionExpectation {
                        sandbox_id: claim.sandbox_id,
                        tenant: claim.tenant,
                        generation: claim.generation,
                        io_engine: None,
                        track_dirty_pages: None,
                        vmm_uid: None,
                        to_end: true,
                    };
                    match core.driver.adopt(vm, &expect) {
                        Ok(adopted) => match core.driver.kill(OperationId::new_create(), adopted) {
                            Ok(_) => {
                                core.account_for(backend);
                                if let Err(error) = core.assembly.release(sandbox, backend) {
                                    tracing::warn!(%sandbox, %backend, %error, "the layout of an unaccounted VMM was not released");
                                }
                                ended += 1;
                            }
                            Err(back) => {
                                tracing::warn!(%backend, error = %back.error, "an unaccounted VMM would not end");
                            }
                        },
                        Err(error) => {
                            tracing::warn!(%backend, %error, "an unaccounted VMM is not adopted");
                        }
                    }
                }
                None => match unowned.map(|vmm| &vmm.reason) {
                    Some(UnownedReason::NoManifest) => match core.driver.end_nameless(backend) {
                        Ok(()) => {
                            METRICS.nameless_vmms_ended_total.inc();
                            core.account_for(backend);
                            ended += 1;
                        }
                        Err(error) => {
                            tracing::warn!(%backend, %error, "a VMM that no file names would not end");
                        }
                    },
                    // An operator ends one whose claim does not verify.
                    Some(_) => {}
                    None => core.account_for(backend),
                },
            }
        }
        if core.unaccounted.lock().is_empty() {
            core.fence.clear(FenceReason::Unaccounted);
        }
        ended
    }

    /// Re-plans each surviving launch recovery could not admit.
    fn reserve_unreserved(&self) -> usize {
        let core = &self.core;
        let sandboxes: Vec<_> = core.unreserved.lock().iter().copied().collect();
        let mut reserved = 0;
        for sandbox in sandboxes {
            let Some(entry) = core.row(&sandbox) else {
                core.unreserved.lock().remove(&sandbox);
                continue;
            };
            let Some((backend, _)) = core.live.filed(&sandbox) else {
                core.unreserved.lock().remove(&sandbox);
                continue;
            };
            let start = if entry.record.start.kind == agentrun_node_store::StartKind::Restore {
                PlanStart::Restore
            } else {
                PlanStart::Boot
            };
            if let Ok(lease) = core.plan_launch(start, entry.record.size.mem_mib()) {
                core.live
                    .with_launch(&backend, |launch| launch.lease = Some(lease));
                core.unreserved.lock().remove(&sandbox);
                reserved += 1;
            }
        }
        if core.unreserved.lock().is_empty() {
            core.fence.clear(FenceReason::Unreserved);
        }
        reserved
    }

    /// Expiry: the live rows past their running deadline.
    fn expire(&self, now: i64) -> (usize, usize) {
        let core = &self.core;
        let mut expired = 0;
        let mut own = 0;
        for row in core.store.expired(now) {
            let sandbox = row.sandbox_id;
            if core.attempts.running(&sandbox) {
                continue;
            }
            if self.expiry_pauses(&row, now) {
                self.trim_before_own_pause(
                    &row,
                    OwnPauseCause::ExpiryPause,
                    row.record.deadline_ms,
                );
            }
            let Some(_lock) = core.locks.try_acquire(sandbox) else {
                continue;
            };
            if core.gate.state(&sandbox).is_some() || core.gate.in_inventory() {
                continue;
            }
            let Some(entry) = core.row(&sandbox) else {
                continue;
            };
            if !entry.state.has_deadline() || entry.record.deadline_ms > now {
                continue;
            }
            if entry.state == NodeState::Running
                && entry.record.lifecycle.on_expiry == ExpiryAction::Pause
            {
                let deadline = entry.record.deadline_ms;
                let retry = core.own_pauses.lock().get(&sandbox).copied();
                if retry.is_some_and(|retry| retry.anchor == deadline && retry.next_at_ms > now) {
                    continue;
                }
                // The policy of its mounts never allows this pause: a later try is refused too.
                if let Err(reason) = core.mounts.capturable(sandbox, CaptureKind::ExpiryPause) {
                    expired += usize::from(self.end_unpaused(&entry, &reason));
                    continue;
                }
                match self.own_pause(&entry, OwnPauseCause::ExpiryPause, deadline) {
                    OwnPause::Paused => own += 1,
                    OwnPause::Refused { reason } => {
                        let grace = core.settings.expiry_pause_grace.as_millis();
                        let grace = i64::try_from(grace).unwrap_or(i64::MAX);
                        if now.saturating_sub(deadline) >= grace {
                            expired += usize::from(self.end_unpaused(&entry, &reason));
                        }
                    }
                    OwnPause::HookAborted {
                        disks_alone_at_expiry,
                    } => {
                        // The hook's abort at an expiry kills the sandbox, unless the hook asks
                        // for a pause of the disks alone, which runs no hook; a kill follows
                        // where that pause fails.
                        if disks_alone_at_expiry
                            && let Some(entry) = core.row(&sandbox)
                            && entry.state == NodeState::Running
                            && self.own_pause(
                                &entry,
                                OwnPauseCause::ExpiryDiskPause,
                                entry.record.deadline_ms,
                            ) == OwnPause::Paused
                        {
                            own += 1;
                            continue;
                        }
                        let Some(entry) = core.row(&sandbox) else {
                            continue;
                        };
                        if entry.state != NodeState::Running {
                            continue;
                        }
                        // A failed fallback is not tried again: the kill ends it.
                        core.own_pauses.lock().remove(&sandbox);
                        if end_run(
                            &self.core,
                            &entry,
                            &OperationId::new_create(),
                            None,
                            Some("hook_aborted"),
                            false,
                        )
                        .is_ok()
                        {
                            expired += 1;
                        }
                    }
                    OwnPause::Failed => {}
                }
                continue;
            }
            let reason = match entry.state {
                NodeState::Creating | NodeState::Restoring => Some("budget_exhausted"),
                _ => None,
            };
            let unfiled = reason.is_some();
            match end_run(
                &self.core,
                &entry,
                &OperationId::new_create(),
                None,
                reason,
                unfiled,
            ) {
                Ok(_) => expired += 1,
                Err(error) => {
                    tracing::warn!(%sandbox, %error, "an expired run did not end; the next sweep retries");
                }
            }
        }
        (expired, own)
    }

    /// Idle pause, and the own pauses due for their retry.
    fn idle_pauses(&self, now: i64) -> (usize, usize) {
        let core = &self.core;
        let mut paused = 0;
        let mut failures = 0;
        for (sandbox, _, _) in core.live.sandboxes() {
            let Some(entry) = core.row(&sandbox) else {
                continue;
            };
            if entry.state != NodeState::Running || core.attempts.running(&sandbox) {
                continue;
            }
            let Some(idle) = self.idle_pause_due(&entry, now) else {
                continue;
            };
            self.trim_before_own_pause(&entry, OwnPauseCause::AutoPause, idle.anchor);
            let Some(_lock) = core.locks.try_acquire(sandbox) else {
                continue;
            };
            // Read again under the lock: the row may have changed since, and its guest may have
            // been trimmed for seconds, in which its owner came back.
            let due = core
                .row(&sandbox)
                .filter(|entry| entry.state == NodeState::Running)
                .and_then(|entry| Some((self.idle_pause_due(&entry, core.now_ms())?, entry)));
            let Some((idle, entry)) = due else {
                continue;
            };
            match self.own_pause(&entry, OwnPauseCause::AutoPause, idle.anchor) {
                OwnPause::Paused => paused += 1,
                OwnPause::Failed | OwnPause::Refused { .. } => failures += 1,
                OwnPause::HookAborted { .. } => {
                    // An idle sandbox whose hook aborts waits a whole idle timeout again.
                    let failed_at_ms = core.now_ms();
                    core.own_pauses.lock().insert(
                        sandbox,
                        OwnPauseRetry {
                            cause: OwnPauseCause::AutoPause,
                            anchor: now,
                            attempt: 0,
                            next_at_ms: now.saturating_add(idle.timeout_ms),
                            failed_at_ms,
                        },
                    );
                    failures += 1;
                }
            }
        }
        (paused, failures)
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
        if in_use {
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
        Some(IdlePause { anchor, timeout_ms })
    }

    /// Whether the sandbox of `row`, whose deadline passed, is to pause now, as far as can be seen
    /// without its lock.
    fn expiry_pauses(&self, row: &SandboxEntry, now: i64) -> bool {
        let core = &self.core;
        let (sandbox, deadline) = (row.sandbox_id, row.record.deadline_ms);
        let retry = core.own_pauses.lock().get(&sandbox).copied();
        row.state == NodeState::Running
            && row.record.lifecycle.on_expiry == ExpiryAction::Pause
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

    /// Whether the journal holds `operation` as failed.
    fn has_failed(&self, sandbox: &SandboxId, operation: &OperationId) -> bool {
        (self.core.operation(sandbox, operation))
            .ok()
            .flatten()
            .is_some_and(|entry| entry.record.phase == OperationPhase::Failed)
    }

    /// A node's own pause of a running row, under the caller's lock: a local pause under an
    /// operation derived from its cause, its anchor and its attempt. A failure that leaves the VM
    /// running is tried again after 10 s, doubling to 300 s, without end.
    fn own_pause(&self, entry: &Arc<SandboxEntry>, cause: OwnPauseCause, anchor: i64) -> OwnPause {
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
                OwnPauseCause::AutoPause => CaptureKind::IdlePause,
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
    fn end_unpaused(&self, entry: &Arc<SandboxEntry>, reason: &str) -> bool {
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

    /// Releases each hold of each delta root whose owner checkpoint is gone, once older than
    /// the orphan guard (and the terminal retention, where shorter): a capture holds its deltas
    /// before it publishes its directory. Answers how many went.
    fn release_orphan_holds(&self) -> usize {
        let core = &self.core;
        let grace = core
            .settings
            .orphan_age_guard
            .min(core.store.config().terminal_retention);
        let now = SystemTime::now();
        let mut released = 0;
        for root in core.shards.roots() {
            match agentrun_chains::recovery::sweep_orphan_holds(root, grace, now) {
                Ok(holds) if !holds.is_empty() => {
                    tracing::info!(
                        root = %root.path().display(),
                        holds = holds.len(),
                        "released the holds of checkpoints that are gone"
                    );
                    released += holds.len();
                }
                Ok(_) => {}
                Err(error) => {
                    tracing::warn!(
                        root = %root.path().display(),
                        %error,
                        "the holds of a delta root were not swept"
                    );
                }
            }
        }
        released
    }

    /// Removes each checkpoint directory no row, sealing step, artifact or publication job claims,
    /// and each staging directory, once older than the orphan guard: a capture places its
    /// directory before the commit that records it. A pass that cannot read every claim removes
    /// nothing. Answers the directories removed, and whether the pass was whole.
    fn remove_orphans(&self) -> (usize, bool) {
        let core = &self.core;
        let mut whole = true;
        let mut listing = Vec::new();
        // The claims are read after the listing, so a directory claimed in between is seen.
        for root in core.snapshots_dirs() {
            match fs::read_dir(&root).and_then(Iterator::collect::<io::Result<Vec<_>>>) {
                Ok(entries) => listing.extend(entries),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => {
                    tracing::warn!(root = %root.display(), %error, "a directory of checkpoints was not listed");
                    whole = false;
                }
            }
        }
        if listing.is_empty() {
            return (0, whole);
        }
        let named = core.store.named_checkpoints();
        let Some(claimed) = self.claimed_directories() else {
            return (0, false);
        };
        let guard = core.settings.orphan_age_guard;
        let candidates: Vec<_> = listing
            .into_iter()
            .filter(|item| item.file_name() != agentrun_chains::BOOT_FILE)
            .map(|item| (item.path(), item))
            .filter(|(path, _)| {
                let text = path.display().to_string();
                !named.directories.contains(&text) && !claimed.contains(&text)
            })
            .filter(|(_, item)| {
                item.metadata()
                    .and_then(|meta| meta.modified())
                    .ok()
                    .and_then(|modified| SystemTime::now().duration_since(modified).ok())
                    .is_some_and(|age| age >= guard)
            })
            .map(|(path, _)| path)
            .collect();
        if candidates.is_empty() {
            return (0, whole);
        }
        // Another spelling of a claimed path names the same directory.
        let mut held = std::collections::HashSet::new();
        for claim in named.directories.iter().chain(&claimed) {
            match fs::metadata(claim) {
                Ok(meta) => {
                    held.insert((meta.dev(), meta.ino()));
                }
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
                    ) => {}
                Err(error) => {
                    tracing::warn!(directory = %claim, %error, "a claimed checkpoint was not looked at: no unclaimed one is removed");
                    return (0, false);
                }
            }
        }
        let mut removed = 0;
        for path in candidates {
            if fs::metadata(&path).is_ok_and(|meta| held.contains(&(meta.dev(), meta.ino()))) {
                continue;
            }
            match remove_checkpoint(core, OperationId::new_create(), &path) {
                Ok(()) => removed += 1,
                Err(error) => tracing::warn!(%error, "an unclaimed checkpoint was not removed"),
            }
        }
        (removed, whole)
    }

    /// The directories the artifacts and the publication jobs claim, or none where a claim was
    /// not read.
    fn claimed_directories(&self) -> Option<std::collections::HashSet<String>> {
        let ended = crate::entry::claims::ended_phases();
        let claims = match self.core.store.node().read(|view| view.claims(&ended)) {
            Ok(claims) => claims,
            Err(error) => {
                tracing::warn!(%error, "the claims on checkpoints were not read: no unclaimed one is removed");
                return None;
            }
        };
        let mut whole = true;
        let mut directories = std::collections::HashSet::with_capacity(claims.len());
        for claim in &claims {
            match crate::entry::claims::claimed_directory(claim) {
                Ok(directory) => {
                    directories.insert(directory);
                }
                Err(reason) => {
                    tracing::warn!(
                        table = claim.table.as_str(),
                        key = %claim.key,
                        %reason,
                        "a claim on a checkpoint does not read: no unclaimed one is removed until an operator deletes its row (`agentrund claims`)"
                    );
                    whole = false;
                }
            }
        }
        whole.then_some(directories)
    }

    /// Records whether this pass over the unclaimed checkpoints was whole, and how long ago the
    /// last whole one was.
    fn note_orphan_pass(&self, whole: bool) {
        let mut last = self.core.orphans_swept.lock();
        if whole {
            *last = Instant::now();
        } else {
            METRICS.orphan_sweeps_incomplete_total.inc();
        }
        METRICS
            .orphan_sweep_age_seconds
            .set(i64::try_from(last.elapsed().as_secs()).unwrap_or(i64::MAX));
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
}

/// What an own pause did.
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
    Failed,
}

/// `first` doubled `attempt` times, at most `max`.
pub(crate) fn backoff(first: Duration, max: Duration, attempt: u32) -> Duration {
    let factor = 1u32.checked_shl(attempt.min(16)).unwrap_or(u32::MAX);
    first.saturating_mul(factor).min(max)
}

#[cfg(test)]
#[path = "sweep.test.rs"]
mod tests;
