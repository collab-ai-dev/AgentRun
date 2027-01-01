//! The process's decoded block cache: the decoded blocks of compressed layers, shared by every
//! reader of the process and bounded in bytes (`remote.decoded_cache_mib`).
//!
//! A block is keyed by its object, where its frame lies, the lengths either side of the decode
//! and how it was encoded, so blocks of different objects, places or codecs never stand for one
//! another. The cache holds each block as the decoder left it and serves it by a copy.
//!
//! Each shard admits and evicts by S3-FIFO: a small queue of a tenth of the shard, which an
//! unread block leaves as a ghost key, a main queue a read block moves into and may pass
//! through up to [`MAX_READS`] times, and ghost keys that admit a returning block straight to
//! the main queue. A hit takes its shard's lock **shared** and marks the read with relaxed
//! atomics, so the hot template's blocks are read by many queue threads at once; a block at
//! full credit read within its age writes nothing at all.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};
use std::time::Duration;

use agentrun_layer_codec::{BlockKey, Decoded, DecodedBlocks};
use ahash::{AHashMap, RandomState};

/// How often the cache is aged.
pub const AGE_INTERVAL: Duration = Duration::from_secs(60);

/// The ages a block may go unread before it is released.
pub const IDLE_AGES: u64 = 2;

/// The bytes a shard holds at least: 64 blocks of 64 KiB.
const MIN_SHARD_BYTES: usize = 64 * 64 * 1024;

/// The shards of the largest cache.
const MAX_SHARDS: usize = 64;

/// The tenths of a shard its small queue holds.
const SMALL_TENTHS: usize = 1;

/// The passes a block may make through the main queue before it is evicted.
const MAX_READS: u8 = 3;

/// What a block costs beside its bytes: its table slot, its queue key and its ghost keys.
pub const ENTRY_OVERHEAD: usize = 256;

/// What an ageing released.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Released {
    /// Blocks no read touched within the ages.
    pub blocks: u64,
    /// Their bytes, as the cache charged them.
    pub bytes: u64,
}

/// What the cache holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DecodedReport {
    /// Its bound, in bytes.
    pub capacity_bytes: u64,
    /// The bytes it holds, as it charges them.
    pub held_bytes: u64,
    /// The blocks it holds.
    pub blocks: u64,
    /// Reads it answered.
    pub hits: u64,
    /// Reads it did not hold.
    pub misses: u64,
    /// Blocks decoded though the cache had them by then: another reader was faster.
    pub duplicates: u64,
}

/// A block the cache holds.
#[derive(Debug)]
struct Entry {
    block: Arc<Decoded>,
    /// What it is charged: its allocation and its bookkeeping.
    bytes: usize,
    /// Its credit: reads since it was admitted, at most [`MAX_READS`].
    reads: AtomicU8,
    /// The age of its last read.
    age: AtomicU64,
    /// Whether it stands in the small queue.
    small: bool,
}

/// One shard's blocks, its two queues and its ghosts. Every count is kept as blocks move, so
/// no step under the shard's write lock walks a queue.
#[derive(Debug, Default)]
struct State {
    blocks: AHashMap<BlockKey, Entry>,
    small: VecDeque<BlockKey>,
    main: VecDeque<BlockKey>,
    /// Keys let go from the small queue unread, each with when: a block that comes back while
    /// its key is here enters the main queue.
    ghosts: AHashMap<BlockKey, u64>,
    /// The ghosts in the order they were let go; one a block came back for stays here until it
    /// is trimmed, told apart by its time.
    ghost_order: VecDeque<(BlockKey, u64)>,
    ghost_clock: u64,
    /// The bytes of the blocks in the small queue, as charged.
    small_bytes: usize,
    held: usize,
}

/// A shard: its blocks behind a read-write lock, and its tallies on its own cache lines.
#[repr(align(128))]
#[derive(Debug)]
struct Shard {
    state: RwLock<State>,
    hits: AtomicU64,
    misses: AtomicU64,
    duplicates: AtomicU64,
    /// The age the shard counts from; a read marks its block with it.
    age: AtomicU64,
    /// The bytes it holds at most.
    capacity: usize,
}

