//! PI futexes: the lock, the trylock and the unlock, with the owner's thread ID in the word, the
//! waiters bit, and the hand-off of the lock to the first PI waiter. No priority inheritance.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use super::table::{PI_HANDED, PI_RETRY, PI_WAITING, Waiter, dequeue};
use super::{
    AtomicOp, FUTEX_BITSET_MATCH_ANY, FUTEX_OWNER_DIED, FUTEX_TID_MASK, FUTEX_WAITERS, Key,
    key_for, read_word,
};
use crate::context::ThreadContext;
use crate::kernel::Kernel;
use crate::platform::{Errno, SysResult};
use crate::wait::{Deadline, WaitEnd, Watch};

/// The caller's thread ID in its PID namespace.
fn own_tid(ctx: &ThreadContext) -> u32 {
    ctx.process.pidns().local_id(ctx.thread.id()).unwrap_or(0) as u32
}

/// Whether the thread of `tid` in the caller's namespace lives.
fn owner_lives(ctx: &ThreadContext, tid: u32) -> bool {
    let Some(global) = ctx.process.pidns().global_id(tid as i32) else {
        return false;
    };
    let t = ctx.kernel.table.lock().thread(global).cloned();
    t.is_some_and(|t| t.alive())
}

/// Whether only ordinary waiters wait for the word: a PI shard is held, the ordinary shard taken
/// after it.
fn ordinary_waits(kernel: &Kernel, key: &Key) -> bool {
    kernel
        .futex
        .table()
        .shard(key)
        .queues
        .lock()
        .get(key)
        .is_some_and(|q| !q.is_empty())
}

enum Look {
    Done(SysResult<u64>),
    Queued(Arc<Waiter>),
    Again,
}

/// One look at the word under the PI shard.
fn look(ctx: &ThreadContext, key: &Key, addr: u64, tid: u32, trylock: bool) -> Look {
    let table = ctx.kernel.futex.table();
    let mut queues = table.pi_shard(key).queues.lock();
    let word = match read_word(&*ctx.space, addr) {
        Ok(w) => w,
        Err(e) => return Look::Done(Err(e)),
    };
    let owner = word & FUTEX_TID_MASK;
    if owner == tid {
        return Look::Done(Err(Errno::EDEADLK));
    }
    let pi_queued = queues.get(key).is_some_and(|q| !q.is_empty());
    if !pi_queued && ordinary_waits(&ctx.kernel, key) {
        return Look::Done(Err(Errno::EINVAL));
    }
    if owner == 0 {
        let new = tid | (word & FUTEX_OWNER_DIED) | if pi_queued { FUTEX_WAITERS } else { 0 };
        let swap = AtomicOp::CompareExchange {
            expected: word,
            new,
        };
        return match ctx.space.futex_atomic(addr, swap) {
            Ok(old) if old == word => Look::Done(Ok(0)),
            Ok(_) => Look::Again,
            Err(_) => Look::Done(Err(Errno::EFAULT)),
        };
    }
    if trylock {
        return Look::Done(Err(Errno::EAGAIN));
    }
    if !owner_lives(ctx, owner) {
        return match read_word(&*ctx.space, addr) {
            Ok(w) if w == word => Look::Done(Err(Errno::ESRCH)),
            Ok(_) => Look::Again,
            Err(e) => Look::Done(Err(e)),
        };
    }
    // The waiter counts from before the word's mark: from the first mark a plain call of the
    // word finds a PI waiter.
    table.pi_waiters.fetch_add(1, Ordering::SeqCst);
    let give_up = |look: Look| {
        table.pi_waiters.fetch_sub(1, Ordering::SeqCst);
        look
    };
    if word & FUTEX_WAITERS == 0 {
        let swap = AtomicOp::CompareExchange {
            expected: word,
            new: word | FUTEX_WAITERS,
        };
        match ctx.space.futex_atomic(addr, swap) {
            Ok(old) if old == word => {}
            Ok(_) => return give_up(Look::Again),
            Err(_) => return give_up(Look::Done(Err(Errno::EFAULT))),
        }
    }
    // A PI waiter of a private word counts in the waiter table too: a plain wake of the word is
    // the sentry's to refuse.
    let counted = ctx.space.futex_table().then(|| Arc::clone(&ctx.space));
    let waiter = Waiter::new(
        Arc::clone(&ctx.thread),
        *key,
        FUTEX_BITSET_MATCH_ANY,
        counted,
        tid,
    );
    waiter.count(key);
    queues
        .entry(*key)
        .or_default()
        .push_back(Arc::clone(&waiter));
    Look::Queued(waiter)
}

