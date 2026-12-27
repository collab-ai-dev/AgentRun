//! What the node owes the networks of its running sandboxes: a step that did not hold is done
//! again until it does.
//!
//! - A run with no open admission: one that goes on after a capture, that a restart adopted, or
//!   that a new mark epoch admits again, and whose admission did not open. Its binding says
//!   `pending`, with the reason, until one opens; then the guest gets the live mounts it could
//!   not be asked for without a network.
//! - An open admission that the network plane did not take back after a restart.
//! - A binding `closing`: the kernel refused the close of a live update that failed, so a gate of
//!   it may pass still.
//! - A binding `transferring` once a restart ended: the kernel had committed a live update whose
//!   publication the previous process did not see. It is `applied` when the egress worker serves
//!   the replacement, which it is stated as every other admission is.
//! - A binding whose network a resume opened again after its close: it stands as recorded.
//!
//! A pass each second takes the sandboxes that are due, at most [`MOST`], each under its lock,
//! which it does not wait for. One that is not done is due again after [`AGAIN`]'s first, then
//! twice as long, its second at most.

use std::time::{Duration, Instant};

use agentrun_identity::{OperationId, SandboxId};
use agentrun_mounts::live::GuestLiveMount;
use agentrun_net::{AdmissionPhase, NET_METRICS};
use agentrun_node_store::{NodeState, SandboxEntry};
use agentrun_vmm_driver::Driver;
use ahash::AHashMap;
use parking_lot::Mutex;

use crate::engine::{Core, Engine};
use crate::entry::admit::{binding_of, reopen_admission_with, section_of, standing};
use crate::entry::capture_mounts::MOUNTS_BOUND;
use crate::entry::reads::BindingPhase;
use crate::error::Result;
use crate::subsystems::GuestTarget;

/// The most sandboxes a pass takes.
const MOST: usize = 8;

/// How long after a try the next is due: at first, and at most.
const AGAIN: (Duration, Duration) = (Duration::from_secs(1), Duration::from_secs(30));

/// How often the pass runs.
pub(crate) const EVERY: Duration = Duration::from_secs(1);

/// The live mounts of a run whose admission did not open: what it forwards, and what its guest
/// mounts once it is served.
#[derive(Clone, Debug)]
pub(crate) struct Unserved {
    pub(crate) forwards: Vec<(u16, u16)>,
    pub(crate) mounts: Vec<GuestLiveMount>,
    /// The guest, where the run names its execution.
    pub(crate) target: Option<GuestTarget>,
}

#[derive(Debug)]
struct Owed {
    due: Instant,
    wait: Duration,
    /// Why the run has no network, where that is what is owed.
    missing: Option<String>,
    unserved: Option<Unserved>,
}

/// The sandboxes whose network is owed something.
#[derive(Debug, Default)]
pub(crate) struct NetworkMends {
    owed: Mutex<AHashMap<SandboxId, Owed>>,
}

impl NetworkMends {
    /// The live update of the network of `sandbox` is not settled: its row says how it stands.
    pub(crate) fn owe(&self, sandbox: SandboxId) {
        self.put(sandbox, |_| {});
    }

    /// The run of `sandbox` goes on with no network, for `reason`, and without what `unserved`
    /// names.
    pub(crate) fn owe_network(
        &self,
        sandbox: SandboxId,
        reason: String,
        unserved: Option<Unserved>,
    ) {
        self.put(sandbox, |owed| {
            owed.missing = Some(reason);
            owed.unserved = unserved;
        });
    }

    fn put(&self, sandbox: SandboxId, write: impl FnOnce(&mut Owed)) {
        let mut owed = self.owed.lock();
        let entry = owed.entry(sandbox).or_insert_with(|| Owed {
            due: Instant::now(),
            wait: AGAIN.0,
            missing: None,
            unserved: None,
        });
        (entry.due, entry.wait) = (Instant::now(), AGAIN.0);
        write(entry);
        observe(&owed);
    }

    /// Why the run of `sandbox` has no network now, where it has none.
    pub(crate) fn missing(&self, sandbox: &SandboxId) -> Option<String> {
        self.owed.lock().get(sandbox)?.missing.clone()
    }

    /// The live mounts the guest of `sandbox` waits for.
    pub(crate) fn unserved(&self, sandbox: &SandboxId) -> Option<Unserved> {
        self.owed.lock().get(sandbox)?.unserved.clone()
    }

    /// The network of `sandbox` is owed nothing: a run of it has just opened one, or it has no
    /// run any more.
    pub(crate) fn done(&self, sandbox: &SandboxId) {
        let mut owed = self.owed.lock();
        if owed.remove(sandbox).is_some() {
            observe(&owed);
        }
    }

    /// The network of `sandbox` was closed by decision. What its guest did not mount waits for
    /// the update that opens another.
    pub(crate) fn closed(&self, sandbox: &SandboxId) {
        if self.unserved(sandbox).is_none() {
            self.done(sandbox);
        }
    }

    /// The next try of `sandbox` comes with the next pass: another call held it.
    fn soon(&self, sandbox: &SandboxId, now: Instant) {
        if let Some(owed) = self.owed.lock().get_mut(sandbox) {
            (owed.due, owed.wait) = (now + EVERY, AGAIN.0);
        }
    }

    /// At most `most` sandboxes that are due at `now`, those that waited longest first. Each is
    /// due again later, unless it is done.
    fn due(&self, now: Instant, most: usize) -> Vec<SandboxId> {
        let mut owed = self.owed.lock();
        let waiting = owed.iter().filter(|(_, owed)| owed.due <= now);
        let mut due: Vec<_> = waiting
            .map(|(sandbox, owed)| (owed.due, *sandbox))
            .collect();
        due.sort_unstable_by_key(|(due, _)| *due);
        due.truncate(most);
        for (_, sandbox) in &due {
            if let Some(owed) = owed.get_mut(sandbox) {
                owed.due = now + owed.wait;
                owed.wait = (owed.wait * 2).min(AGAIN.1);
            }
        }
        due.into_iter().map(|(_, sandbox)| sandbox).collect()
    }
}

