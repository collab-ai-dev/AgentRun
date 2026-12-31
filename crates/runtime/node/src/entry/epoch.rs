//! The retirement of a spent mark epoch. Each mark is handed out once an epoch; when at most
//! 1/1024 of the range is left (or a retirement was left unfinished), a start retires the epoch:
//! it records the epoch retiring (no mark is handed out meanwhile), closes every admission, waits
//! for the network process to say the retired ones are gone, takes the proof that no socket of
//! the range is left (its TCP connections cut first), and only then begins the next epoch and
//! admits again every running guest whose admission it closed. A proof that fails leaves the
//! epoch retiring: a thread of its own finishes it later, while the node serves with its traffic
//! degraded.

use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use agentrun_identity::OperationId;
use agentrun_net::AdmissionPhase;
use agentrun_node_store::NodeState;
use agentrun_vmm_driver::Driver;

use crate::engine::{Access, Core};
use crate::entry::admit::{
    Forwards, binding_of, close_admission, put_marks, reopen_admission_with, resumed,
};
use crate::entry::network_mend::OwedMounts;

/// How long a start waits for the network process to say the retired admissions are gone.
pub(crate) const RETIRED_WAIT: Duration = Duration::from_secs(30);
/// The retry's first pause.
pub(crate) const RETRY_FIRST: Duration = Duration::from_secs(1);
/// The retry's longest pause.
pub(crate) const RETRY_MOST: Duration = Duration::from_secs(60);
/// How often the wait asks the network plane, and the proof's settle takes it again.
const POLL: Duration = Duration::from_millis(100);
/// How long the proof settles: a socket its cut destroyed, or one a worker closes as its
/// admission retires, may still be listed for a moment, so a proof that finds sockets left is
/// taken again until none is or this passes.
pub(crate) const PROOF_SETTLE: Duration = Duration::from_secs(2);

/// What a retirement came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Retirement {
    /// The epoch has marks enough left, and none was retiring.
    NotDue,
    /// The epoch was retired and the next begun.
    Retired {
        /// The epoch retired.
        epoch: u64,
        /// The admissions closed.
        closed: usize,
        /// The running guests admitted again.
        readmitted: usize,
    },
    /// The epoch stays retiring: why.
    Unfinished(String),
}

/// Retires the epoch where it is due, waiting up to `wait` for its admissions to be gone.
pub(crate) fn retire_if_due<D: Driver + 'static>(core: &Core<D>, wait: Duration) -> Retirement {
    let operation = OperationId::new_create();
    {
        let _recording = core.marks.recording.lock();
        let mut ledger = core.marks.ledger.lock();
        let ledger = match resumed(core, &mut ledger) {
            Ok(ledger) => ledger,
            Err(error) => return Retirement::Unfinished(format!("the ledger: {error}")),
        };
        if !ledger.should_retire() {
            return Retirement::NotDue;
        }
        if !ledger.retiring() {
            let state = ledger.begin_retirement();
            if let Err(error) = put_marks(core, &operation, &state) {
                return Retirement::Unfinished(format!("the retiring epoch's record: {error}"));
            }
        }
        core.marks.set_retiring(true);
    }
    finish(core, wait)
}

/// Finishes a retiring epoch: every admission still open or closing closed, the retired ones
/// gone (up to `wait`), the proof taken, the next epoch begun and the running guests admitted
/// again.
pub(crate) fn finish<D: Driver + 'static>(core: &Core<D>, wait: Duration) -> Retirement {
    let operation = OperationId::new_create();
    let (epoch, range) = {
        let mut ledger = core.marks.ledger.lock();
        match resumed(core, &mut ledger) {
            Ok(ledger) if ledger.retiring() => (ledger.epoch(), ledger.range()),
            Ok(_) => return Retirement::NotDue,
            Err(error) => return Retirement::Unfinished(format!("the ledger: {error}")),
        }
    };
    // A retry closes again what an earlier pass left closing.
    let closed = match close_every_admission(core, &operation) {
        Ok(closed) => closed,
        Err(reason) => return Retirement::Unfinished(reason),
    };
    let until = Instant::now() + wait;
    loop {
        let left = core.network.retiring_admissions(epoch.get());
        if left == 0 {
            break;
        }
        if Instant::now() >= until {
            tracing::warn!(
                epoch = epoch.get(),
                left,
                "the network process has not said every retired admission is gone"
            );
            break;
        }
        std::thread::sleep(POLL);
    }
    if let Err(refusal) = settled_proof(core, range) {
        return Retirement::Unfinished(refusal);
    }
    {
        let _recording = core.marks.recording.lock();
        let mut ledger = core.marks.ledger.lock();
        let ledger = match resumed(core, &mut ledger) {
            Ok(ledger) => ledger,
            Err(error) => return Retirement::Unfinished(format!("the ledger: {error}")),
        };
        let mut next = ledger.clone();
        let state = next.next_epoch();
        if let Err(error) = put_marks(core, &operation, &state) {
            return Retirement::Unfinished(format!("the next epoch's record: {error}"));
        }
        *ledger = next;
        crate::entry::admit::publish_remaining(ledger);
        // The traffic stays degraded until the running guests are admitted again.
        core.marks.set_readmitting(true);
        core.marks.set_retiring(false);
    }
    tracing::info!(
        epoch = epoch.get(),
        next = epoch.get().saturating_add(1),
        "no socket of the retiring epoch is left: the next epoch begins and the running guests are admitted again"
    );
    let readmitted = readmit(core, &operation);
    core.marks.set_readmitting(false);
    Retirement::Retired {
        epoch: epoch.get(),
        closed,
        readmitted,
    }
}