/// Seeds the shard of a key is hashed with.
const SHARD_SEEDS: (u64, u64, u64, u64) = (
    0x243f_6a88_85a3_08d3,
    0x1319_8a2e_0370_7344,
    0xa409_3822_299f_31d0,
    0x082e_fa98_ec4e_6c89,
);

/// The decoded blocks of one process.
#[derive(Debug)]
pub struct DecodedCache {
    shards: Vec<Shard>,
    hasher: RandomState,
    capacity: usize,
    /// The hits, misses and duplicates that the process's families have counted so far.
    told: [AtomicU64; 3],
}

impl DecodedCache {
    /// A cache of `capacity_bytes`, in `capacity_bytes / 4 MiB` shards (1 to 64, rounded down
    /// to a power of two).
    pub fn new(capacity_bytes: usize) -> Self {
        let shards = (capacity_bytes / MIN_SHARD_BYTES)
            .clamp(1, MAX_SHARDS)
            .next_power_of_two()
            .min(MAX_SHARDS);
        let shards = if shards * MIN_SHARD_BYTES > capacity_bytes.max(MIN_SHARD_BYTES) {
            (shards / 2).max(1)
        } else {
            shards
        };
        let each = capacity_bytes / shards;
        DecodedCache {
            shards: (0..shards)
                .map(|_| Shard {
                    state: RwLock::new(State::default()),
                    hits: AtomicU64::new(0),
                    misses: AtomicU64::new(0),
                    duplicates: AtomicU64::new(0),
                    age: AtomicU64::new(0),
                    capacity: each,
                })
                .collect(),
            hasher: RandomState::with_seeds(
                SHARD_SEEDS.0,
                SHARD_SEEDS.1,
                SHARD_SEEDS.2,
                SHARD_SEEDS.3,
            ),
            capacity: capacity_bytes,
            told: Default::default(),
        }
    }

    /// A cache of `mib` mebibytes; none at 0, where the process keeps no decoded block.
    pub fn of_mib(mib: u64) -> Option<Arc<Self>> {
        let bytes = usize::try_from(mib.saturating_mul(1 << 20)).unwrap_or(usize::MAX);
        (bytes > 0).then(|| Arc::new(DecodedCache::new(bytes)))
    }

    /// Its bound, in bytes.
    pub fn capacity_bytes(&self) -> usize {
        self.capacity
    }

    /// Its shards.
    pub fn shards(&self) -> usize {
        self.shards.len()
    }

    fn shard(&self, key: &BlockKey) -> &Shard {
        let hash = self.hasher.hash_one(key);
        let index = (hash % self.shards.len() as u64) as usize;
        // The index is within the shards by construction.
        &self.shards[index.min(self.shards.len() - 1)]
    }

    /// Releases every block no read touched for `idle_ages` ages, and trims the ghosts.
    pub fn age(&self, idle_ages: u64) -> Released {
        let mut released = Released::default();
        for shard in &self.shards {
            let now = shard.age.fetch_add(1, Ordering::Relaxed) + 1;
            let freed = release_unread(&mut write(&shard.state), now, idle_ages);
            released.blocks += freed.blocks;
            released.bytes += freed.bytes;
        }
        released
    }

    /// What it holds and how its reads went.
    pub fn report(&self) -> DecodedReport {
        let mut report = DecodedReport {
            capacity_bytes: self.capacity as u64,
            ..DecodedReport::default()
        };
        for shard in &self.shards {
            report.hits += shard.hits.load(Ordering::Relaxed);
            report.misses += shard.misses.load(Ordering::Relaxed);
            report.duplicates += shard.duplicates.load(Ordering::Relaxed);
            let state = read(&shard.state);
            report.held_bytes += state.held as u64;
            report.blocks += state.blocks.len() as u64;
        }
        report
    }

