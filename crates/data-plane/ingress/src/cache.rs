//! A bounded cache keyed by sandbox, for hints that most requests do not find: split into shards,
//! each under its own lock and on its own cache line, with the length outside the lock.
//!
//! In a healthy cell nearly every sandbox is on the node it was born on, so the caches of moved
//! and refused ones are almost empty, and a read of an empty shard is one load of a word nobody
//! writes. A full shard lets its oldest entry go: a route is written once and stays right, and an
//! order of use would put a write into each read. A removed entry leaves its place in the queue
//! behind; the stamp tells that place from the one of a later entry of the same sandbox.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};

use agentrun_identity::SandboxId;
use crossbeam_utils::CachePadded;
use parking_lot::Mutex;

/// The shards of a cache at most.
pub const SHARDS: usize = 64;

/// The entries a shard holds at least, unless the whole cache is smaller: a small cache cut into
/// tiny parts would let entries go while other parts are empty.
const SHARD_ENTRIES: usize = 64;

struct Inner<V> {
    entries: ahash::AHashMap<SandboxId, (V, u64)>,
    order: VecDeque<(SandboxId, u64)>,
    next_stamp: u64,
}

struct Shard<V> {
    /// The entries, written under the lock and read without it.
    len: AtomicUsize,
    inner: Mutex<Inner<V>>,
}

/// The cache.
pub struct Cache<V> {
    shards: Box<[CachePadded<Shard<V>>]>,
    per_shard: usize,
    hasher: ahash::RandomState,
}

impl<V> std::fmt::Debug for Cache<V> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Cache")
            .field("shards", &self.shards.len())
            .field("per_shard", &self.per_shard)
            .finish_non_exhaustive()
    }
}

impl<V: Clone> Cache<V> {
    /// A cache of about `entries` entries.
    pub fn new(entries: usize) -> Self {
        let shards = (entries / SHARD_ENTRIES).clamp(1, SHARDS);
        Cache {
            shards: (0..shards)
                .map(|_| {
                    CachePadded::new(Shard {
                        len: AtomicUsize::new(0),
                        inner: Mutex::new(Inner {
                            entries: ahash::AHashMap::new(),
                            order: VecDeque::new(),
                            next_stamp: 0,
                        }),
                    })
                })
                .collect(),
            per_shard: entries.div_ceil(shards).max(1),
            // Its keys are random: a client that chooses sandbox IDs cannot aim at one shard.
            hasher: ahash::RandomState::new(),
        }
    }

    fn shard(&self, key: &SandboxId) -> &Shard<V> {
        // Not a power of two: a remainder, no mask.
        let index = self.hasher.hash_one(key) % self.shards.len() as u64;
        &self.shards[usize::try_from(index).unwrap_or(0)]
    }

    /// The entry of `key`.
    pub fn get(&self, key: &SandboxId) -> Option<V> {
        let shard = self.shard(key);
        if shard.len.load(Ordering::Acquire) == 0 {
            return None;
        }
        let inner = shard.inner.lock();
        inner.entries.get(key).map(|(value, _)| value.clone())
    }

    /// Sets the entry of `key`; a full shard lets its oldest entry go.
    pub fn insert(&self, key: SandboxId, value: V) {
        let shard = self.shard(&key);
        let mut inner = shard.inner.lock();
        let inner = &mut *inner;
        if let Some((held, _)) = inner.entries.get_mut(&key) {
            *held = value;
            return;
        }
        let stamp = inner.next_stamp;
        inner.next_stamp = stamp.wrapping_add(1);
        inner.entries.insert(key, (value, stamp));
        inner.order.push_back((key, stamp));
        while inner.entries.len() > self.per_shard {
            let Some((oldest, stamp)) = inner.order.pop_front() else {
                break;
            };
            if is_current(&inner.entries, &oldest, stamp) {
                inner.entries.remove(&oldest);
            }
        }
        if inner.order.len() > 2 * self.per_shard {
            let entries = &inner.entries;
            inner
                .order
                .retain(|(key, stamp)| is_current(entries, key, *stamp));
        }
        shard.len.store(inner.entries.len(), Ordering::Release);
    }

    /// Removes the entry of `key` when `pred` holds of it.
    pub fn remove_if(&self, key: &SandboxId, pred: impl FnOnce(&V) -> bool) {
        let shard = self.shard(key);
        if shard.len.load(Ordering::Acquire) == 0 {
            return;
        }
        let mut inner = shard.inner.lock();
        if inner.entries.get(key).is_some_and(|(value, _)| pred(value)) {
            inner.entries.remove(key);
            shard.len.store(inner.entries.len(), Ordering::Release);
        }
    }

    /// Keeps the entries `keep` holds of, one shard at a time; answers how many went.
    pub fn retain(&self, mut keep: impl FnMut(&V) -> bool) -> usize {
        let mut gone = 0;
        for shard in &self.shards {
            if shard.len.load(Ordering::Acquire) == 0 {
                continue;
            }
            let mut inner = shard.inner.lock();
            let before = inner.entries.len();
            inner.entries.retain(|_, (value, _)| keep(value));
            gone += before - inner.entries.len();
            shard.len.store(inner.entries.len(), Ordering::Release);
        }
        gone
    }

    /// The entries.
    pub fn len(&self) -> usize {
        self.shards
            .iter()
            .map(|shard| shard.len.load(Ordering::Relaxed))
            .sum()
    }

    /// Whether the cache holds nothing.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Whether a place of the queue is the one of the entry held now.
fn is_current<V>(
    entries: &ahash::AHashMap<SandboxId, (V, u64)>,
    key: &SandboxId,
    stamp: u64,
) -> bool {
    entries.get(key).is_some_and(|(_, held)| *held == stamp)
}

#[cfg(test)]
#[path = "cache.test.rs"]
mod tests;
