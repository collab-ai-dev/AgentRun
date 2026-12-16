//! Buffers a decode takes and gives back: one process-wide pool of size classes, sharded by
//! thread, so a decode of a block takes no allocator lock and zeroes nothing it will overwrite.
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

    fn shard(&self) -> &Mutex<Shard> {
        let index = THREAD_SHARD.with(|n| *n) % self.shards.len();
        &self.shards[index].0
    }

    /// A buffer of `len` initialized bytes, their values unspecified, with room for its class:
    /// one this thread's shard keeps, or a new one.
    pub fn take(&self, len: usize) -> Vec<u8> {
        let Some(class) = class_of(len) else {
            return vec![0u8; len];
        };
        let popped = {
            let mut shard = self.shard().lock();
            let popped = shard.free[class].pop();
            if let Some(buffer) = &popped {
                shard.kept -= buffer.capacity();
            }
            popped
        };
        match popped {
            Some(mut buffer) => {
                self.kept.fetch_sub(buffer.capacity(), Ordering::Relaxed);
                // Bytes past what an earlier user left are zeroed; those before it are not.
                buffer.resize(len, 0);
                buffer
            }
            None => {
                let mut buffer = Vec::with_capacity(class_bytes(class));
                buffer.resize(len, 0);
                buffer
            }
        }
    }

    /// Gives `buffer` back to this thread's shard if the shard is under its share; otherwise it
    /// is freed.
    pub fn give_back(&self, buffer: Vec<u8>) {
        let capacity = buffer.capacity();
        let Some(class) = class_holding(capacity) else {
            return;
        };
        let refused = {
            let mut shard = self.shard().lock();
            if shard.kept + capacity > self.share {
                Some(buffer)
            } else {
                shard.kept += capacity;
                shard.free[class].push(buffer);
                None
            }
        };
        match refused {
            // Freed outside the shard's lock.
            Some(buffer) => drop(buffer),
            None => {
                self.kept.fetch_add(capacity, Ordering::Relaxed);
            }
        }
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
