//! `process_vm_readv` and `process_vm_writev`: copies between two address spaces in 4,096-byte
//! pieces, under the target's credential guard. The copy walks both lists of vectors with two
//! cursors and one buffer: nothing is sized by a length the application chose.

use std::sync::Arc;

use super::may_access;
use crate::context::ThreadContext;
use crate::platform::{Errno, Space, SysResult};
use crate::signals::{SIGKILL, pending_for, read_bytes};

/// Vectors of one side at most.
pub const IOV_MAX: u64 = 1024;
/// The piece a copy moves at a time.
const PIECE: u64 = 4096;

/// Reads the `count` remote `iovec`s at `addr` (at most [`IOV_MAX`], checked before): a length
/// below 0 answers `EINVAL`; no range is checked, as a bad remote range is found at its page.
fn read_remote(ctx: &ThreadContext, addr: u64, count: u64) -> SysResult<Vec<(u64, u64)>> {
    let mut b = vec![0u8; count as usize * 16];
    if count > 0 {
        read_bytes(ctx, addr, &mut b)?;
    }
    let mut out = Vec::with_capacity(count as usize);
    for c in b.chunks_exact(16) {
        let mut base = [0u8; 8];
        base.copy_from_slice(&c[0..8]);
        let mut len = [0u8; 8];
        len.copy_from_slice(&c[8..16]);
        let (base, len) = (u64::from_ne_bytes(base), u64::from_ne_bytes(len));
        if (len as i64) < 0 {
            return Err(Errno::EINVAL);
        }
        out.push((base, len));
    }
    Ok(out)
}

/// The bytes of one turn of the copy: what is left on both sides, and no further than the end
/// of either address's page. Between 1 and 4,096 while bytes are left on both sides.
fn step(local: u64, left_local: u64, remote: u64, left_remote: u64) -> u64 {
    left_local
        .min(left_remote)
        .min(PIECE - local % PIECE)
        .min(PIECE - remote % PIECE)
}

fn transfer(ctx: &mut ThreadContext, write: bool) -> SysResult<u64> {
    let (pid, local, lcount, remote, rcount, flags) = (
        ctx.arg_i32(0),
        ctx.arg(1),
        ctx.arg(2),
        ctx.arg(3),
        ctx.arg(4),
        ctx.arg(5),
    );
    if flags != 0 {
        return Err(Errno::EINVAL);
    }
    // The local vectors as a read of the caller's own: the count, the array, negative lengths,
    // every range within user space, the total capped.
    let lv = crate::io::user::read_vectors(ctx, local, lcount)?;
    if lv.total == 0 {
        return Ok(0);
    }
    let lv = lv.ranges;
    if rcount > IOV_MAX {
        return Err(Errno::EINVAL);
    }
    let rv = read_remote(ctx, remote, rcount)?;
    if rv.iter().all(|v| v.1 == 0) {
        return Ok(0);
    }
    let global = ctx.process.pidns().global_id(pid).ok_or(Errno::ESRCH)?;
    let (p, t) = {
        let table = ctx.kernel.table.lock();
        (
            table.process(global).cloned(),
            table.thread(global).cloned(),
        )
    };
    let process = p
        .or_else(|| t.and_then(|t| t.process()))
        .ok_or(Errno::ESRCH)?;
    let space: Arc<dyn Space> = {
        let _guard = process.cred_guard.lock();
        if process.state.lock().zombie.is_some() {
            return Err(Errno::ESRCH);
        }
        let mine = ctx.creds();
        if !may_access(&mine, &ctx.process, &process.credentials(), &process) {
            return Err(Errno::EPERM);
        }
        let first = process.threads().into_iter().find_map(|t| t.space());
        first.ok_or(Errno::ESRCH)?
    };
    let mut moved = 0u64;
    let (mut li, mut lo, mut ri, mut ro) = (0usize, 0u64, 0usize, 0u64);
    let mut buf = vec![0u8; PIECE as usize];
    loop {
        // Finished and empty ranges are passed on both sides.
        while lv.get(li).is_some_and(|v| lo == v.1) {
            li += 1;
            lo = 0;
        }
        while rv.get(ri).is_some_and(|v| ro == v.1) {
            ri += 1;
            ro = 0;
        }
        let (Some(&(lb, ll)), Some(&(rb, rl))) = (lv.get(li), rv.get(ri)) else {
            break;
        };
        if pending_for(&ctx.thread, &ctx.process, SIGKILL) {
            break;
        }
        // A remote range is never checked and may wrap: a wrapped address faults.
        let (la, ra) = (lb.wrapping_add(lo), rb.wrapping_add(ro));
        let n = step(la, ll - lo, ra, rl - ro);
        let b = &mut buf[..n as usize];
        let ok = if write {
            ctx.space.read(la, b).is_ok() && space.write(ra, b).is_ok()
        } else {
            space.read(ra, b).is_ok() && ctx.space.write(la, b).is_ok()
        };
        if !ok {
            break;
        }
        moved += n;
        lo += n;
        ro += n;
    }
    if moved == 0 {
        let ended = process.state.lock().zombie.is_some();
        return Err(if ended { Errno::ESRCH } else { Errno::EFAULT });
    }
    Ok(moved)
}

/// `process_vm_readv(pid, local, lcount, remote, rcount, flags)`.
pub(crate) fn process_vm_readv(ctx: &mut ThreadContext) -> SysResult<u64> {
    transfer(ctx, false)
}

/// `process_vm_writev(pid, local, lcount, remote, rcount, flags)`.
pub(crate) fn process_vm_writev(ctx: &mut ThreadContext) -> SysResult<u64> {
    transfer(ctx, true)
}

#[cfg(test)]
#[path = "vm.test.rs"]
mod tests;