/// Takes the proof that no socket of `range` is left, again every [`POLL`] while it finds some,
/// for up to [`PROOF_SETTLE`]: the refusal of the last proof where sockets stay.
fn settled_proof<D: Driver + 'static>(
    core: &Core<D>,
    range: agentrun_net::MarkRange,
) -> Result<(), String> {
    let until = Instant::now() + PROOF_SETTLE;
    let (mut host, mut hub) = (0, 0);
    loop {
        let proof = core
            .network
            .prove_epoch_retired(range)
            .map_err(|error| format!("the proof: {error}"))?;
        host += proof.host.destroyed;
        hub += proof.hub.destroyed;
        match proof.refusal() {
            None => {
                tracing::debug!(host, hub, "the retiring epoch's connections were cut");
                return Ok(());
            }
            Some(refusal) if Instant::now() >= until => return Err(refusal),
            Some(_) => std::thread::sleep(POLL),
        }
    }
}

/// Closes every admission not yet retired, each under its sandbox's lock; a close the plane
/// refused fails the pass.
fn close_every_admission<D: Driver + 'static>(
    core: &Core<D>,
    operation: &OperationId,
) -> Result<usize, String> {
    let mut closed = 0;
    for shard in core.store.shards() {
        let admissions = shard
            .read(|view| view.admissions())
            .map_err(|error| format!("the admissions do not read: {error}"))?;
        for row in admissions {
            if AdmissionPhase::read(&row.phase) == AdmissionPhase::Retired {
                continue;
            }
            let sandbox = row.sandbox_id;
            let _lock = core
                .lock(sandbox, Access::Recovery)
                .map_err(|error| format!("{sandbox} is not locked: {error}"))?;
            match close_admission(core, operation, sandbox) {
                Ok(true) => closed += 1,
                Ok(false) => return Err(format!("the admission of {sandbox} stays closing")),
                Err(error) => return Err(format!("the admission of {sandbox}: {error}")),
            }
        }
    }
    Ok(closed)
}

/// Admits again each running guest that binds a network, runs the generation the node holds,
/// and has no open admission: warm stock is admitted at its take.
fn readmit<D: Driver + 'static>(core: &Core<D>, operation: &OperationId) -> usize {
    let mut readmitted = 0;
    for entry in core.store.live_rows() {
        let sandbox = entry.sandbox_id;
        if entry.state != NodeState::Running || binding_of(&entry).is_none() {
            continue;
        }
        let Ok(_lock) = core.lock(sandbox, Access::Recovery) else {
            continue;
        };
        // The row as it stands under the lock.
        let Some(entry) = core.row(&sandbox) else {
            continue;
        };
        let generation = entry.record.execution_generation;
        let runs = entry.state == NodeState::Running
            && core
                .live
                .filed(&sandbox)
                .is_some_and(|(_, filed)| filed == generation);
        if !runs {
            continue;
        }
        let open = core
            .store
            .shard_for(&sandbox)
            .read(|view| view.admission(&sandbox))
            .ok()
            .flatten()
            .is_some_and(|row| AdmissionPhase::read(&row.phase) == AdmissionPhase::Open);
        if open {
            continue;
        }
        let forwards = Forwards::Unchanged;
        match reopen_admission_with(core, operation, &entry, generation.0, forwards) {
            Ok(Some(_)) => readmitted += 1,
            Ok(None) => {}
            Err(error) => {
                tracing::warn!(%sandbox, %error, "a running guest was not admitted again: it is tried again");
                core.network_mends
                    .owe_network(sandbox, error.to_string(), OwedMounts::default());
            }
        }
    }
    readmitted
}

/// Finishes a retirement a start left unfinished on a thread of its own: a pause of
/// [`RETRY_FIRST`], doubling to [`RETRY_MOST`], before each pass, until the epoch is retired or
/// the engine is gone.
pub(crate) fn retry_retirement<D: Driver + 'static>(core: Weak<Core<D>>) {
    let spawned = std::thread::Builder::new()
        .name("epoch-retirement".into())
        .spawn(move || {
            let mut pause = RETRY_FIRST;
            loop {
                std::thread::sleep(pause);
                let Some(core) = core.upgrade() else {
                    return;
                };
                if core.check_alive().is_err() || !core.marks.retiring() {
                    return;
                }
                match finish(&core, Duration::ZERO) {
                    Retirement::Retired {
                        epoch,
                        closed,
                        readmitted,
                    } => {
                        tracing::info!(
                            epoch,
                            closed,
                            readmitted,
                            "the spent mark epoch was retired while it served, and the next begun"
                        );
                        return;
                    }
                    Retirement::NotDue => return,
                    Retirement::Unfinished(reason) => {
                        tracing::warn!(%reason, "the spent mark epoch could not be retired yet");
                    }
                }
                drop(core);
                pause = (pause * 2).min(RETRY_MOST);
            }
        });
    if let Err(error) = spawned {
        tracing::error!(%error, "the epoch's retirement retry did not start");
    }
}

/// Retires the epoch at a start where it is due, and has the retry finish one left unfinished.
pub(crate) fn retire_at_start<D: Driver + 'static>(core: &Arc<Core<D>>, wait: Duration) {
    match retire_if_due(core, wait) {
        Retirement::NotDue => {}
        Retirement::Retired {
            epoch,
            closed,
            readmitted,
        } => tracing::info!(
            epoch,
            closed,
            readmitted,
            "the spent mark epoch was retired and the next begun"
        ),
        Retirement::Unfinished(reason) => {
            tracing::warn!(%reason, "the spent mark epoch could not be retired at start");
            if core.marks.retiring() {
                retry_retirement(Arc::downgrade(core));
            }
        }
    }
}

#[cfg(test)]
#[path = "epoch.test.rs"]
mod tests;