/// Counts the runs with no network.
fn observe(owed: &AHashMap<SandboxId, Owed>) {
    let missing = owed.values().filter(|owed| owed.missing.is_some()).count();
    NET_METRICS.runs_without_network(missing);
}

/// At the end of recovery: every running sandbox whose binding an earlier process left closing
/// or transferring, and every one whose run has no open admission.
pub(crate) fn owe_at_start<D: Driver + 'static>(core: &Core<D>) {
    for entry in core.store.live_rows() {
        let sandbox = entry.sandbox_id;
        let Some(section) = section_of(&entry).filter(|_| entry.state == NodeState::Running) else {
            continue;
        };
        if section
            .update
            .as_ref()
            .is_some_and(|update| update.in_flight())
        {
            core.network_mends.owe(sandbox);
        }
        if section.is_closed() || core.network_mends.missing(&sandbox).is_some() {
            continue;
        }
        let open = standing(core, &sandbox)
            .is_ok_and(|held| held.is_some_and(|(phase, _)| phase == AdmissionPhase::Open));
        if !open {
            let reason = "its network was not open as the node started".to_owned();
            core.network_mends.owe_network(sandbox, reason, None);
        }
    }
}

impl<D: Driver + 'static> Engine<D> {
    /// One pass over the networks that are owed something and due; answers those done.
    pub fn mend_networks(&self) -> usize {
        self.mend_networks_at(Instant::now())
    }

    pub(crate) fn mend_networks_at(&self, now: Instant) -> usize {
        let core = &self.core;
        let mut done = 0;
        for sandbox in core.network_mends.due(now, MOST) {
            let Some(_lock) = core.locks.try_acquire(sandbox) else {
                core.network_mends.soon(&sandbox, now);
                continue;
            };
            match self.mend_network(sandbox) {
                Ok(true) => {
                    core.network_mends.done(&sandbox);
                    done += 1;
                }
                Ok(false) => {}
                Err(error) => {
                    tracing::warn!(%sandbox, %error, "a running sandbox's network is not as it should be: it is tried again");
                }
            }
        }
        done
    }

    /// Does what the network of `sandbox` is owed, whose lock is held; whether nothing is left.
    fn mend_network(&self, sandbox: SandboxId) -> Result<bool> {
        let core = &self.core;
        // A run that stopped closed its network, and its next one opens it.
        let Some(entry) = core.row(&sandbox).filter(|entry| {
            let generation = entry.record.execution_generation;
            let filed = core.live.filed(&sandbox);
            entry.state == NodeState::Running && filed.is_some_and(|(_, runs)| runs == generation)
        }) else {
            return Ok(true);
        };
        let Some(section) = section_of(&entry) else {
            return Ok(true);
        };
        if core.network_mends.missing(&sandbox).is_some() && !section.is_closed() {
            self.mend_admission(&entry)?;
        }
        let Some(phase) = section.update.as_ref().map(|update| update.phase) else {
            return Ok(true);
        };
        let open = match standing(core, &sandbox)? {
            Some((AdmissionPhase::Open, admission)) => Some(admission),
            _ => None,
        };
        match (phase, open) {
            (BindingPhase::Closing, _) => {
                let deadline = Instant::now() + AGAIN.0;
                self.finish_close(&entry, &section, deadline)?;
            }
            (BindingPhase::Transferring, Some(admission)) => {
                if let Err(reason) = core.network.await_served(&admission, Instant::now()) {
                    tracing::debug!(%sandbox, %reason, "a committed live update waits for its egress worker");
                    return Ok(false);
                }
                self.stands(&entry, &section)?;
            }
            (BindingPhase::Closed, Some(_)) => {
                self.stands(&entry, &section)?;
            }
            (BindingPhase::Closed, None) => {
                return Ok(core.network_mends.unserved(&sandbox).is_none());
            }
            _ => {}
        }
        Ok(true)
    }

    /// Gives the run of `entry` the network it goes on without: an admission recorded open is
    /// stated again, and any other is replaced. Then its guest mounts what waited for it.
    fn mend_admission(&self, entry: &SandboxEntry) -> Result<()> {
        let core = &self.core;
        let sandbox = entry.sandbox_id;
        if binding_of(entry).is_none() {
            return Ok(());
        }
        let unserved = core.network_mends.unserved(&sandbox);
        let operation = OperationId::new_create();
        match standing(core, &sandbox)? {
            Some((AdmissionPhase::Open, admission)) => {
                core.network.admit(&admission).map_err(|error| {
                    Core::<D>::subsystem("network plane", "state an admission again", error)
                })?;
            }
            _ => {
                let forwards = unserved
                    .as_ref()
                    .map(|unserved| unserved.forwards.as_slice());
                let generation = entry.record.execution_generation.0;
                reopen_admission_with(core, &operation, entry, generation, forwards)?;
            }
        }
        tracing::info!(%sandbox, "a run that went on without a network has one again");
        let mounts = unserved.filter(|unserved| !unserved.mounts.is_empty());
        if let Some((mounts, target)) = mounts.and_then(|u| Some((u.mounts, u.target?))) {
            let deadline = Instant::now() + MOUNTS_BOUND;
            crate::entry::capture_mounts::mount_again_live(
                core, &target, &operation, &mounts, deadline,
            );
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "network_mend.test.rs"]
mod tests;