    /// Sets the cache's gauges and counts what an ageing released.
    pub fn publish(&self, metrics: &crate::metrics::RemoteMetrics, released: Released) {
        let report = self.report();
        let whole = |n: u64| i64::try_from(n).unwrap_or(i64::MAX);
        metrics
            .decoded_cache_capacity_bytes
            .set(whole(report.capacity_bytes));
        metrics
            .decoded_cache_held_bytes
            .set(whole(report.held_bytes));
        metrics.decoded_cache_bytes.set(whole(report.held_bytes));
        metrics.decoded_cache_blocks.set(whole(report.blocks));
        // The shards count, each on its own cache lines; the families take what was added since.
        let since = |told: usize, now: u64| {
            let before =
                (self.told.get(told)).map_or(now, |told| told.swap(now, Ordering::Relaxed));
            now.saturating_sub(before)
        };
        metrics.decoded_cache_hits_total.add(since(0, report.hits));
        metrics
            .decoded_cache_misses_total
            .add(since(1, report.misses));
        metrics
            .decoded_cache_duplicate_decodes_total
            .add(since(2, report.duplicates));
        metrics
            .decoded_cache_idle_released_blocks_total
            .add(released.blocks);
        metrics
            .decoded_cache_idle_released_bytes_total
            .add(released.bytes);
    }
}

/// The shard's state to read: a panic under the lock left the queues as they were between two
/// steps of one call, so the cache stays usable.
fn read(lock: &RwLock<State>) -> RwLockReadGuard<'_, State> {
    lock.read().unwrap_or_else(PoisonError::into_inner)
}

/// The shard's state to change, whatever panic held its lock before.
fn write(lock: &RwLock<State>) -> RwLockWriteGuard<'_, State> {
    lock.write().unwrap_or_else(PoisonError::into_inner)
}

/// Remembers `key`, let go from the small queue unread, as the newest ghost.
fn remember(state: &mut State, key: BlockKey) {
    state.ghost_clock += 1;
    let when = state.ghost_clock;
    state.ghosts.insert(key, when);
    state.ghost_order.push_back((key, when));
    trim_ghosts(state);
}

/// Bounds a shard's ghost keys by the blocks it holds, the oldest forgotten first; an order
/// entry whose key came back since is dropped as it is passed.
fn trim_ghosts(state: &mut State) {
    let most = state.blocks.len().max(1);
    while state.ghost_order.len() > most {
        let Some((old, when)) = state.ghost_order.pop_front() else {
            break;
        };
        if state.ghosts.get(&old) == Some(&when) {
            state.ghosts.remove(&old);
        }
    }
}

/// Lets go of every block last kept or read `idle_ages` or more ages before `now`, out of both
/// queues; it leaves no ghost, being no sign of a block's worth. A shard left empty gives its
/// tables' room back.
fn release_unread(state: &mut State, now: u64, idle_ages: u64) -> Released {
    let mut released = Released::default();
    let mut small_freed = 0usize;
    state.blocks.retain(|_, entry| {
        if now.saturating_sub(*entry.age.get_mut()) < idle_ages {
            return true;
        }
        released.blocks += 1;
        released.bytes += entry.bytes as u64;
        if entry.small {
            small_freed += entry.bytes;
        }
        false
    });
    if released.blocks == 0 {
        return released;
    }
    if state.blocks.is_empty() {
        *state = State::default();
        return released;
    }
    state.held = state
        .held
        .saturating_sub(usize::try_from(released.bytes).unwrap_or(usize::MAX));
    state.small_bytes = state.small_bytes.saturating_sub(small_freed);
    let blocks = &state.blocks;
    state.small.retain(|key| blocks.contains_key(key));
    state.main.retain(|key| blocks.contains_key(key));
    trim_ghosts(state);
    released
}

