//! Buffers a decode takes and gives back: one process-wide pool of size classes, sharded by
//! thread, so a decode of a block takes no allocator lock and zeroes nothing it will overwrite.
//! A thread looks in its own shard first, then in each other one it can lock at once, so a
//! buffer one thread frees serves another's next decode.
//!
//! A buffer the pool hands out holds initialized bytes whose values are whatever its last user
//! left (zero only when it was first allocated): every user overwrites the bytes it reads back.
//! A buffer handed back keeps its allocation; one above the largest class is never pooled.

use std::fmt;
use std::ops::{Deref, DerefMut};
use std::sync::LazyLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use parking_lot::Mutex;

/// The bytes the process's decode buffer pool keeps.
pub const DECODE_POOL_BYTES: usize = 32 << 20;
/// The smallest class.
const MIN_BYTES: usize = 4096;
/// The classes: 4 KiB to 4 MiB, doubling.
const CLASSES: usize = 11;
/// The most shards of a pool.
const MAX_SHARDS: usize = 64;
/// The budget of one shard when a pool derives its shard count: room for eight 64 KiB blocks.
const SHARD_BYTES: usize = 512 << 10;

/// The next thread's shard number; a thread takes one, once.
static NEXT_SHARD: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    static THREAD_SHARD: usize = NEXT_SHARD.fetch_add(1, Ordering::Relaxed);
}

/// The process's decode buffer pool.
static DECODE_POOL: LazyLock<BufferPool> = LazyLock::new(|| BufferPool::new(DECODE_POOL_BYTES));

/// The smallest class that holds `len` bytes; `None` above the largest.
fn class_of(len: usize) -> Option<usize> {
    let len = len.max(MIN_BYTES);
    let class = len.div_ceil(MIN_BYTES).next_power_of_two().trailing_zeros() as usize;
    (class < CLASSES).then_some(class)
}

/// The class a buffer of `capacity` bytes serves: the largest it holds whole. A buffer above
/// the largest class serves none.
fn class_holding(capacity: usize) -> Option<usize> {
    if !(MIN_BYTES..=class_bytes(CLASSES - 1)).contains(&capacity) {
        return None;
    }
    let class = (usize::BITS - 1 - (capacity / MIN_BYTES).leading_zeros()) as usize;
    (class < CLASSES).then_some(class)
}

/// The bytes of class `class`.
fn class_bytes(class: usize) -> usize {
    MIN_BYTES << class
}

/// A value on cache lines of its own, so two shards' locks never share one.
#[repr(align(128))]
struct Padded<T>(T);

#[derive(Default)]
struct Shard {
    free: [Vec<Vec<u8>>; CLASSES],
    kept: usize,
}

/// A size-classed, sharded pool of byte buffers within a byte budget.
pub struct BufferPool {
    shards: Box<[Padded<Mutex<Shard>>]>,
    /// The bytes one shard keeps at most.
    share: usize,
    kept: AtomicUsize,
}

impl fmt::Debug for BufferPool {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BufferPool")
            .field("shards", &self.shards.len())
            .field("share", &self.share)
            .field("kept", &self.kept_bytes())
            .finish()
    }
}

impl BufferPool {
    /// A pool of `bytes`, its shard count derived from the budget.
    pub fn new(bytes: usize) -> Self {
        BufferPool::with_shards(bytes, bytes / SHARD_BYTES)
    }

    /// A pool of `bytes` over `shards` shards (1 to 64).
    pub fn with_shards(bytes: usize, shards: usize) -> Self {
        let shards = shards.clamp(1, MAX_SHARDS);
        BufferPool {
            shards: (0..shards)
                .map(|_| Padded(Mutex::new(Shard::default())))
                .collect(),
            share: bytes / shards,
            kept: AtomicUsize::new(0),
        }
    }

    /// Every shard, this thread's first, each with whether it is this thread's own.
    fn shards_from_own(&self) -> impl Iterator<Item = (bool, &Mutex<Shard>)> {
        let count = self.shards.len();
        let own = THREAD_SHARD.with(|n| *n) % count;
        (0..count).map(move |step| (step == 0, &self.shards[(own + step) % count].0))
    }

    /// A kept buffer of `class`: from this thread's shard, else from the first other shard that
    /// keeps one and can be locked at once.
    fn pop(&self, class: usize) -> Option<Vec<u8>> {
        let buffer = self.shards_from_own().find_map(|(own, shard)| {
            let mut shard = if own {
                Some(shard.lock())
            } else {
                shard.try_lock()
            }?;
            let buffer = shard.free[class].pop()?;
            shard.kept -= buffer.capacity();
            // Under the shard's lock, after the add of the give-back that kept it: the total
            // never falls below what the shards keep, so it never wraps.
            self.kept.fetch_sub(buffer.capacity(), Ordering::Relaxed);
            Some(buffer)
        })?;
        Some(buffer)
    }

