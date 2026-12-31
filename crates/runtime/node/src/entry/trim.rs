//! The trims before captures: a guest discards the free blocks of its disks, so that no
//! checkpoint, seal or publication holds what it deleted.
//!
//! - Every capture of a running guest asks for one first, with no lock of the sandbox held: a
//!   pause, the node's own pauses, a snapshot and a fork's source, a move, a protection round, a
//!   root-disk checkpoint and a template publication.
//! - A trim never fails its capture. One that did not run, or was not answered, is counted and
//!   logged. A request that the node has the operation of already is a repetition, and the guest
//!   trims nothing for it.
//! - A guest runs one trim at a time. A capture that comes while one runs waits for that one's end
//!   and takes it for its own.
//! - A capture that is stored for long takes a round: every free extent of every range once,
//!   however small, in turns of the same budget with a pause between them for the guest's own I/O.
//! - A template publication with its source's memory hands out the source's disk block for block,
//!   so its round has [`SWEEP_MOST`], and its answer says whether the guest swept everything.

use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_guest_wire::operations::{ReclaimGuestRequest, ReclaimResult, ReclaimStep};
use agentrun_identity::{OperationId, SandboxId};
use agentrun_vmm_driver::Driver;
use ahash::AHashMap;
use parking_lot::{Condvar, Mutex};

use crate::engine::Core;
use crate::entry::startup::{reclaim_bound, trim_request};
use crate::metrics::{METRICS, PHASES, PhaseLabel};

/// How long a round's turns go on; what they left then stays in the capture.
const ROUND_MOST: Duration = Duration::from_secs(60);
/// How long the turns of a round go on whose capture hands the disk itself to others.
pub(crate) const SWEEP_MOST: Duration = Duration::from_secs(600);
/// The pause between two turns of a round.
const ROUND_PAUSE: Duration = Duration::from_millis(50);

/// The trims that run, one for each guest.
#[derive(Debug, Default)]
pub(crate) struct Trims {
    running: Mutex<AHashMap<SandboxId, Arc<Flight>>>,
}

#[derive(Debug, Default)]
struct Flight {
    ended: Mutex<bool>,
    told: Condvar,
}

/// Ends the flight of a guest however its trim ends.
struct Ending<'a> {
    trims: &'a Trims,
    sandbox: SandboxId,
}

impl Drop for Ending<'_> {
    fn drop(&mut self) {
        if let Some(flight) = self.trims.running.lock().remove(&self.sandbox) {
            *flight.ended.lock() = true;
            flight.told.notify_all();
        }
    }
}

impl Trims {
    /// Runs `trim` for `sandbox` and gives its answer. Where one runs already, waits for its end
    /// instead, `most` at the longest, and gives none.
    fn run<T>(&self, sandbox: SandboxId, most: Duration, trim: impl FnOnce() -> T) -> Option<T> {
        let flight = {
            let mut running = self.running.lock();
            let flight = running.get(&sandbox).cloned();
            if flight.is_none() {
                running.insert(sandbox, Arc::default());
            }
            flight
        };
        let Some(flight) = flight else {
            let _ending = Ending {
                trims: self,
                sandbox,
            };
            return Some(trim());
        };
        let until = Instant::now() + most;
        let mut ended = flight.ended.lock();
        while !*ended && !flight.told.wait_until(&mut ended, until).timed_out() {}
        None
    }
}

/// Has the running guest of `sandbox` trim its disks before a capture of `operation`: one `fstrim`
/// within the trim's budget, which goes on where the last one stopped.
pub(crate) fn trim_before_capture<D: Driver + 'static>(
    core: &Core<D>,
    sandbox: SandboxId,
    operation: OperationId,
) {
    if !is_known(core, sandbox, operation) {
        ask(core, sandbox, format!("{operation}:capture-trim"), None);
    }
}

/// Has the running guest of `sandbox` trim every free extent of its disks once before a capture of
/// `operation` that is stored for long.
pub(crate) fn trim_whole_before_capture<D: Driver + 'static>(
    core: &Core<D>,
    sandbox: SandboxId,
    operation: OperationId,
) {
    if !is_known(core, sandbox, operation) {
        sweep(core, sandbox, operation, Instant::now() + ROUND_MOST);
    }
}

