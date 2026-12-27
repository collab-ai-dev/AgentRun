//! What the node owes the networks of its running sandboxes: a step that did not hold is done
//! again until it does.
//!
//! - A binding `closing`: the kernel refused the close of a live update that failed, so a gate of
//!   it may pass still.
//! - A binding `transferring` once a restart ended: the kernel had committed a live update whose
//!   publication the previous process did not see. It is `applied` when the egress worker serves
//!   the replacement, which it is stated as every other admission is.
//! - A binding whose network a resume opened again after its close: it stands as recorded.
//!
//! A pass each second takes the sandboxes that are due, at most [`MOST`], each under its lock.
//! One that is not done is due again after [`AGAIN`]'s first, then twice as long, its second at
//! most.

use std::time::{Duration, Instant};

use agentrun_identity::SandboxId;
use agentrun_net::AdmissionPhase;
use agentrun_node_store::NodeState;
use agentrun_vmm_driver::Driver;
use ahash::AHashMap;
use parking_lot::Mutex;

use crate::engine::{Access, Core, Engine};
use crate::entry::admit::{section_of, standing};
use crate::entry::reads::BindingPhase;
use crate::error::Result;

/// The most sandboxes a pass takes.
const MOST: usize = 8;

/// How long after a try the next is due: at first, and at most.
const AGAIN: (Duration, Duration) = (Duration::from_secs(1), Duration::from_secs(30));

/// How often the pass runs.
pub(crate) const EVERY: Duration = Duration::from_secs(1);

#[derive(Debug)]
struct Owed {
    due: Instant,
    wait: Duration,
}

/// The sandboxes whose network is owed something; what, their rows say.
#[derive(Debug, Default)]
pub(crate) struct NetworkMends {
    owed: Mutex<AHashMap<SandboxId, Owed>>,
}

impl NetworkMends {
    /// The network of `sandbox` is owed something, from now on.
    pub(crate) fn owe(&self, sandbox: SandboxId) {
        let (due, wait) = (Instant::now(), AGAIN.0);
        self.owed.lock().insert(sandbox, Owed { due, wait });
    }

    fn done(&self, sandbox: &SandboxId) {
        self.owed.lock().remove(sandbox);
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

/// At the end of recovery: every running sandbox whose binding an earlier process left closing
/// or transferring.
pub(crate) fn owe_at_start<D: Driver + 'static>(core: &Core<D>) {
    for entry in core.store.live_rows() {
        let update = section_of(&entry).and_then(|section| section.update);
        if entry.state == NodeState::Running && update.is_some_and(|update| update.in_flight()) {
            core.network_mends.owe(entry.sandbox_id);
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
            let Ok(_lock) = core.lock(sandbox, Access::Recovery) else {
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
        let Some(entry) = core
            .row(&sandbox)
            .filter(|entry| entry.state == NodeState::Running)
        else {
            return Ok(true);
        };
        let Some(section) = section_of(&entry) else {
            return Ok(true);
        };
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
            _ => {}
        }
        Ok(true)
    }
}

#[cfg(test)]
#[path = "network_mend.test.rs"]
mod tests;
