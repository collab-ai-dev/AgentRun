//! `getrlimit`, `setrlimit` and `prlimit64`.

use std::sync::Arc;

use crate::context::ThreadContext;
use crate::platform::{Errno, SysResult};
use crate::sys::{CallTable, nr};
use crate::task::Process;
use crate::task::cred::CAP_SYS_RESOURCE;
use crate::task::rlimit::{RLIMIT_NOFILE, RLIMITS, Rlimit};

/// `fs.nr_open`.
pub const NR_OPEN: u64 = 1 << 20;

pub(super) fn register(table: &mut CallTable) {
    table.handle(nr::GETRLIMIT, getrlimit);
    table.handle(nr::SETRLIMIT, setrlimit);
    table.handle(nr::PRLIMIT64, prlimit64);
}

fn read_limit(ctx: &ThreadContext, addr: u64) -> SysResult<Rlimit> {
    let mut b = [0u8; 16];
    ctx.space.read(addr, &mut b).map_err(|_| Errno::EFAULT)?;
    let mut w = [0u8; 8];
    w.copy_from_slice(&b[..8]);
    let soft = u64::from_le_bytes(w);
    w.copy_from_slice(&b[8..]);
    Ok(Rlimit {
        soft,
        hard: u64::from_le_bytes(w),
    })
}

fn write_limit(ctx: &ThreadContext, addr: u64, l: Rlimit) -> SysResult<()> {
    let mut b = [0u8; 16];
    b[..8].copy_from_slice(&l.soft.to_le_bytes());
    b[8..].copy_from_slice(&l.hard.to_le_bytes());
    crate::io::user::land(ctx, addr, &b)
}

/// Sets one limit of `process` for a caller with `privileged` (`CAP_SYS_RESOURCE`): soft above
/// hard `EINVAL`, a raised hard limit without the right `EPERM`, `RLIMIT_NOFILE` above
/// `fs.nr_open` `EPERM`. Answers the old limit.
pub fn set_limit(
    process: &Process,
    resource: u32,
    new: Rlimit,
    privileged: bool,
    nr_open: u64,
) -> SysResult<Rlimit> {
    if resource as usize >= RLIMITS {
        return Err(Errno::EINVAL);
    }
    if new.soft > new.hard {
        return Err(Errno::EINVAL);
    }
    let mut s = process.state.lock();
    let old = s.rlimits.get(resource);
    if new.hard > old.hard && !privileged {
        return Err(Errno::EPERM);
    }
    if resource == RLIMIT_NOFILE && new.hard > nr_open {
        return Err(Errno::EPERM);
    }
    s.rlimits.set(resource, new.soft, new.hard)?;
    process.publish_limits(&s.rlimits);
    Ok(old)
}

/// `getrlimit`.
pub fn getrlimit(ctx: &mut ThreadContext) -> SysResult<u64> {
    let resource = ctx.arg_u32(0);
    if resource as usize >= RLIMITS {
        return Err(Errno::EINVAL);
    }
    let l = ctx.process.state.lock().rlimits.get(resource);
    write_limit(ctx, ctx.arg(1), l)?;
    Ok(0)
}

/// `setrlimit`.
pub fn setrlimit(ctx: &mut ThreadContext) -> SysResult<u64> {
    let resource = ctx.arg_u32(0);
    if resource as usize >= RLIMITS {
        return Err(Errno::EINVAL);
    }
    let new = read_limit(ctx, ctx.arg(1))?;
    let privileged = ctx.creds().has(CAP_SYS_RESOURCE);
    set_limit(
        &ctx.process,
        resource,
        new,
        privileged,
        ctx.kernel.pseudo.sysctl_value(b"fs/nr_open"),
    )?;
    watch_cpu_limit(ctx, &Arc::clone(&ctx.process), resource, new);
    Ok(0)
}

/// A finite `RLIMIT_CPU` puts the process on the CPU tick, which enforces it.
fn watch_cpu_limit(ctx: &ThreadContext, process: &Arc<Process>, resource: u32, new: Rlimit) {
    if resource == crate::task::rlimit::RLIMIT_CPU && new.soft != crate::task::rlimit::RLIM_INFINITY
    {
        crate::time::watch_cpu(&ctx.kernel, process);
    }
}

/// `prlimit64`: the new limit is read first; the process by a process or a thread ID of the
/// caller's namespace; another process needs `CAP_SYS_RESOURCE` or all six IDs equal; the old
/// limit is written last, only after a set that succeeded.
pub fn prlimit64(ctx: &mut ThreadContext) -> SysResult<u64> {
    let pid = ctx.arg_i32(0);
    let resource = ctx.arg_u32(1);
    let new_addr = ctx.arg(2);
    let old_addr = ctx.arg(3);
    if resource as usize >= RLIMITS {
        return Err(Errno::EINVAL);
    }
    let new = if new_addr != 0 {
        Some(read_limit(ctx, new_addr)?)
    } else {
        None
    };
    // A read of the caller's own limit asks no credentials and holds no other process.
    if pid == 0 && new.is_none() {
        if old_addr != 0 {
            let old = ctx.process.state.lock().rlimits.get(resource);
            write_limit(ctx, old_addr, old)?;
        }
        return Ok(0);
    }
    let target: Arc<Process> = if pid == 0 {
        Arc::clone(&ctx.process)
    } else {
        let global = ctx.process.pidns().global_id(pid).ok_or(Errno::ESRCH)?;
        let (p, t) = {
            let tb = ctx.kernel.table.lock();
            (tb.process(global).cloned(), tb.thread(global).cloned())
        };
        match p {
            Some(p) => p,
            None => t.and_then(|t| t.process()).ok_or(Errno::ESRCH)?,
        }
    };
    let me = ctx.creds();
    let privileged = me.has(CAP_SYS_RESOURCE);
    if !Arc::ptr_eq(&target, &ctx.process) && !privileged {
        let them = target.credentials();
        let same = [them.ruid, them.euid, them.suid]
            .iter()
            .all(|&u| u == me.ruid)
            && [them.rgid, them.egid, them.sgid]
                .iter()
                .all(|&g| g == me.rgid);
        if !same {
            return Err(Errno::EPERM);
        }
    }
    let old = match new {
        Some(n) => {
            let old = set_limit(
                &target,
                resource,
                n,
                privileged,
                ctx.kernel.pseudo.sysctl_value(b"fs/nr_open"),
            )?;
            watch_cpu_limit(ctx, &target, resource, n);
            old
        }
        None => target.state.lock().rlimits.get(resource),
    };
    if old_addr != 0 {
        write_limit(ctx, old_addr, old)?;
    }
    Ok(0)
}
