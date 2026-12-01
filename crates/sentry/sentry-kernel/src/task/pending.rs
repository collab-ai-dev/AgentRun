//! A pending set: a signal queue under a lock, and the same set mirrored in an atomic that the
//! check at each return reads with no lock.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::lock::Lock;
use crate::platform::{Errno, SysResult};
use crate::signals::SigInfo;

/// The first real-time signal; a signal below it is standard.
pub const SIGRTMIN: u32 = 32;
/// The highest signal number.
pub const SIGMAX: u32 = 64;
/// Queued real-time signals of one queue at most, whatever the limit says.
pub const RT_QUEUE_MAX: u64 = 16_384;

/// The bit of signal `signo` (1 to 64) in a set.
pub const fn bit(signo: u32) -> u64 {
    if signo == 0 || signo > SIGMAX {
        0
    } else {
        1 << (signo - 1)
    }
}

#[derive(Debug, Default)]
struct Queue {
    mask: u64,
    entries: VecDeque<SigInfo>,
    realtime: u64,
}

/// One thread's or one process's pending signals.
#[derive(Debug, Default)]
pub struct Pending {
    queue: Lock<Queue>,
    set: AtomicU64,
}

impl Pending {
    pub fn new() -> Pending {
        Pending::default()
    }

    /// The pending set, read with no lock.
    pub fn set(&self) -> u64 {
        self.set.load(Ordering::SeqCst)
    }

    /// Whether `signo` is pending.
    pub fn has(&self, signo: u32) -> bool {
        self.set() & bit(signo) != 0
    }

    /// Makes `info` pending. A standard signal that is already set coalesces; a standard signal
    /// always becomes pending, whatever the queue holds. A real-time signal is refused (`EAGAIN`)
    /// when the queue holds `min(limit, 16,384)` real-time entries. A timer's signal always
    /// queues, with an entry of its own beside a pending standard signal of the same number.
    /// Answers whether a new entry was queued.
    #[track_caller]
    pub fn push(&self, info: SigInfo, limit: u64, timer: bool) -> SysResult<bool> {
        let b = bit(info.signo);
        if b == 0 {
            return Err(Errno::EINVAL);
        }
        let mut q = self.queue.lock();
        if info.signo < SIGRTMIN {
            if !timer && q.mask & b != 0 {
                return Ok(false);
            }
        } else if !timer && q.realtime >= limit.min(RT_QUEUE_MAX) {
            return Err(Errno::EAGAIN);
        }
        if info.signo >= SIGRTMIN {
            q.realtime += 1;
        }
        q.mask |= b;
        q.entries.push_back(info);
        self.set.store(q.mask, Ordering::SeqCst);
        Ok(true)
    }

    /// Takes the lowest pending signal outside `blocked`; its bit clears only when no entry of
    /// it is left.
    #[track_caller]
    pub fn take(&self, blocked: u64) -> Option<SigInfo> {
        let mut q = self.queue.lock();
        let ready = q.mask & !blocked;
        if ready == 0 {
            return None;
        }
        let signo = ready.trailing_zeros() + 1;
        let info = Self::take_from(&mut q, signo);
        self.set.store(q.mask, Ordering::SeqCst);
        info
    }

    /// Takes the first entry of `signo`, if pending.
    #[track_caller]
    pub fn take_signal(&self, signo: u32) -> Option<SigInfo> {
        let mut q = self.queue.lock();
        let info = Self::take_from(&mut q, signo);
        self.set.store(q.mask, Ordering::SeqCst);
        info
    }

    fn take_from(q: &mut Queue, signo: u32) -> Option<SigInfo> {
        let i = q.entries.iter().position(|e| e.signo == signo)?;
        let info = q.entries.remove(i)?;
        if signo >= SIGRTMIN {
            q.realtime -= 1;
        }
        if !q.entries.iter().any(|e| e.signo == signo) {
            q.mask &= !bit(signo);
        }
        Some(info)
    }

    /// Drops every entry of the signals in `mask`.
    #[track_caller]
    pub fn discard(&self, mask: u64) {
        let mut q = self.queue.lock();
        let before = q.entries.len();
        q.entries.retain(|e| bit(e.signo) & mask == 0);
        let realtime = q.entries.iter().filter(|e| e.signo >= SIGRTMIN).count() as u64;
        debug_assert!(q.entries.len() <= before);
        q.realtime = realtime;
        q.mask &= !mask;
        self.set.store(q.mask, Ordering::SeqCst);
    }

    /// Entries queued now.
    #[track_caller]
    pub fn len(&self) -> usize {
        self.queue.lock().entries.len()
    }

    #[track_caller]
    pub fn is_empty(&self) -> bool {
        self.set() == 0
    }
}

#[cfg(test)]
#[path = "pending.test.rs"]
mod tests;
