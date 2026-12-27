//! The per-sandbox lock and the recovery gate.
//!
//! Every mutation takes the sandbox's one exclusive lock. Its access only decides what the
//! recovery gate refuses: `recovery` always passes; `kill` passes once the node holds the VM;
//! `mutate` is also refused while the guest has not answered since a restart and while a kill is
//! unrecorded. The gate is read before the wait and again once the lock is held, because a
//! restart's recovery may gate a sandbox while a call waits.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use agentrun_identity::SandboxId;
use ahash::{AHashMap, AHashSet};
use parking_lot::{Condvar, Mutex};

use crate::error::{EngineError, Result};

/// What a lock is taken for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Access {
    /// A lifecycle mutation.
    Mutate,
    /// A kill.
    Kill,
    /// Recovery, the sweep and the VMM exit watch: always passes the gate.
    Recovery,
}

/// Where a sandbox stands in a restart's recovery.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GateState {
    /// Inventory has not reached the sandbox: the node does not hold its VM yet.
    Unheld,
    /// The node holds the VM; its guest has not answered since the restart.
    Unsettled,
    /// A resume or a rollback that a previous process had under way is not finished yet: its
    /// guest may lack its mounts. Its row is not `running` until it is.
    Unfinished,
}

/// The recovery gate.
#[derive(Debug, Default)]
pub struct RecoveryGate {
    inventory: AtomicBool,
    sandboxes: Mutex<AHashMap<SandboxId, GateState>>,
    unrecorded: Mutex<AHashSet<SandboxId>>,
}

impl RecoveryGate {
    /// A gate that refuses nothing.
    pub fn new() -> Self {
        RecoveryGate::default()
    }

    /// Inventory runs: every access but recovery is refused.
    pub fn begin_inventory(&self) {
        self.inventory.store(true, Ordering::SeqCst);
    }

    /// Inventory ended: each sandbox answers by its own gate state.
    pub fn end_inventory(&self) {
        self.inventory.store(false, Ordering::SeqCst);
    }

    /// Whether inventory runs.
    pub fn in_inventory(&self) -> bool {
        self.inventory.load(Ordering::SeqCst)
    }

    /// Gates a sandbox.
    pub fn gate(&self, sandbox: SandboxId, state: GateState) {
        self.sandboxes.lock().insert(sandbox, state);
    }

    /// Opens a sandbox's gate.
    pub fn open(&self, sandbox: &SandboxId) {
        self.sandboxes.lock().remove(sandbox);
    }

    /// The gate state of a sandbox, if it is gated.
    pub fn state(&self, sandbox: &SandboxId) -> Option<GateState> {
        self.sandboxes.lock().get(sandbox).copied()
    }

    /// The sandboxes gated now.
    pub fn gated(&self) -> Vec<(SandboxId, GateState)> {
        self.sandboxes
            .lock()
            .iter()
            .map(|(sandbox, state)| (*sandbox, *state))
            .collect()
    }

    /// Records that a kill of the sandbox stands unrecorded.
    pub fn kill_unrecorded(&self, sandbox: SandboxId) {
        self.unrecorded.lock().insert(sandbox);
    }

    /// The unrecorded kill of the sandbox is recorded.
    pub fn kill_recorded(&self, sandbox: &SandboxId) {
        self.unrecorded.lock().remove(sandbox);
    }

    /// Whether a kill of the sandbox stands unrecorded.
    pub fn has_unrecorded_kill(&self, sandbox: &SandboxId) -> bool {
        self.unrecorded.lock().contains(sandbox)
    }

