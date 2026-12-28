//! The open stores of a node, one object for each directory, and the queue of the stores that
//! wait for a compaction.
//!
//! The lock of the map is held to find or make a slot and for nothing else. A slot has a lock
//! of its own, under which the first caller opens the store while others of the same sandbox
//! wait: while one store opens, a call of any other sandbox passes.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use agentrun_identity::SandboxId;
use ahash::{AHashMap, AHashSet};
use parking_lot::Mutex;

use super::error::Result;
use super::store::VersionStore;

/// One store that every caller of its sandbox shares.
pub type Shared = Arc<Mutex<VersionStore>>;

/// The slot of one sandbox.
#[derive(Debug, Default)]
struct Slot {
    opened: Mutex<Option<Shared>>,
    used_at_ms: AtomicU64,
}

/// The stores of a node.
#[derive(Debug, Default)]
pub struct Stores {
    slots: Mutex<AHashMap<SandboxId, Arc<Slot>>>,
}

impl Stores {
    /// The store of `sandbox`, opened by `open` where no caller opened it before. `open`
    /// answers `None` for a sandbox that has no store and wants none made; nothing is kept then.
    pub fn get(
        &self,
        sandbox: SandboxId,
        now_ms: u64,
        open: impl FnOnce() -> Result<Option<VersionStore>>,
    ) -> Result<Option<Shared>> {
        let slot = Arc::clone(self.slots.lock().entry(sandbox).or_default());
        slot.used_at_ms.fetch_max(now_ms, Ordering::Relaxed);
        let mut opened = slot.opened.lock();
        if let Some(store) = opened.as_ref() {
            return Ok(Some(Arc::clone(store)));
        }
        match open() {
            Ok(Some(store)) => {
                let store = Arc::new(Mutex::new(store));
                *opened = Some(Arc::clone(&store));
                Ok(Some(store))
            }
            other => {
                drop(opened);
                self.forget_empty(sandbox, &slot);
                other.map(|_| None)
            }
        }
    }

    /// The store of `sandbox` where it is open.
    pub fn opened(&self, sandbox: SandboxId) -> Option<Shared> {
        let slot = Arc::clone(self.slots.lock().get(&sandbox)?);
        slot.opened.lock().as_ref().map(Arc::clone)
    }

    /// How many stores are open.
    pub fn open_count(&self) -> usize {
        let slots: Vec<Arc<Slot>> = self.slots.lock().values().cloned().collect();
        slots
            .iter()
            .filter(|slot| slot.opened.lock().is_some())
            .count()
    }

    /// Closes each store that no call used since `before_ms`, that nobody holds now, and that
    /// `keep` does not ask to stay open (a store with something on its way to the origin).
    /// Answers the sandboxes whose store was closed: the next call opens it again.
    pub fn close_unused(
        &self,
        before_ms: u64,
        keep: impl Fn(&VersionStore) -> bool,
    ) -> Vec<SandboxId> {
        let slots: Vec<(SandboxId, Arc<Slot>)> = self
            .slots
            .lock()
            .iter()
            .map(|(sandbox, slot)| (*sandbox, Arc::clone(slot)))
            .collect();
        let mut closed = Vec::new();
        for (sandbox, slot) in slots {
            if slot.used_at_ms.load(Ordering::Relaxed) >= before_ms {
                continue;
            }
            // Only under the slot's own lock, and only where nobody holds the object: else two
            // objects would exist for one directory.
            let mut opened = slot.opened.lock();
            let idle = opened
                .as_ref()
                .is_some_and(|store| Arc::strong_count(store) == 1 && !keep(&store.lock()));
            if idle {
                *opened = None;
                closed.push(sandbox);
            }
            drop(opened);
            self.forget_empty(sandbox, &slot);
        }
        closed
    }

    /// Takes the store of an ended sandbox out of the map. Answers it where nobody else holds
    /// it, for the caller to end; else `None`, and the holder's call goes on over a store that
    /// no later call finds.
    pub fn remove(&self, sandbox: SandboxId) -> Option<VersionStore> {
        let slot = self.slots.lock().remove(&sandbox)?;
        let store = slot.opened.lock().take()?;
        Arc::try_unwrap(store).ok().map(Mutex::into_inner)
    }

    /// Drops the slot of `sandbox` where it holds no store and nobody else has it in hand.
    fn forget_empty(&self, sandbox: SandboxId, slot: &Arc<Slot>) {
        let mut slots = self.slots.lock();
        // The map and this caller: two holders.
        if Arc::strong_count(slot) == 2 && slot.opened.lock().is_none() {
            slots.remove(&sandbox);
        }
    }
}

/// The stores that wait for a compaction. A store is in the queue at most once: an event for a
/// store that waits already adds nothing, and one for the store that is being worked on puts
/// it in again behind the others. One thread works the queue: the event that finds none starts
/// it, and it ends when the queue is empty. "The queue is empty" and "there is no thread any
/// more" are one step under the queue's lock, so no event falls between them.
#[derive(Debug, Default)]
pub struct CompactQueue {
    state: Mutex<QueueState>,
}

#[derive(Debug, Default)]
struct QueueState {
    waiting: VecDeque<SandboxId>,
    queued: AHashSet<SandboxId>,
    working: bool,
}

impl CompactQueue {
    /// An event of the store of `sandbox`. `true` where the caller has to start the thread
    /// that works the queue.
    #[must_use = "the caller starts the worker where this is true"]
    pub fn push(&self, sandbox: SandboxId) -> bool {
        let mut state = self.state.lock();
        if state.queued.insert(sandbox) {
            state.waiting.push_back(sandbox);
        }
        !std::mem::replace(&mut state.working, true)
    }

    /// The next store for the working thread, or `None`: the thread ends, and the next event
    /// starts a new one.
    pub fn next(&self) -> Option<SandboxId> {
        let mut state = self.state.lock();
        match state.waiting.pop_front() {
            Some(sandbox) => {
                state.queued.remove(&sandbox);
                Some(sandbox)
            }
            None => {
                state.working = false;
                None
            }
        }
    }

    /// How many stores wait.
    pub fn len(&self) -> usize {
        self.state.lock().waiting.len()
    }

    /// Whether no store waits.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[cfg(test)]
#[path = "slots.test.rs"]
mod tests;
