//! The per-sandbox lock and the recovery gate.
//!
//! Every mutation takes the sandbox's one exclusive lock. Its access only decides what the
//! recovery gate refuses: `recovery` always passes; `kill` passes once inventory ended, also of a
//! sandbox whose VM the node does not hold yet, for a kill binds the VM itself; `mutate` is also
//! refused while the node does not hold the VM, while the guest has not answered since a restart
//! and while a kill is unrecorded. The gate is read before the wait and again once the lock is
//! held, because a restart's recovery may gate a sandbox while a call waits.
//!
//! An operation that waits for long and changes nothing meanwhile, as a move between the copies of
//! its rounds, lends its lock ([`SandboxLocks::lend`]): one [`Access::Beside`] at a time runs then,
//! which writes the row and never touches the VM. The lender reads the row again afterwards. All
//! others wait for the lock itself.
//!
//! A try that told nothing leaves its sandbox gated, on its own clock: 1 s to the next try,
//! doubling to 300 s, for as long as it takes. A refusal names the wait to the next try.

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
    /// A mutation of the row alone (a touch, a patch, a network policy): as [`Access::Mutate`],
    /// and it also runs beside an operation that lent its lock.
    Beside,
    /// A kill.
    Kill,
    /// Recovery, the sweep and the VMM exit watch: always passes the gate.
    Recovery,
}

/// Where a sandbox stands in a restart's recovery.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GateState {
    /// The node does not hold the VM of the sandbox yet: a call that recovers its row failed and
    /// proved nothing. The row stands as the previous process left it.
    Unheld,
    /// The node holds the VM; its guest has not answered since the restart.
    Unsettled,
    /// An operation that a previous process had under way is not finished yet: a resume or a
    /// rollback, whose guest may lack its mounts, or a capture that runs again.
    Unfinished,
}

/// The wait after a sandbox's first try that told nothing; it doubles to [`LONGEST_WAIT`].
const FIRST_WAIT: Duration = Duration::from_secs(1);
const LONGEST_WAIT: Duration = Duration::from_secs(300);

/// A gated sandbox.
#[derive(Debug)]
struct Gated {
    state: GateState,
    /// The tries that told nothing.
    tries: u32,
    /// When it is tried again; at once where it was not tried yet.
    next: Option<Instant>,
    /// What the last try said.
    why: Option<String>,
    /// Since when a try of it runs.
    trying: Option<Instant>,
    /// Whether a try found a VM of the sandbox. What a create or a restore is recorded as hangs
    /// on it, and the VM may be gone by the next try.
    saw_a_vm: bool,
}

impl Gated {
    fn new(state: GateState) -> Self {
        Gated {
            state,
            tries: 0,
            next: None,
            why: None,
            trying: None,
            saw_a_vm: false,
        }
    }

    /// Puts the next try off, by the tries before, and answers by how long.
    fn put_off(&mut self, sandbox: &SandboxId, now: Instant, why: String) -> Duration {
        let wait = wait_after(self.tries, sandbox);
        self.tries = self.tries.saturating_add(1);
        self.next = Some(now + wait);
        self.why = Some(why);
        self.trying = None;
        wait
    }
}

/// What is known of a sandbox that the node does not hold, from the tries before.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HeldBack {
    /// The tries that told nothing.
    pub tries: u32,
    /// Whether one of them found a VM of the sandbox.
    pub saw_a_vm: bool,
}

/// The wait after `tries` tries that told nothing, up to a fifth longer by the sandbox, so that
/// those a loaded host failed together are not asked together again.
fn wait_after(tries: u32, sandbox: &SandboxId) -> Duration {
    let wait = FIRST_WAIT
        .saturating_mul(1 << tries.min(16))
        .min(LONGEST_WAIT);
    let spread = sandbox.to_string().bytes().fold(0u32, |sum, byte| {
        sum.wrapping_mul(31).wrapping_add(u32::from(byte))
    });
    wait + wait / 5 * (spread % 100) / 100
}

/// The recovery gate.
#[derive(Debug, Default)]
pub struct RecoveryGate {
    inventory: AtomicBool,
    sandboxes: Mutex<AHashMap<SandboxId, Gated>>,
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

    /// Gates a sandbox, to be tried at once.
    pub fn gate(&self, sandbox: SandboxId, state: GateState) {
        self.sandboxes.lock().insert(sandbox, Gated::new(state));
    }

