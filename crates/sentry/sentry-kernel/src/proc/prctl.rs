//! `prctl`, `arch_prctl` and `personality`.

use std::sync::Arc;

use super::creds::commit_creds;
use crate::context::ThreadContext;
use crate::mm::record::{Backing, aligned, page_up};
use crate::platform::{Errno, SysResult};
use crate::sys::{CallTable, nr};
use crate::task::cred::{
    CAP_LAST, CAP_SETPCAP, CAP_SYS_RESOURCE, SECBIT_KEEP_CAPS, SECBIT_NO_CAP_AMBIENT_RAISE,
    SECUREBITS_ALL, SECUREBITS_LOCKS,
};
use crate::task::thread::WORK_SECCOMP_MASK;

pub const PR_SET_PDEATHSIG: u32 = 1;
pub const PR_GET_PDEATHSIG: u32 = 2;
pub const PR_GET_DUMPABLE: u32 = 3;
pub const PR_SET_DUMPABLE: u32 = 4;
pub const PR_GET_KEEPCAPS: u32 = 7;
pub const PR_SET_KEEPCAPS: u32 = 8;
pub const PR_SET_NAME: u32 = 15;
pub const PR_GET_NAME: u32 = 16;
pub const PR_GET_SECCOMP: u32 = 21;
pub const PR_SET_SECCOMP: u32 = 22;
pub const PR_CAPBSET_READ: u32 = 23;
pub const PR_CAPBSET_DROP: u32 = 24;
pub const PR_GET_SECUREBITS: u32 = 27;
pub const PR_SET_SECUREBITS: u32 = 28;
pub const PR_SET_TIMERSLACK: u32 = 29;
pub const PR_GET_TIMERSLACK: u32 = 30;
pub const PR_SET_MM: u32 = 35;
pub const PR_SET_CHILD_SUBREAPER: u32 = 36;
pub const PR_GET_CHILD_SUBREAPER: u32 = 37;
pub const PR_SET_NO_NEW_PRIVS: u32 = 38;
pub const PR_GET_NO_NEW_PRIVS: u32 = 39;
pub const PR_CAP_AMBIENT: u32 = 47;
pub const PR_SET_VMA: u32 = 0x5356_4d41;
pub const PR_SET_VMA_ANON_NAME: u64 = 0;
pub const PR_SET_MM_MAP: u64 = 14;
pub const PR_SET_MM_MAP_SIZE: u64 = 15;
/// The size of `struct prctl_mm_map`.
pub const MM_MAP_SIZE: u64 = 104;
pub const PR_CAP_AMBIENT_IS_SET: u64 = 1;
pub const PR_CAP_AMBIENT_RAISE: u64 = 2;
pub const PR_CAP_AMBIENT_LOWER: u64 = 3;
pub const PR_CAP_AMBIENT_CLEAR_ALL: u64 = 4;
/// `SECBIT_KEEP_CAPS_LOCKED`.
pub const SECBIT_KEEP_CAPS_LOCKED: u32 = 32;

pub const ARCH_SET_GS: u32 = 0x1001;
pub const ARCH_SET_FS: u32 = 0x1002;
pub const ARCH_GET_FS: u32 = 0x1003;
pub const ARCH_GET_GS: u32 = 0x1004;

/// The personality flags the sentry refuses: `MMAP_PAGE_ZERO`, `ADDR_COMPAT_LAYOUT`,
/// `READ_IMPLIES_EXEC`, `ADDR_LIMIT_32BIT`, `ADDR_LIMIT_3GB`.
pub const PER_REFUSED: u32 = 0x0010_0000 | 0x0020_0000 | 0x0040_0000 | 0x0080_0000 | 0x0800_0000;

pub(super) fn register(table: &mut CallTable) {
    table.handle(nr::PRCTL, prctl);
    table.handle(nr::ARCH_PRCTL, arch_prctl);
    table.handle(nr::PERSONALITY, personality);
}

fn write_int(ctx: &ThreadContext, addr: u64, v: i32) -> SysResult<u64> {
    ctx.space
        .write(addr, &v.to_le_bytes())
        .map_err(|_| Errno::EFAULT)?;
    Ok(0)
}

