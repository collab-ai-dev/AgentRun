//! `process_vm_readv` and `process_vm_writev`: copies between two address spaces in 4,096-byte
//! pieces, under the target's credential guard.

use std::sync::Arc;

use super::may_access;
use crate::context::ThreadContext;
use crate::platform::{Errno, Space, SysResult};
use crate::signals::{SIGKILL, pending_for, read_bytes};

/// Vectors of one side at most.
pub const IOV_MAX: u64 = 1024;
/// The piece a copy moves at a time.
const PIECE: u64 = 4096;

/// Reads `count` `iovec`s at `addr`.
fn read_iovecs(ctx: &ThreadContext, addr: u64, count: u64) -> SysResult<Vec<(u64, u64)>> {
    let mut b = vec![0u8; count as usize * 16];
    if count > 0 {
        read_bytes(ctx, addr, &mut b)?;
    }
    Ok(b.chunks_exact(16)
        .map(|c| {
            let mut base = [0u8; 8];
            base.copy_from_slice(&c[0..8]);
            let mut len = [0u8; 8];
            len.copy_from_slice(&c[8..16]);
            (u64::from_ne_bytes(base), u64::from_ne_bytes(len))
        })
        .collect())
}

fn total(v: &[(u64, u64)]) -> u64 {
    v.iter().fold(0u64, |t, (_, l)| t.saturating_add(*l))
}

/// The ranges of `v` as pieces of at most 4,096 bytes.
fn pieces(v: &[(u64, u64)]) -> Vec<(u64, u64)> {
    let mut out = Vec::new();
    for &(base, len) in v {
        let mut at = 0;
        while at < len {
            let n = (len - at).min(PIECE - ((base + at) % PIECE));
            out.push((base + at, n));
            at += n;
        }
    }
    out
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
    if flags != 0 || lcount > IOV_MAX {
        return Err(Errno::EINVAL);
    }
    let lv = read_iovecs(ctx, local, lcount)?;
    if total(&lv) == 0 {
        return Ok(0);
    }
    if rcount > IOV_MAX {
        return Err(Errno::EINVAL);
    }
    let rv = read_iovecs(ctx, remote, rcount)?;
    if total(&rv) == 0 {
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
        let mine = ctx.thread.creds.get();
        if !may_access(&mine, &ctx.process, &process.credentials(), &process) {
            return Err(Errno::EPERM);
        }
        let first = process.threads().into_iter().find_map(|t| t.space());
        first.ok_or(Errno::ESRCH)?
    };
    let lp = pieces(&lv);
    let rp = pieces(&rv);
    let mut moved = 0u64;
    let (mut li, mut lo, mut ri, mut ro) = (0usize, 0u64, 0usize, 0u64);
    let mut buf = vec![0u8; PIECE as usize];
    while li < lp.len() && ri < rp.len() {
        if pending_for(&ctx.thread, &ctx.process, SIGKILL) {
            break;
        }
        let (lb, ll) = lp[li];
        let (rb, rl) = rp[ri];
        let n = (ll - lo).min(rl - ro);
        let b = &mut buf[..n as usize];
        let ok = if write {
            ctx.space.read(lb + lo, b).is_ok() && space.write(rb + ro, b).is_ok()
        } else {
            space.read(rb + ro, b).is_ok() && ctx.space.write(lb + lo, b).is_ok()
        };
        if !ok {
            break;
        }
        moved += n;
        lo += n;
        ro += n;
        if lo == ll {
            li += 1;
            lo = 0;
        }
        if ro == rl {
            ri += 1;
            ro = 0;
        }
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