    /// Refuses `access` to `sandbox` where the gate says so.
    pub fn check(&self, sandbox: &SandboxId, access: Access) -> Result<()> {
        if access == Access::Recovery {
            return Ok(());
        }
        if self.in_inventory() {
            return Err(EngineError::recovering("its inventory"));
        }
        match (self.state(sandbox), access) {
            (Some(GateState::Unheld), _) => {
                return Err(EngineError::recovering(format!("sandbox {sandbox}")));
            }
            (Some(GateState::Unsettled), Access::Mutate) => {
                return Err(EngineError::recovering(format!(
                    "sandbox {sandbox}: its guest has not answered since the restart"
                )));
            }
            (Some(GateState::Unfinished), Access::Mutate) => {
                return Err(EngineError::recovering(format!(
                    "sandbox {sandbox}: its resume, which the restart interrupted, is not finished"
                )));
            }
            _ => {}
        }
        if access == Access::Mutate && self.has_unrecorded_kill(sandbox) {
            return Err(EngineError::recovering(format!(
                "sandbox {sandbox}: its kill is not recorded yet"
            )));
        }
        Ok(())
    }
}

#[derive(Debug, Default)]
struct Slot {
    held: Mutex<bool>,
    released: Condvar,
}

/// The per-sandbox locks.
#[derive(Debug, Default)]
pub struct SandboxLocks {
    slots: Mutex<AHashMap<SandboxId, Arc<Slot>>>,
}

impl SandboxLocks {
    /// No lock held.
    pub fn new() -> Self {
        SandboxLocks::default()
    }

    /// Takes the sandbox's lock for `access`, waiting while another call holds it. The gate is
    /// read before the wait and once the lock is held.
    pub fn acquire(
        &self,
        sandbox: SandboxId,
        access: Access,
        gate: &RecoveryGate,
    ) -> Result<SandboxGuard> {
        gate.check(&sandbox, access)?;
        let slot = Arc::clone(self.slots.lock().entry(sandbox).or_default());
        {
            let mut held = slot.held.lock();
            while *held {
                slot.released.wait(&mut held);
            }
            *held = true;
        }
        let guard = SandboxGuard { slot, sandbox };
        gate.check(&sandbox, access)?;
        Ok(guard)
    }

    /// Takes the lock for recovery, the sweep or a background step, waiting up to `patience`
    /// while another call holds it: none where it did not come free.
    pub fn acquire_within(&self, sandbox: SandboxId, patience: Duration) -> Option<SandboxGuard> {
        let until = Instant::now() + patience;
        let slot = Arc::clone(self.slots.lock().entry(sandbox).or_default());
        {
            let mut held = slot.held.lock();
            while *held {
                if slot.released.wait_until(&mut held, until).timed_out() && *held {
                    return None;
                }
            }
            *held = true;
        }
        Some(SandboxGuard { slot, sandbox })
    }

    /// Takes the lock only where no call holds it.
    pub fn try_acquire(&self, sandbox: SandboxId) -> Option<SandboxGuard> {
        let slot = Arc::clone(self.slots.lock().entry(sandbox).or_default());
        {
            let mut held = slot.held.lock();
            if *held {
                return None;
            }
            *held = true;
        }
        Some(SandboxGuard { slot, sandbox })
    }

    /// Whether a call holds the sandbox's lock.
    pub fn is_held(&self, sandbox: &SandboxId) -> bool {
        self.slots
            .lock()
            .get(sandbox)
            .is_some_and(|slot| *slot.held.lock())
    }

    /// Forgets the locks no call holds or waits for; answers how many it forgot.
    pub fn prune(&self) -> usize {
        let mut slots = self.slots.lock();
        let before = slots.len();
        slots.retain(|_, slot| Arc::strong_count(slot) > 1 || *slot.held.lock());
        before - slots.len()
    }

    /// The locks known now.
    pub fn len(&self) -> usize {
        self.slots.lock().len()
    }

    /// Whether no lock is known.
    pub fn is_empty(&self) -> bool {
        self.slots.lock().is_empty()
    }
}

/// A held sandbox lock. Dropping it releases the lock.
#[derive(Debug)]
pub struct SandboxGuard {
    slot: Arc<Slot>,
    sandbox: SandboxId,
}

impl SandboxGuard {
    /// The sandbox whose lock this is.
    pub fn sandbox(&self) -> SandboxId {
        self.sandbox
    }
}

impl Drop for SandboxGuard {
    fn drop(&mut self) {
        *self.slot.held.lock() = false;
        self.slot.released.notify_one();
    }
}

#[cfg(test)]
#[path = "locks.test.rs"]
mod tests;