    /// A try of the sandbox told nothing, for the reason `why`: it is made again after the wait
    /// answered. None where the sandbox is not gated in `state` any more: another call settled it.
    pub fn put_off(
        &self,
        sandbox: SandboxId,
        state: GateState,
        now: Instant,
        why: String,
    ) -> Option<Duration> {
        let mut sandboxes = self.sandboxes.lock();
        let gated = sandboxes
            .get_mut(&sandbox)
            .filter(|gated| gated.state == state)?;
        Some(gated.put_off(&sandbox, now, why))
    }

    /// Gates a sandbox as [`GateState::Unheld`] for the reason `why`, whatever it was gated as,
    /// and answers the wait to its next try. `before` is what the tries before knew of it.
    pub fn hold_back(
        &self,
        sandbox: SandboxId,
        before: HeldBack,
        now: Instant,
        why: String,
    ) -> Duration {
        let mut gated = Gated::new(GateState::Unheld);
        gated.tries = before.tries;
        gated.saw_a_vm = before.saw_a_vm;
        let wait = gated.put_off(&sandbox, now, why);
        self.sandboxes.lock().insert(sandbox, gated);
        wait
    }

    /// What the tries before know of a sandbox that the node does not hold; none of one that is
    /// not [`GateState::Unheld`].
    pub fn held_back(&self, sandbox: &SandboxId) -> Option<HeldBack> {
        let sandboxes = self.sandboxes.lock();
        let gated = sandboxes.get(sandbox)?;
        (gated.state == GateState::Unheld).then_some(HeldBack {
            tries: gated.tries,
            saw_a_vm: gated.saw_a_vm,
        })
    }

    /// Takes a sandbox gated in `state` for a try. False where it is not gated so any more, or
    /// another try of it runs.
    pub fn begin_try(&self, sandbox: &SandboxId, state: GateState, now: Instant) -> bool {
        let mut sandboxes = self.sandboxes.lock();
        let free = sandboxes
            .get_mut(sandbox)
            .filter(|gated| gated.state == state && gated.trying.is_none());
        free.map(|gated| gated.trying = Some(now)).is_some()
    }

    /// The try that runs longest, with when it began.
    pub fn oldest_try(&self) -> Option<(SandboxId, Instant)> {
        self.sandboxes
            .lock()
            .iter()
            .filter_map(|(sandbox, gated)| Some((*sandbox, gated.trying?)))
            .min_by_key(|(_, began)| *began)
    }

    /// The sandboxes gated in `state` whose next try is due at `now` and that no try runs of,
    /// the longest due first.
    pub fn due(&self, state: GateState, now: Instant) -> Vec<SandboxId> {
        let mut due: Vec<_> = self
            .sandboxes
            .lock()
            .iter()
            .filter(|(_, gated)| {
                gated.state == state
                    && gated.trying.is_none()
                    && gated.next.is_none_or(|next| next <= now)
            })
            .map(|(sandbox, gated)| (gated.next, *sandbox))
            .collect();
        due.sort_unstable();
        due.into_iter().map(|(_, sandbox)| sandbox).collect()
    }

    /// How many sandboxes are gated in `state`.
    pub fn count(&self, state: GateState) -> usize {
        self.sandboxes
            .lock()
            .values()
            .filter(|gated| gated.state == state)
            .count()
    }

    /// Opens a sandbox's gate.
    pub fn open(&self, sandbox: &SandboxId) {
        self.sandboxes.lock().remove(sandbox);
    }

    /// Opens the gate of a sandbox that is still gated in `state`; whether it was.
    pub fn settled(&self, sandbox: &SandboxId, state: GateState) -> bool {
        let mut sandboxes = self.sandboxes.lock();
        let is = sandboxes
            .get(sandbox)
            .is_some_and(|gated| gated.state == state);
        if is {
            sandboxes.remove(sandbox);
        }
        is
    }

    /// The gate state of a sandbox, if it is gated.
    pub fn state(&self, sandbox: &SandboxId) -> Option<GateState> {
        self.sandboxes.lock().get(sandbox).map(|gated| gated.state)
    }

