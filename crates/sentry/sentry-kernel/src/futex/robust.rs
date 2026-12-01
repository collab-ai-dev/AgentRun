//! Robust lists and the child-TID address: `set_robust_list`, `get_robust_list`, and the walk at
//! a thread's end.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use super::{
    AtomicOp, FUTEX_OWNER_DIED, FUTEX_TID_MASK, FUTEX_WAITERS, Key, key_in, pi, read_word, wake_key,
};
use crate::context::ThreadContext;
use crate::kernel::Kernel;
use crate::lock::Lock;
use crate::mm::AddressMap;
use crate::platform::{Errno, Space, SysResult};
use crate::ptrace;
use crate::signals::write_out;
use crate::task::Thread;

/// The size of a robust list's head.
pub const HEAD_SIZE: u64 = 24;
/// Entries a walk follows at most.
pub const WALK_LIMIT: usize = 2048;

/// `set_robust_list(head, len)`.
pub(crate) fn set_robust_list(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (head, len) = (ctx.arg(0), ctx.arg(1));
    if len != HEAD_SIZE {
        return Err(Errno::EINVAL);
    }
    ctx.thread.futex.robust_list.store(head, Ordering::SeqCst);
    Ok(0)
}

/// `get_robust_list(tid, head_ptr, len_ptr)`.
pub(crate) fn get_robust_list(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (tid, head_ptr, len_ptr) = (ctx.arg_i32(0), ctx.arg(1), ctx.arg(2));
    let thread = if tid == 0 {
        Arc::clone(&ctx.thread)
    } else {
        let global = ctx.process.pidns().global_id(tid).ok_or(Errno::ESRCH)?;
        let t = ctx.kernel.table.lock().thread(global).cloned();
        t.ok_or(Errno::ESRCH)?
    };
    if !Arc::ptr_eq(&thread, &ctx.thread) {
        let process = thread.process().ok_or(Errno::ESRCH)?;
        if !Arc::ptr_eq(&process, &ctx.process) {
            let mine = ctx.thread.creds.get();
            let theirs = thread.creds.get();
            if !ptrace::may_access(&mine, &ctx.process, &theirs, &process) {
                return Err(Errno::EPERM);
            }
        }
    }
    let head = thread.futex.robust_list.load(Ordering::SeqCst);
    write_out(ctx, head_ptr, &head.to_ne_bytes())?;
    write_out(ctx, len_ptr, &HEAD_SIZE.to_ne_bytes())?;
    Ok(0)
}

fn read_ptr(space: &dyn Space, addr: u64) -> Option<u64> {
    let mut b = [0u8; 8];
    space.read(addr, &mut b).ok()?;
    Some(u64::from_ne_bytes(b))
}

/// One entry: the word at `entry + offset`; an owner that is the dying thread becomes
/// owner-died with the waiters bit kept; a waiter then wakes, and a PI waiter is told to retry.
/// The shared key of a word of the ending thread: its process's map names the word's object.
fn shared_key(map: Option<&Arc<Lock<AddressMap>>>, space: &dyn Space, addr: u64) -> Option<Key> {
    match map {
        Some(m) => key_in(Some(&m.lock()), space, addr, false).ok(),
        None => key_in(None, space, addr, false).ok(),
    }
}

fn handle(
    kernel: &Kernel,
    map: Option<&Arc<Lock<AddressMap>>>,
    space: &Arc<dyn Space>,
    entry: u64,
    offset: i64,
    tid: u32,
) {
    let addr = entry.wrapping_add(offset as u64);
    loop {
        let Ok(word) = read_word(&**space, addr) else {
            return;
        };
        if word & FUTEX_TID_MASK != tid {
            return;
        }
        let new = FUTEX_OWNER_DIED | (word & FUTEX_WAITERS);
        let swap = AtomicOp::CompareExchange {
            expected: word,
            new,
        };
        match space.futex_atomic(addr, swap) {
            Ok(old) if old == word => {}
            Ok(_) => continue,
            Err(_) => return,
        }
        if word & FUTEX_WAITERS != 0
            && let Some(key) = shared_key(map, &**space, addr)
        {
            wake_key(kernel, &key, 1);
            pi::retry_one(kernel, &key);
        }
        return;
    }
}

/// The end of a thread, through the address space of its last enter: walk its robust list, then
/// release its child-TID word (write 0 and wake one waiter on the shared key). `tid` is the
/// thread's ID in its PID namespace.
pub fn thread_exit(kernel: &Kernel, thread: &Thread, space: &Arc<dyn Space>, tid: u32) {
    let head = thread.futex.robust_list.swap(0, Ordering::SeqCst);
    let ctid = thread.futex.clear_child_tid.swap(0, Ordering::SeqCst);
    if head == 0 && ctid == 0 {
        return;
    }
    let map = thread.process().map(|p| p.mm.map.get());
    if head != 0 {
        walk(kernel, map.as_ref(), space, head, tid);
    }
    if ctid != 0 {
        let _ = space.write(ctid, &0u32.to_ne_bytes());
        if let Some(key) = shared_key(map.as_ref(), &**space, ctid) {
            wake_key(kernel, &key, 1);
        }
    }
}

fn walk(
    kernel: &Kernel,
    map: Option<&Arc<Lock<AddressMap>>>,
    space: &Arc<dyn Space>,
    head: u64,
    tid: u32,
) {
    let mut h = [0u8; 24];
    if space.read(head, &mut h).is_err() {
        return;
    }
    let word = |i: usize| {
        let mut w = [0u8; 8];
        w.copy_from_slice(&h[i * 8..i * 8 + 8]);
        u64::from_ne_bytes(w)
    };
    let first = word(0) & !1;
    let offset = word(1) as i64;
    let pending = word(2) & !1;
    let mut entry = first;
    let mut walked = 0;
    while entry != head && walked < WALK_LIMIT {
        let Some(next) = read_ptr(&**space, entry) else {
            return;
        };
        if entry != pending {
            handle(kernel, map, space, entry, offset, tid);
        }
        entry = next & !1;
        walked += 1;
    }
    if pending != 0 {
        handle(kernel, map, space, pending, offset, tid);
    }
}