    /// A buffer of `len` initialized bytes, their values unspecified, with room for its class:
    /// one a shard keeps, or a new one.
    pub fn take(&self, len: usize) -> Vec<u8> {
        let Some(class) = class_of(len) else {
            return vec![0u8; len];
        };
        let mut buffer = self
            .pop(class)
            .unwrap_or_else(|| Vec::with_capacity(class_bytes(class)));
        // Bytes past what an earlier user left are zeroed; those before it are not.
        buffer.resize(len, 0);
        buffer
    }

    /// An empty buffer with room for `len` bytes and its class, for a decode that writes into
    /// its spare room: one a shard keeps, or a new one; nothing is zeroed.
    pub fn take_empty(&self, len: usize) -> Vec<u8> {
        let Some(class) = class_of(len) else {
            return Vec::with_capacity(len);
        };
        let mut buffer = self
            .pop(class)
            .unwrap_or_else(|| Vec::with_capacity(class_bytes(class)));
        buffer.clear();
        buffer
    }

    /// Keeps `buffer` in this thread's shard, or the first other shard with room that can be
    /// locked at once; frees it, outside every shard's lock, where none has room.
    pub fn give_back(&self, buffer: Vec<u8>) {
        let capacity = buffer.capacity();
        let Some(class) = class_holding(capacity) else {
            return;
        };
        // A pool already at its bound frees the buffer without a walk over its shards.
        if self.kept.load(Ordering::Relaxed) + capacity > self.share * self.shards.len() {
            return;
        }
        let mut buffer = Some(buffer);
        for (own, shard) in self.shards_from_own() {
            let Some(mut shard) = (if own {
                Some(shard.lock())
            } else {
                shard.try_lock()
            }) else {
                continue;
            };
            if shard.kept + capacity <= self.share
                && let Some(kept) = buffer.take()
            {
                shard.kept += capacity;
                // Under the lock, before a take on another thread can find the buffer.
                self.kept.fetch_add(capacity, Ordering::Relaxed);
                shard.free[class].push(kept);
                break;
            }
        }
        // Outside every lock: no shard had room.
        drop(buffer);
    }

    /// The bytes the pool keeps now.
    pub fn kept_bytes(&self) -> usize {
        self.kept.load(Ordering::Relaxed)
    }
}

/// A decoded block: bytes that go back to the process's pool when dropped.
pub struct Decoded {
    bytes: Vec<u8>,
}

impl Decoded {
    /// A buffer of `len` bytes from the process's pool, to decode into; its values are
    /// unspecified until the decode writes them.
    pub fn buffer(len: usize) -> Vec<u8> {
        DECODE_POOL.take(len)
    }

    /// An empty buffer of the process's pool with room for `len` bytes, for a decode that
    /// writes into its spare room.
    pub fn empty_buffer(len: usize) -> Vec<u8> {
        DECODE_POOL.take_empty(len)
    }

    /// The bytes the process's pool keeps now.
    pub fn kept_bytes() -> usize {
        DECODE_POOL.kept_bytes()
    }

    /// The allocation's size: what a cache that holds the block is charged.
    pub fn capacity(&self) -> usize {
        self.bytes.capacity()
    }
}

impl From<Vec<u8>> for Decoded {
    fn from(bytes: Vec<u8>) -> Self {
        Decoded { bytes }
    }
}

impl Deref for Decoded {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        &self.bytes
    }
}

impl Drop for Decoded {
    fn drop(&mut self) {
        DECODE_POOL.give_back(std::mem::take(&mut self.bytes));
    }
}

impl fmt::Debug for Decoded {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Decoded")
            .field("len", &self.bytes.len())
            .field("capacity", &self.bytes.capacity())
            .finish()
    }
}

/// The encoded run a decode reads: a buffer of the same pool, every byte of which the read
/// overwrites.
pub struct Encoded {
    bytes: Vec<u8>,
}

impl Encoded {
    /// A buffer of `len` initialized bytes from the process's pool, to read into.
    pub fn with_len(len: usize) -> Self {
        Encoded {
            bytes: DECODE_POOL.take(len),
        }
    }
}

impl Deref for Encoded {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        &self.bytes
    }
}

impl DerefMut for Encoded {
    fn deref_mut(&mut self) -> &mut [u8] {
        &mut self.bytes
    }
}

impl Drop for Encoded {
    fn drop(&mut self) {
        DECODE_POOL.give_back(std::mem::take(&mut self.bytes));
    }
}

impl fmt::Debug for Encoded {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Encoded")
            .field("len", &self.bytes.len())
            .finish()
    }
}

#[cfg(test)]
#[path = "buffers.test.rs"]
mod tests;
