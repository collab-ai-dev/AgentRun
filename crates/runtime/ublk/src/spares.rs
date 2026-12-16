//! Spare user-copy buffers of the ring threads: a read that waits lends its buffer from its ring
//! thread's shard once it is ready to answer, and the commit gives it back. The same shape as
//! the codec's decode buffer pool: size classes, a shard per thread, a byte budget.
//!
//! A buffer lent holds initialized bytes whose values are whatever its last user left: a read
//! overwrites every byte it answers.

use std::fmt;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use parking_lot::Mutex;

/// The bytes the process's spare user-copy buffers keep.
pub const SPARE_BYTES: usize = 64 << 20;
/// The smallest class.
const MIN_BYTES: usize = 4096;
/// The classes: 4 KiB to 4 MiB, doubling.
const CLASSES: usize = 11;
/// The most shards: one per ring thread of the process.
const MAX_SHARDS: usize = 64;

/// The next thread's shard number; a thread takes one, once.
static NEXT_SHARD: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    static THREAD_SHARD: usize = NEXT_SHARD.fetch_add(1, Ordering::Relaxed);
}

/// The process's spares.
pub static SPARES: LazyLock<Spares> = LazyLock::new(|| Spares::new(SPARE_BYTES, MAX_SHARDS));

fn class_of(len: usize) -> Option<usize> {
    let len = len.max(MIN_BYTES);
    let class = len.div_ceil(MIN_BYTES).next_power_of_two().trailing_zeros() as usize;
    (class < CLASSES).then_some(class)
}

fn class_holding(capacity: usize) -> Option<usize> {
    if !(MIN_BYTES..=class_bytes(CLASSES - 1)).contains(&capacity) {
        return None;
    }
    let class = (usize::BITS - 1 - (capacity / MIN_BYTES).leading_zeros()) as usize;
    (class < CLASSES).then_some(class)
}

fn class_bytes(class: usize) -> usize {
    MIN_BYTES << class
}

#[derive(Default)]
struct Free {
    classes: [Vec<Vec<u8>>; CLASSES],
    kept: usize,
}

/// One ring thread's spares, on cache lines of its own.
#[repr(align(128))]
pub struct SpareShard {
    free: Mutex<Free>,
    share: usize,
    kept: AtomicUsize,
}

impl fmt::Debug for SpareShard {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SpareShard")
            .field("share", &self.share)
            .field("kept", &self.kept.load(Ordering::Relaxed))
            .finish()
    }
}

impl SpareShard {
    /// A buffer of `length` initialized bytes, their values unspecified: a spare of its class,
    /// or a new one.
    pub fn lend(&self, length: usize) -> Vec<u8> {
        let Some(class) = class_of(length) else {
            return vec![0u8; length];
        };
        let spare = {
            let mut free = self.free.lock();
            let spare = free.classes[class].pop();
            if let Some(buffer) = &spare {
                free.kept -= buffer.capacity();
            }
            spare
        };
        match spare {
            Some(mut buffer) => {
                self.kept.fetch_sub(buffer.capacity(), Ordering::Relaxed);
                buffer.resize(length, 0);
                buffer
            }
            None => {
                let mut buffer = Vec::with_capacity(class_bytes(class));
                buffer.resize(length, 0);
                buffer
            }
        }
    }

    /// Keeps `buffer` as a spare if the shard is under its share; otherwise it is freed.
    pub fn give_back(&self, buffer: Vec<u8>) {
        let capacity = buffer.capacity();
        let Some(class) = class_holding(capacity) else {
            return;
        };
        let refused = {
            let mut free = self.free.lock();
            if free.kept + capacity > self.share {
                Some(buffer)
            } else {
                free.kept += capacity;
                free.classes[class].push(buffer);
                None
            }
        };
        match refused {
            Some(buffer) => drop(buffer),
            None => {
                self.kept.fetch_add(capacity, Ordering::Relaxed);
            }
        }
    }
}

/// The spares of every ring thread: a shard per thread, within a byte budget.
pub struct Spares {
    shards: Box<[SpareShard]>,
}

impl fmt::Debug for Spares {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Spares")
            .field("shards", &self.shards.len())
            .field("kept", &self.kept_bytes())
            .finish()
    }
}

impl Spares {
    /// Spares of `bytes` over `shards` shards (1 to 64).
    pub fn new(bytes: usize, shards: usize) -> Self {
        let shards = shards.clamp(1, MAX_SHARDS);
        Spares {
            shards: (0..shards)
                .map(|_| SpareShard {
                    free: Mutex::new(Free::default()),
                    share: bytes / shards,
                    kept: AtomicUsize::new(0),
                })
                .collect(),
        }
    }

    /// This thread's shard, assigned once.
    pub fn here(&self) -> &SpareShard {
        let index = THREAD_SHARD.with(|n| *n) % self.shards.len();
        &self.shards[index]
    }

    /// The bytes every shard keeps now.
    pub fn kept_bytes(&self) -> usize {
        self.shards
            .iter()
            .map(|shard| shard.kept.load(Ordering::Relaxed))
            .sum()
    }
}

#[cfg(test)]
#[path = "spares.test.rs"]
mod tests;