/// Evicts from the small queue: a block read since it was admitted moves to the main queue, an
/// unread one leaves as a ghost key. Answers the bytes released.
fn evict_small(state: &mut State) -> usize {
    while let Some(key) = state.small.pop_front() {
        let Some(entry) = state.blocks.get_mut(&key) else {
            continue;
        };
        let bytes = entry.bytes;
        if !entry.small {
            // A key left behind in the queue by a block that moved on.
            continue;
        }
        state.small_bytes = state.small_bytes.saturating_sub(bytes);
        if *entry.reads.get_mut() > 0 {
            // Earned again in the main queue, from no credit.
            entry.small = false;
            *entry.reads.get_mut() = 0;
            state.main.push_back(key);
            continue;
        }
        state.blocks.remove(&key);
        state.held = state.held.saturating_sub(bytes);
        remember(state, key);
        return bytes;
    }
    0
}

/// Evicts from the main queue: a block with credit spends one pass, one without leaves.
fn evict_main(state: &mut State) -> usize {
    while let Some(key) = state.main.pop_front() {
        let Some(entry) = state.blocks.get_mut(&key) else {
            continue;
        };
        let reads = entry.reads.load(Ordering::Relaxed);
        if reads > 0 {
            entry.reads.store(reads - 1, Ordering::Relaxed);
            state.main.push_back(key);
            continue;
        }
        let bytes = entry.bytes;
        state.blocks.remove(&key);
        state.held = state.held.saturating_sub(bytes);
        return bytes;
    }
    0
}

impl DecodedBlocks for DecodedCache {
    fn get(&self, key: &BlockKey) -> Option<Arc<Decoded>> {
        let shard = self.shard(key);
        // The hit path holds the shard's lock shared and moves no queue.
        let state = read(&shard.state);
        let Some(entry) = state.blocks.get(key) else {
            drop(state);
            shard.misses.fetch_add(1, Ordering::Relaxed);
            return None;
        };
        let block = Arc::clone(&entry.block);
        let reads = entry.reads.load(Ordering::Relaxed);
        if reads < MAX_READS {
            entry.reads.store(reads + 1, Ordering::Relaxed);
        }
        let age = shard.age.load(Ordering::Relaxed);
        if entry.age.load(Ordering::Relaxed) != age {
            entry.age.store(age, Ordering::Relaxed);
        }
        drop(state);
        shard.hits.fetch_add(1, Ordering::Relaxed);
        Some(block)
    }

    fn insert(&self, key: &BlockKey, block: &Arc<Decoded>) {
        let shard = self.shard(key);
        let bytes = block.capacity().saturating_add(ENTRY_OVERHEAD);
        if bytes > shard.capacity {
            // A block larger than its shard is never kept: it would empty the shard.
            return;
        }
        let mut state = write(&shard.state);
        // The first insert of a block wins; the others drop theirs.
        if state.blocks.contains_key(key) {
            drop(state);
            shard.duplicates.fetch_add(1, Ordering::Relaxed);
            return;
        }
        // A block the shard let go of once goes straight to the main queue; its key is taken
        // before the evictions below, which may forget the oldest ghosts.
        let returning = state.ghosts.remove(key).is_some();
        let small_most = shard.capacity * SMALL_TENTHS / 10;
        while state.held + bytes > shard.capacity {
            let released = if state.small_bytes > small_most {
                evict_small(&mut state)
            } else {
                evict_main(&mut state)
            };
            if released == 0 && evict_small(&mut state) == 0 && evict_main(&mut state) == 0 {
                // Nothing left to evict: the block is not kept.
                return;
            }
        }
        let age = shard.age.load(Ordering::Relaxed);
        state.blocks.insert(
            *key,
            Entry {
                block: Arc::clone(block),
                bytes,
                reads: AtomicU8::new(0),
                age: AtomicU64::new(age),
                small: !returning,
            },
        );
        state.held += bytes;
        if returning {
            state.main.push_back(*key);
        } else {
            state.small.push_back(*key);
            state.small_bytes += bytes;
        }
    }

    fn contains(&self, key: &BlockKey) -> bool {
        // The shard's lock taken shared, as a hit takes it: a check counts no read and marks no
        // block as read.
        read(&self.shard(key).state).blocks.contains_key(key)
    }
}

#[cfg(test)]
#[path = "decoded.test.rs"]
mod tests;