/// `FUTEX_LOCK_PI`, `FUTEX_LOCK_PI2` and `FUTEX_TRYLOCK_PI`.
pub(crate) fn lock(
    ctx: &mut ThreadContext,
    addr: u64,
    deadline: Option<Deadline>,
    trylock: bool,
    private: bool,
) -> SysResult<u64> {
    let key = key_for(ctx, addr, private)?;
    let tid = own_tid(ctx);
    loop {
        let waiter = match look(ctx, &key, addr, tid, trylock) {
            Look::Done(r) => return r,
            Look::Again => continue,
            Look::Queued(w) => w,
        };
        // The PI lock does not look for its hand-over first.
        waiter.park();
        let ended = ctx
            .thread
            .block_until(ctx.kernel.host(), deadline, Watch::Park, |_| {
                let s = waiter.pi.load(Ordering::SeqCst);
                (s != PI_WAITING).then_some(s)
            });
        let state = match ended {
            Ok(s) => s,
            Err(end) => {
                let table = ctx.kernel.futex.table();
                if dequeue(table, &waiter, true) {
                    return Err(match end {
                        WaitEnd::Timeout => Errno::ETIMEDOUT,
                        WaitEnd::Interrupted => Errno::ERESTARTNOINTR,
                        WaitEnd::Error(e) => e,
                    });
                }
                waiter.pi.load(Ordering::SeqCst)
            }
        };
        if state == PI_HANDED {
            return Ok(0);
        }
    }
}

/// `FUTEX_UNLOCK_PI`.
pub(crate) fn unlock(ctx: &mut ThreadContext, addr: u64, private: bool) -> SysResult<u64> {
    let key = key_for(ctx, addr, private)?;
    let tid = own_tid(ctx);
    let table = ctx.kernel.futex.table();
    loop {
        let handed = {
            let mut queues = table.pi_shard(&key).queues.lock();
            let word = read_word(&*ctx.space, addr)?;
            if word & FUTEX_TID_MASK != tid {
                return Err(Errno::EPERM);
            }
            let first = queues.get(&key).and_then(|q| q.front().cloned());
            if first.is_none() && ordinary_waits(&ctx.kernel, &key) {
                return Err(Errno::EINVAL);
            }
            let new = first.as_ref().map_or(0, |w| w.tid | FUTEX_WAITERS);
            let swap = AtomicOp::CompareExchange {
                expected: word,
                new,
            };
            match ctx.space.futex_atomic(addr, swap) {
                Ok(old) if old == word => {}
                Ok(_) => continue,
                Err(_) => return Err(Errno::EFAULT),
            }
            if let Some(w) = &first {
                if let Some(q) = queues.get_mut(&key) {
                    q.pop_front();
                    if q.is_empty() {
                        queues.remove(&key);
                    }
                }
                table.pi_waiters.fetch_sub(1, Ordering::SeqCst);
                w.uncount(&key);
                w.pi.store(PI_HANDED, Ordering::SeqCst);
                w.woken.store(true, Ordering::SeqCst);
            }
            first
        };
        if let Some(w) = handed
            && w.parked.load(Ordering::SeqCst)
        {
            w.thread.wake(&**ctx.kernel.host());
        }
        return Ok(0);
    }
}

/// Tells the first PI waiter of a key to look again (a robust entry's owner died).
pub(crate) fn retry_one(kernel: &Kernel, key: &Key) {
    let table = kernel.futex.table();
    if table.pi_waiters.load(Ordering::SeqCst) == 0 {
        return;
    }
    let told = {
        let mut queues = table.pi_shard(key).queues.lock();
        let first = queues.get_mut(key).and_then(|q| q.pop_front());
        if queues.get(key).is_some_and(|q| q.is_empty()) {
            queues.remove(key);
        }
        if let Some(w) = &first {
            table.pi_waiters.fetch_sub(1, Ordering::SeqCst);
            w.uncount(key);
            w.pi.store(PI_RETRY, Ordering::SeqCst);
            w.woken.store(true, Ordering::SeqCst);
        }
        first
    };
    if let Some(w) = told
        && w.parked.load(Ordering::SeqCst)
    {
        w.thread.wake(&**kernel.host());
    }
}