/// The same before a capture whose disk others read block for block, [`SWEEP_MOST`] long and not
/// past `deadline`. Whether the guest swept every free extent of every range: not where it did not
/// end in time, where a filesystem of it discards nothing, or where the capture is made already.
pub(crate) fn sweep_before_capture<D: Driver + 'static>(
    core: &Core<D>,
    sandbox: SandboxId,
    operation: OperationId,
    deadline: Instant,
) -> bool {
    let until = deadline.min(Instant::now() + SWEEP_MOST);
    let swept = !is_known(core, sandbox, operation) && sweep(core, sandbox, operation, until);
    if !swept {
        METRICS.capture_sweeps_unfinished_total.inc();
        tracing::warn!(%sandbox, %operation, "a capture whose disk others read may hold blocks of deleted files");
    }
    swept
}

/// The turns of one round until `until`; whether the guest swept every range.
fn sweep<D: Driver + 'static>(
    core: &Core<D>,
    sandbox: SandboxId,
    operation: OperationId,
    until: Instant,
) -> bool {
    let round = operation.to_string();
    for turn in 0u32.. {
        let key = format!("{operation}:capture-trim-{turn}");
        // A trim that another capture started leaves the round where it is.
        match ask(core, sandbox, key, Some(&round)) {
            Asked::Answered(ReclaimResult::Ran) => return true,
            Asked::Answered(ReclaimResult::TimedOut) | Asked::Joined => {}
            Asked::Answered(_) | Asked::Unanswered => return false,
        }
        if Instant::now() >= until {
            return false;
        }
        std::thread::sleep(ROUND_PAUSE);
    }
    false
}

/// Whether the node has `operation` already: its capture is made, or was refused.
fn is_known<D: Driver + 'static>(
    core: &Core<D>,
    sandbox: SandboxId,
    operation: OperationId,
) -> bool {
    let journaled = core.operation(&sandbox, &operation);
    let cut = || core.store.node().read(|view| view.rootfs_cut(&operation));
    journaled.is_ok_and(|entry| entry.is_some()) || cut().is_ok_and(|row| row.is_some())
}

/// What became of one trim.
enum Asked {
    /// The guest answered.
    Answered(ReclaimResult),
    /// Another capture's trim ran, and ended or outlasted the wait.
    Joined,
    /// The guest runs no more, or did not answer.
    Unanswered,
}

/// One trim of the guest of `sandbox` under `key`, of `round` where one is named.
fn ask<D: Driver + 'static>(
    core: &Core<D>,
    sandbox: SandboxId,
    key: String,
    round: Option<&str>,
) -> Asked {
    if !core.guest_profile().reclaim {
        return Asked::Unanswered;
    }
    let Some(entry) = core.row(&sandbox) else {
        return Asked::Unanswered;
    };
    if entry.state != agentrun_node_store::NodeState::Running {
        return Asked::Unanswered;
    }
    let Some((backend, generation)) = core.live.filed(&sandbox) else {
        return Asked::Unanswered;
    };
    let Some(target) = core.target(&entry, backend, generation) else {
        return Asked::Unanswered;
    };
    let plan = &core.settings.startup_build;
    let request = ReclaimGuestRequest {
        trim_round: round.map(str::to_owned),
        ..trim_request(generation.0, plan)
    };
    let bound = reclaim_bound(plan.trim_budget, 1);
    let started = Instant::now();
    let answered = core.trims.run(sandbox, bound, || {
        core.guest.reclaim(&target, &key, &request, bound)
    });
    PHASES.observe(PhaseLabel::CaptureTrim, started.elapsed());
    let outcomes = match answered {
        None => {
            METRICS.capture_trims_joined_total.inc();
            return Asked::Joined;
        }
        Some(Ok(outcomes)) => outcomes,
        Some(Err(error)) => {
            METRICS.capture_trims_failed_total.inc();
            tracing::info!(%sandbox, %error, "a capture's trim was not answered");
            return Asked::Unanswered;
        }
    };
    let trimmed = outcomes.iter().find(|o| o.step == ReclaimStep::Fstrim);
    let Some(trimmed) = trimmed else {
        METRICS.capture_trims_failed_total.inc();
        tracing::info!(%sandbox, "a capture's trim answered no fstrim");
        return Asked::Unanswered;
    };
    let bytes = trimmed.bytes.unwrap_or(0);
    METRICS.capture_trim_bytes_total.add(bytes);
    if trimmed.outcome != ReclaimResult::Ran {
        METRICS.capture_trims_unfinished_total.inc();
        tracing::info!(%sandbox, outcome = ?trimmed.outcome, "a capture's trim did not run to its end");
    }
    Asked::Answered(trimmed.outcome)
}

#[cfg(test)]
#[path = "trim.test.rs"]
mod tests;
