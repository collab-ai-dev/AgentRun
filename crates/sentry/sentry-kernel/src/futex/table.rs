//! The futex table: keys, 64 shards of queues for ordinary waiters and 64 for PI waiters, each
//! on 128 bytes of its own, made at the first use, and the waiter tokens.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};

use crossbeam_utils::CachePadded;

use crate::lock::{Guard, Lock};
use crate::map::{FastMap, fast_map};
use crate::platform::Space;
use crate::task::Thread;

/// The golden-ratio multiplier of the shard hash.
const GOLDEN: u64 = 0x9e37_79b9_7f4a_7c15;
/// Shards of each kind.
pub const SHARDS: usize = 64;

/// A futex's key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    /// `FUTEX_PRIVATE_FLAG`: the address space and the address.
    Private { space: usize, addr: u64 },
    /// A shared operation on private memory, or on an unmapped address, kept apart from private
    /// ones.
    PrivateShared { space: usize, addr: u64 },
    /// A shared file mapping.
    File { dev: u64, ino: u64, offset: u64 },
    /// Shared anonymous memory.
    Anon { object: u64, offset: u64 },
}

impl Key {
    /// The mix of the key's words.
    fn mix(&self) -> u64 {
        match *self {
            Key::Private { space, addr } | Key::PrivateShared { space, addr } => {
                (addr >> 2) ^ (space as u64).wrapping_mul(GOLDEN)
            }
            Key::File { dev, ino, offset } => {
                (offset >> 2) ^ ino.rotate_left(24) ^ dev.rotate_left(48)
            }
            Key::Anon { object, offset } => (offset >> 2) ^ object.rotate_left(32),
        }
    }

    /// The shard of the key: the top six bits of the mix times the golden ratio.
    pub fn shard(&self) -> usize {
        (self.mix().wrapping_mul(GOLDEN) >> 58) as usize
    }

    /// The address of a private key, whose slot the switcher's waiter count names.
    pub fn private_addr(&self) -> Option<u64> {
        match *self {
            Key::Private { addr, .. } => Some(addr),
            _ => None,
        }
    }
}

/// A PI waiter's state: waiting, handed the lock, told to retry.
pub const PI_WAITING: u8 = 0;
pub const PI_HANDED: u8 = 1;
pub const PI_RETRY: u8 = 2;

/// A waiter's token.
#[derive(Debug)]
pub struct Waiter {
    pub thread: Arc<Thread>,
    pub bitset: u32,
    /// Set by the wake that took it off its queue, under the shard's lock.
    pub woken: AtomicBool,
    /// Set before the waiter sleeps: a wake takes the thread to wake only of a parked waiter. A
    /// waiter still looking for its wake sees `woken` itself.
    pub parked: AtomicBool,
    /// Its current key: a requeue changes it under both shards' locks.
    pub key: Lock<Key>,
    /// The space whose waiter count it holds, for a private key of a counted space.
    pub counted: Option<Arc<dyn Space>>,
    /// A PI waiter's thread ID and state.
    pub tid: u32,
    pub pi: AtomicU8,
}

impl Waiter {
    pub fn new(
        thread: Arc<Thread>,
        key: Key,
        bitset: u32,
        counted: Option<Arc<dyn Space>>,
        tid: u32,
    ) -> Arc<Waiter> {
        Arc::new(Waiter {
            thread,
            bitset,
            woken: AtomicBool::new(false),
            parked: AtomicBool::new(false),
            key: Lock::with_class(key, "futex::token"),
            counted,
            tid,
            pi: AtomicU8::new(PI_WAITING),
        })
    }

    /// Marks the waiter as going to sleep, before its block reads `woken`: with the wake's store
    /// of `woken` before its read of `parked`, one side sees the other.
    pub fn park(&self) {
        self.parked.store(true, Ordering::SeqCst);
    }

    /// The current key.
    #[track_caller]
    pub fn current_key(&self) -> Key {
        *self.key.lock()
    }

    /// Lowers the waiter count of its current key's slot.
    pub fn uncount(&self, key: &Key) {
        if let (Some(space), Some(addr)) = (&self.counted, key.private_addr()) {
            space.futex_waiters(addr, -1);
        }
    }

    /// Raises the waiter count of a key's slot.
    pub fn count(&self, key: &Key) {
        if let (Some(space), Some(addr)) = (&self.counted, key.private_addr()) {
            space.futex_waiters(addr, 1);
        }
    }
}

/// The queues of one shard.
pub type Queues = FastMap<Key, VecDeque<Arc<Waiter>>>;