/// `prctl`.
pub fn prctl(ctx: &mut ThreadContext) -> SysResult<u64> {
    let option = ctx.arg_u32(0);
    let (a2, a3, a4, a5) = (ctx.arg(1), ctx.arg(2), ctx.arg(3), ctx.arg(4));
    match option {
        PR_SET_PDEATHSIG => {
            if a2 > 64 {
                return Err(Errno::EINVAL);
            }
            ctx.process.state.lock().pdeath_signal = a2 as u32;
            Ok(0)
        }
        PR_GET_PDEATHSIG => {
            let v = ctx.process.state.lock().pdeath_signal;
            write_int(ctx, a2, v as i32)
        }
        PR_GET_DUMPABLE => Ok(u64::from(ctx.process.state.lock().dumpable)),
        PR_SET_DUMPABLE => {
            if a2 > 1 {
                return Err(Errno::EINVAL);
            }
            ctx.process.state.lock().dumpable = a2 == 1;
            Ok(0)
        }
        PR_GET_KEEPCAPS => Ok(u64::from(ctx.creds().securebits & SECBIT_KEEP_CAPS != 0)),
        PR_SET_KEEPCAPS => {
            if a2 > 1 {
                return Err(Errno::EINVAL);
            }
            let old = ctx.creds();
            if old.securebits & SECBIT_KEEP_CAPS_LOCKED != 0 {
                return Err(Errno::EPERM);
            }
            let mut new = (*old).clone();
            if a2 == 1 {
                new.securebits |= SECBIT_KEEP_CAPS;
            } else {
                new.securebits &= !SECBIT_KEEP_CAPS;
            }
            commit_creds(ctx, new, false);
            Ok(0)
        }
        PR_SET_NAME => set_name(ctx, a2),
        PR_GET_NAME => {
            let name = thread_name(ctx);
            crate::io::user::land(ctx, a2, &name)?;
            Ok(0)
        }
        PR_GET_SECCOMP => Ok(u64::from(ctx.thread.work() & WORK_SECCOMP_MASK)),
        PR_SET_SECCOMP => super::filter::prctl_set(ctx, a2, a3),
        PR_CAPBSET_READ => {
            if a2 > u64::from(CAP_LAST) {
                return Err(Errno::EINVAL);
            }
            Ok((ctx.creds().caps.bounding >> a2) & 1)
        }
        PR_CAPBSET_DROP => {
            let old = ctx.creds();
            if !old.has_own(CAP_SETPCAP) {
                return Err(Errno::EPERM);
            }
            if a2 > u64::from(CAP_LAST) {
                return Err(Errno::EINVAL);
            }
            let mut new = (*old).clone();
            new.caps.bounding &= !(1 << a2);
            commit_creds(ctx, new, false);
            Ok(0)
        }
        PR_GET_SECUREBITS => Ok(u64::from(ctx.creds().securebits)),
        PR_SET_SECUREBITS => {
            let old = ctx.creds();
            let new_bits = a2 as u32;
            let locks = old.securebits & SECUREBITS_LOCKS;
            if a2 > u64::from(u32::MAX)
                || (locks >> 1) & (old.securebits ^ new_bits) != 0
                || locks & !new_bits != 0
                || new_bits & !(SECUREBITS_ALL | SECUREBITS_LOCKS) != 0
                || !old.has_own(CAP_SETPCAP)
            {
                return Err(Errno::EPERM);
            }
            let mut new = (*old).clone();
            new.securebits = new_bits;
            commit_creds(ctx, new, false);
            Ok(0)
        }
        PR_SET_TIMERSLACK => {
            ctx.thread.set_timer_slack(a2);
            Ok(0)
        }
        PR_GET_TIMERSLACK => Ok(ctx.thread.timer_slack()),
        PR_SET_CHILD_SUBREAPER => {
            ctx.process.state.lock().subreaper = a2 != 0;
            Ok(0)
        }
        PR_GET_CHILD_SUBREAPER => {
            let v = ctx.process.state.lock().subreaper;
            write_int(ctx, a2, i32::from(v))
        }
        PR_SET_NO_NEW_PRIVS => {
            if a2 != 1 || a3 != 0 || a4 != 0 || a5 != 0 {
                return Err(Errno::EINVAL);
            }
            let old = ctx.creds();
            if !old.no_new_privs {
                let mut new = (*old).clone();
                new.no_new_privs = true;
                commit_creds(ctx, new, false);
            }
            Ok(0)
        }
        PR_GET_NO_NEW_PRIVS => {
            if a2 != 0 || a3 != 0 || a4 != 0 || a5 != 0 {
                return Err(Errno::EINVAL);
            }
            Ok(u64::from(ctx.creds().no_new_privs))
        }
        PR_CAP_AMBIENT => cap_ambient(ctx, a2, a3, a4, a5),
        PR_SET_MM => set_mm(ctx, a2, a3, a4, a5),
        PR_SET_VMA => set_vma(ctx, a2, a3, a4, a5),
        _ => Err(Errno::EINVAL),
    }
}

