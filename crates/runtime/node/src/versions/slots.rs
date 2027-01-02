//! The open stores of a node, one object for each directory, and the queue of the stores that
//! wait for a compaction.
//!
//! The lock of the map is held to find or make a slot and for nothing else. A slot has a lock
//! of its own, under which the first caller opens the store while others of the same sandbox
//! wait: while one store opens, a call of any other sandbox passes.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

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

/// How many threads of a node compact its stores. More of them put more I/O beside the guests:
/// the age of the queue's oldest entry says whether one is too few.
pub const COMPACT_THREADS: usize = 1;

/// How a turn of a store ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AfterTurn {
    /// The store is as it should be until its next event.
    Rests,
    /// It has more to do: its next turn comes behind the stores that wait.
    Again,
    /// The node had no room for its fold: it waits until somebody asks for it again.
    WaitsForRoom,
}

/// The stores that wait for a turn of their compaction. A store is in the queue at most once: an
/// event for a store that waits already adds nothing, and one for the store that is being worked
/// on puts it in again behind the others. A store has one turn at a time, whatever the number of
/// threads. The event that finds too few threads starts one, and a thread ends when it finds
/// nothing to take: "there is nothing to take" and "there is one thread less" are one step under
/// the queue's lock, so no event falls between them.
#[derive(Debug)]
pub struct CompactQueue {
    threads: usize,
    state: Mutex<QueueState>,
}

#[derive(Debug, Default)]
struct QueueState {
    /// The stores that wait, each with the time since when.
    waiting: VecDeque<(SandboxId, Instant)>,
    queued: AHashSet<SandboxId>,
    working: AHashSet<SandboxId>,
    /// The stores whose fold found no room.
    without_room: AHashSet<SandboxId>,
    threads: usize,
}

impl Default for CompactQueue {
    fn default() -> Self {
        CompactQueue::new(COMPACT_THREADS)
    }
}

impl QueueState {
    fn put(&mut self, sandbox: SandboxId) {
        self.without_room.remove(&sandbox);
        if self.queued.insert(sandbox) {
            self.waiting.push_back((sandbox, Instant::now()));
        }
    }
}

impl CompactQueue {
    /// A queue that at most `threads` threads work, and at least one.
    pub fn new(threads: usize) -> Self {
        CompactQueue {
            threads: threads.max(1),
            state: Mutex::default(),
        }
    }

    /// An event of the store of `sandbox`. `true` where the caller has to start a thread that
    /// works the queue.
    #[must_use = "the caller starts the worker where this is true"]
    pub fn push(&self, sandbox: SandboxId) -> bool {
        let mut state = self.state.lock();
        state.put(sandbox);
        let starts = state.threads < self.threads;
        state.threads += usize::from(starts);
        starts
    }

    /// The next store for a working thread, which ends its turn by [`Self::done`]; or `None`:
    /// the thread ends, and the next event starts a new one. A store that has its turn on
    /// another thread is passed over: that thread takes it afterwards.
    pub fn next(&self) -> Option<SandboxId> {
        let mut state = self.state.lock();
        let at = (state.waiting.iter()).position(|(one, _)| !state.working.contains(one));
        match at.and_then(|at| state.waiting.remove(at)) {
            Some((sandbox, _)) => {
                state.queued.remove(&sandbox);
                state.working.insert(sandbox);
                Some(sandbox)
            }
            None => {
                state.threads = state.threads.saturating_sub(1);
                None
            }
        }
    }

    /// The turn of `sandbox` is over.
    pub fn done(&self, sandbox: SandboxId, after: AfterTurn) {
        let mut state = self.state.lock();
        state.working.remove(&sandbox);
        match after {
            AfterTurn::Rests => {}
            AfterTurn::Again => state.put(sandbox),
            AfterTurn::WaitsForRoom => {
                // An event that came meanwhile has it in the queue already.
                if !state.queued.contains(&sandbox) {
                    state.without_room.insert(sandbox);
                }
            }
        }
    }

    /// The stores whose fold found no room: the caller queues each again.
    pub fn take_without_room(&self) -> Vec<SandboxId> {
        self.state.lock().without_room.drain().collect()
    }

    /// Whether no thread works the queue: every turn that an event asked for is over.
    #[cfg(test)]
    pub(crate) fn rests(&self) -> bool {
        self.state.lock().threads == 0
    }

    /// How many stores wait, those without room among them, and since when the first of the
    /// queue does.
    pub fn waiting(&self) -> (usize, Option<Instant>) {
        let state = self.state.lock();
        (
            state.waiting.len() + state.without_room.len(),
            state.waiting.front().map(|(_, since)| *since),
        )
    }
}

#[cfg(test)]
#[path = "slots.test.rs"]
mod tests;