    /// The sandboxes gated now.
    pub fn gated(&self) -> Vec<(SandboxId, GateState)> {
        self.sandboxes
            .lock()
            .iter()
            .map(|(sandbox, gated)| (*sandbox, gated.state))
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
        if access == Access::Kill {
            return Ok(());
        }
        if let Some(gated) = self.sandboxes.lock().get(sandbox) {
            let lacks = match gated.state {
                GateState::Unheld => "the node does not hold its VM yet since the restart",
                GateState::Unsettled => "its guest has not answered since the restart",
                GateState::Unfinished => {
                    "its operation, which the restart interrupted, is not finished"
                }
            };
            let why = gated.why.as_deref().map(|why| format!(" ({why})"));
            let what = format!("sandbox {sandbox}: {lacks}{}", why.unwrap_or_default());
            let wait = gated
                .next
                .map(|next| next.saturating_duration_since(Instant::now()));
            return Err(EngineError::recovering_for(what, wait));
        }
        if self.has_unrecorded_kill(sandbox) {
            return Err(EngineError::recovering(format!(
                "sandbox {sandbox}: its kill is not recorded yet"
            )));
        }
        Ok(())
    }
}

/// How a sandbox's lock is held.
#[derive(Clone, Copy, Debug, Default)]
struct Held {
    /// A call has it.
    owned: bool,
    /// That call lent it.
    lent: bool,
    /// Another runs on what was lent.
    beside: bool,
}

impl Held {
    /// Whether a call of `access` may have it now, and whether as a loan.
    fn free_for(self, access: Access) -> Option<bool> {
        match self {
            Held { owned: false, .. } => Some(false),
            Held {
                lent: true,
                beside: false,
                ..
            } if access == Access::Beside => Some(true),
            _ => None,
        }
    }

    fn enter(&mut self, beside: bool) {
        match beside {
            true => self.beside = true,
            false => self.owned = true,
        }
    }
}

#[derive(Debug, Default)]
struct Slot {
    held: Mutex<Held>,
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
        let beside = {
            let mut held = slot.held.lock();
            loop {
                if let Some(beside) = held.free_for(access) {
                    held.enter(beside);
                    break beside;
                }
                slot.released.wait(&mut held);
            }
        };
        let guard = SandboxGuard {
            slot,
            sandbox,
            beside,
        };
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
            while held.owned {
                if slot.released.wait_until(&mut held, until).timed_out() && held.owned {
                    return None;
                }
            }
            held.owned = true;
        }
        Some(SandboxGuard {
            slot,
            sandbox,
            beside: false,
        })
    }

    /// Takes the lock only where no call holds it.
    pub fn try_acquire(&self, sandbox: SandboxId) -> Option<SandboxGuard> {
        let slot = Arc::clone(self.slots.lock().entry(sandbox).or_default());
        {
            let mut held = slot.held.lock();
            if held.owned {
                return None;
            }
            held.owned = true;
        }
        Some(SandboxGuard {
            slot,
            sandbox,
            beside: false,
        })
    }

    /// Lends the lock of `sandbox`, which the caller holds, until the answer is dropped; that
    /// waits for the call that runs on it then.
    pub fn lend(&self, sandbox: SandboxId) -> Lent {
        let slot = Arc::clone(self.slots.lock().entry(sandbox).or_default());
        slot.held.lock().lent = true;
        slot.released.notify_all();
        Lent { slot }
    }

    /// Whether a call holds the sandbox's lock.
    pub fn is_held(&self, sandbox: &SandboxId) -> bool {
        self.slots
            .lock()
            .get(sandbox)
            .is_some_and(|slot| slot.held.lock().owned)
    }

    /// Forgets the locks no call holds or waits for; answers how many it forgot.
    pub fn prune(&self) -> usize {
        let mut slots = self.slots.lock();
        let before = slots.len();
        slots.retain(|_, slot| Arc::strong_count(slot) > 1 || slot.held.lock().owned);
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
    /// Another call lent it.
    beside: bool,
}

/// A lock that its holder lent. Dropping it takes the lock back whole.
#[derive(Debug)]
pub struct Lent {
    slot: Arc<Slot>,
}

impl Drop for Lent {
    fn drop(&mut self) {
        let mut held = self.slot.held.lock();
        held.lent = false;
        while held.beside {
            self.slot.released.wait(&mut held);
        }
    }
}

impl SandboxGuard {
    /// The sandbox whose lock this is.
    pub fn sandbox(&self) -> SandboxId {
        self.sandbox
    }
}

impl Drop for SandboxGuard {
    fn drop(&mut self) {
        {
            let mut held = self.slot.held.lock();
            match self.beside {
                true => held.beside = false,
                false => held.owned = false,
            }
        }
        // Who waits may each wait for something else: the lock, a loan, or its end.
        self.slot.released.notify_all();
    }
}

#[cfg(test)]
#[path = "locks.test.rs"]
mod tests;