/// The calling thread's name, NUL-padded, with the process's state at hand: its own, or the
/// process's `comm` before it has one.
pub(super) fn own_name(ctx: &ThreadContext, state: &crate::task::ProcessState) -> [u8; 16] {
    let own = *ctx.thread.proc.name.lock();
    if own == [0; 16] { state.comm } else { own }
}

/// The thread's name, NUL-padded: its own, or the process's `comm` before it has one.
fn thread_name(ctx: &ThreadContext) -> [u8; 16] {
    let own = *ctx.thread.proc.name.lock();
    if own == [0; 16] {
        ctx.process.state.lock().comm
    } else {
        own
    }
}

/// `PR_SET_NAME`: 15 bytes, a longer name cut; the leader's name is also the process's `comm`.
fn set_name(ctx: &ThreadContext, addr: u64) -> SysResult<u64> {
    let mut b = [0u8; 16];
    let n = if crate::io::user::read(ctx, addr, &mut b[..15]).is_ok() {
        b[..15].iter().position(|&c| c == 0).unwrap_or(15)
    } else {
        // A name may end before a page that does not read: byte by byte up to the fault.
        b = [0u8; 16];
        let mut n = 0;
        while n < 15 {
            let mut one = [0u8; 1];
            ctx.space
                .read(addr + n as u64, &mut one)
                .map_err(|_| Errno::EFAULT)?;
            if one[0] == 0 {
                break;
            }
            b[n] = one[0];
            n += 1;
        }
        n
    };
    let name = &b[..n];
    if ctx.thread.id() == ctx.process.id() {
        ctx.process.state.lock().set_comm(name);
    }
    ctx.thread.proc.set_name(name);
    Ok(0)
}

fn cap_ambient(ctx: &ThreadContext, op: u64, cap: u64, a4: u64, a5: u64) -> SysResult<u64> {
    if op == PR_CAP_AMBIENT_CLEAR_ALL {
        if cap != 0 || a4 != 0 || a5 != 0 {
            return Err(Errno::EINVAL);
        }
        let old = ctx.creds();
        let mut new = (*old).clone();
        new.caps.ambient = 0;
        commit_creds(ctx, new, false);
        return Ok(0);
    }
    if a4 != 0 || a5 != 0 || cap > u64::from(CAP_LAST) {
        return Err(Errno::EINVAL);
    }
    let bit = 1u64 << cap;
    let old = ctx.creds();
    match op {
        PR_CAP_AMBIENT_IS_SET => Ok(u64::from(old.caps.ambient & bit != 0)),
        PR_CAP_AMBIENT_RAISE => {
            if old.caps.permitted & bit == 0
                || old.caps.inheritable & bit == 0
                || old.securebits & SECBIT_NO_CAP_AMBIENT_RAISE != 0
            {
                return Err(Errno::EPERM);
            }
            let mut new = (*old).clone();
            new.caps.ambient |= bit;
            commit_creds(ctx, new, false);
            Ok(0)
        }
        PR_CAP_AMBIENT_LOWER => {
            let mut new = (*old).clone();
            new.caps.ambient &= !bit;
            commit_creds(ctx, new, false);
            Ok(0)
        }
        _ => Err(Errno::EINVAL),
    }
}