/// One shard. The table pads each to 128 bytes: the adjacent-line prefetcher pulls lines in
/// pairs, so the pair is the shard's alone too.
#[derive(Debug)]
pub struct Shard {
    pub queues: Lock<Queues>,
}

impl Shard {
    fn new(class: &'static str) -> Shard {
        Shard {
            queues: Lock::with_class(fast_map(), class),
        }
    }
}

/// The table.
#[derive(Debug)]
pub struct Table {
    shards: Box<[CachePadded<Shard>]>,
    pi: Box<[CachePadded<Shard>]>,
    /// The PI waiters queued now: while 0, a wake pays one load for the PI rule.
    pub pi_waiters: AtomicUsize,
}

impl Default for Table {
    fn default() -> Table {
        Table::new()
    }
}

impl Table {
    pub fn new() -> Table {
        Table {
            shards: (0..SHARDS)
                .map(|_| CachePadded::new(Shard::new("futex::shard")))
                .collect(),
            pi: (0..SHARDS)
                .map(|_| CachePadded::new(Shard::new("futex::pi-shard")))
                .collect(),
            pi_waiters: AtomicUsize::new(0),
        }
    }

    pub fn shard(&self, key: &Key) -> &Shard {
        &self.shards[key.shard()]
    }

    pub fn pi_shard(&self, key: &Key) -> &Shard {
        &self.pi[key.shard()]
    }

    /// Locks the shards of two keys in ascending order; one lock for one shard.
    #[track_caller]
    pub fn lock_two(&self, a: &Key, b: &Key) -> (Guard<'_, Queues>, Option<Guard<'_, Queues>>) {
        let (sa, sb) = (a.shard(), b.shard());
        if sa == sb {
            return (self.shards[sa].queues.lock(), None);
        }
        if sa < sb {
            let ga = self.shards[sa].queues.lock();
            let gb = self.shards[sb].queues.lock();
            (ga, Some(gb))
        } else {
            let gb = self.shards[sb].queues.lock();
            let ga = self.shards[sa].queues.lock();
            (ga, Some(gb))
        }
    }

    /// Whether a PI waiter waits for `key`: one load while none is queued anywhere.
    #[track_caller]
    pub fn pi_waits(&self, key: &Key) -> bool {
        if self.pi_waiters.load(Ordering::SeqCst) == 0 {
            return false;
        }
        self.pi_shard(key)
            .queues
            .lock()
            .get(key)
            .is_some_and(|q| !q.is_empty())
    }
}

/// Takes up to `n` waiters of `key` whose bitsets meet `bitset` off `queues`, marks them woken
/// and lowers their counts; `at_least_one` makes a count of 0 or less wake one. Answers the
/// threads to wake once the lock is released: only of waiters that sleep.
pub fn take_waiters(
    queues: &mut Queues,
    key: &Key,
    n: i64,
    bitset: u32,
    at_least_one: bool,
    out: &mut Vec<Arc<Thread>>,
) -> usize {
    let n = if at_least_one { n.max(1) } else { n.max(0) } as usize;
    let Some(q) = queues.get_mut(key) else {
        return 0;
    };
    let mut woken = 0;
    let mut i = 0;
    while i < q.len() && woken < n {
        if q[i].bitset & bitset == 0 {
            i += 1;
            continue;
        }
        if let Some(w) = q.remove(i) {
            w.woken.store(true, Ordering::SeqCst);
            w.uncount(key);
            if w.parked.load(Ordering::SeqCst) {
                out.push(Arc::clone(&w.thread));
            }
            woken += 1;
        }
    }
    if q.is_empty() {
        queues.remove(key);
    }
    woken
}

/// Takes `waiter` off the queue of its current key, following a requeue to the key's current
/// shard. Answers false when a wake took it first.
pub fn dequeue(table: &Table, waiter: &Arc<Waiter>, pi: bool) -> bool {
    loop {
        let key = waiter.current_key();
        let shard = if pi {
            table.pi_shard(&key)
        } else {
            table.shard(&key)
        };
        let mut queues = shard.queues.lock();
        if waiter.current_key() != key {
            continue;
        }
        if waiter.woken.load(Ordering::SeqCst) {
            return false;
        }
        let Some(q) = queues.get_mut(&key) else {
            return false;
        };
        let Some(i) = q.iter().position(|w| Arc::ptr_eq(w, waiter)) else {
            return false;
        };
        q.remove(i);
        if q.is_empty() {
            queues.remove(&key);
        }
        if pi {
            table.pi_waiters.fetch_sub(1, Ordering::SeqCst);
        }
        waiter.uncount(&key);
        return true;
    }
}