/// `PR_SET_MM`: the sentry keeps the layout record itself and changes nothing.
fn set_mm(ctx: &ThreadContext, op: u64, addr: u64, a4: u64, a5: u64) -> SysResult<u64> {
    if a5 != 0 {
        return Err(Errno::EINVAL);
    }
    match op {
        PR_SET_MM_MAP_SIZE => {
            if a4 != 0 {
                return Err(Errno::EINVAL);
            }
            ctx.space
                .write(addr, &(MM_MAP_SIZE as u32).to_le_bytes())
                .map_err(|_| Errno::EFAULT)?;
            Ok(0)
        }
        PR_SET_MM_MAP => {
            if a4 != MM_MAP_SIZE {
                return Err(Errno::EINVAL);
            }
            let mut record = [0u8; MM_MAP_SIZE as usize];
            ctx.space
                .read(addr, &mut record)
                .map_err(|_| Errno::EFAULT)?;
            if !ctx.creds().has(CAP_SYS_RESOURCE) {
                return Err(Errno::EPERM);
            }
            Err(Errno::EINVAL)
        }
        _ => {
            if a4 != 0 {
                return Err(Errno::EINVAL);
            }
            if !ctx.creds().has(CAP_SYS_RESOURCE) {
                return Err(Errno::EPERM);
            }
            Err(Errno::EINVAL)
        }
    }
}

/// `PR_SET_VMA_ANON_NAME`: at most 79 printable characters without `` \ ` $ [ ] ``; the name
/// marks the anonymous records of the range.
fn set_vma(ctx: &ThreadContext, op: u64, addr: u64, len: u64, name_addr: u64) -> SysResult<u64> {
    if op != PR_SET_VMA_ANON_NAME {
        return Err(Errno::EINVAL);
    }
    let name: Option<Arc<[u8]>> = if name_addr == 0 {
        None
    } else {
        let mut b = Vec::new();
        loop {
            let mut one = [0u8; 1];
            ctx.space
                .read(name_addr + b.len() as u64, &mut one)
                .map_err(|_| Errno::EFAULT)?;
            if one[0] == 0 {
                break;
            }
            if b.len() >= 79 || !(0x20..0x7f).contains(&one[0]) || b"\\`$[]".contains(&one[0]) {
                return Err(Errno::EINVAL);
            }
            b.push(one[0]);
        }
        Some(b.into())
    };
    if !aligned(addr) {
        return Err(Errno::EINVAL);
    }
    let len = page_up(len).ok_or(Errno::EINVAL)?;
    let end = addr.checked_add(len).ok_or(Errno::EINVAL)?;
    if len == 0 {
        return Ok(0);
    }
    let map_limit = ctx.kernel.mm.map_limit();
    let map = ctx.process.mm.map.get();
    let mut m = map.lock();
    if m.over_count(0, Some((addr, end)), map_limit) {
        return Err(Errno::ENOMEM);
    }
    if m.overlapping(addr, end)
        .any(|r| matches!(r.backing, Backing::File(_)))
    {
        return Err(Errno::EBADF);
    }
    let hole = m.first_hole(addr, end).is_some();
    m.update(addr, end, |r| r.name = name.clone());
    if hole {
        return Err(Errno::ENOMEM);
    }
    Ok(0)
}

/// `arch_prctl`: the FS and GS bases; an address at or past the top of user space `EPERM`.
pub fn arch_prctl(ctx: &mut ThreadContext) -> SysResult<u64> {
    let code = ctx.arg_u32(0);
    let addr = ctx.arg(1);
    let top = agentrun_aspace_sys::abi::USER_TOP;
    match code {
        ARCH_SET_FS | ARCH_SET_GS if addr >= top => Err(Errno::EPERM),
        ARCH_SET_FS => {
            ctx.regs.fsbase = addr;
            Ok(0)
        }
        ARCH_SET_GS => {
            ctx.regs.gsbase = addr;
            Ok(0)
        }
        ARCH_GET_FS | ARCH_GET_GS => {
            let v = if code == ARCH_GET_FS {
                ctx.regs.fsbase
            } else {
                ctx.regs.gsbase
            };
            ctx.space
                .write(addr, &v.to_le_bytes())
                .map_err(|_| Errno::EFAULT)?;
            Ok(0)
        }
        _ => Err(Errno::EINVAL),
    }
}

/// `personality`: `0xffffffff` reads; the flags that change the layout of mappings `EINVAL`;
/// every other bit is kept. Answers the old personality.
pub fn personality(ctx: &mut ThreadContext) -> SysResult<u64> {
    let persona = ctx.arg_u32(0);
    let mut s = ctx.process.state.lock();
    let old = s.proc.personality;
    if persona == u32::MAX {
        return Ok(u64::from(old));
    }
    if persona & PER_REFUSED != 0 {
        return Err(Errno::EINVAL);
    }
    s.proc.personality = persona;
    Ok(u64::from(old))
}
