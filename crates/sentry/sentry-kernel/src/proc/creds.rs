//! The credential calls and the change of a thread's credentials. A credential holds sentry IDs;
//! a call translates the IDs it takes from the caller's user namespace (`EINVAL` where it maps
//! none) and the IDs it answers into it (the overflow ID where it maps none). The first namespace
//! maps every ID but -1.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use crate::context::ThreadContext;
use crate::platform::{Errno, SysResult};
use crate::sys::{CallTable, nr};
use crate::task::Credentials;
use crate::task::cred::NO_ID;
use crate::task::rlimit::{RLIM_INFINITY, RLIMIT_NPROC};
use crate::task::userns::{gid_munged, to_kernel_gid, to_kernel_uid, uid_munged};

/// The capability versions: one word, and the two of two words.
pub const CAP_V1: u32 = 0x1998_0330;
pub const CAP_V2: u32 = 0x2007_1026;
pub const CAP_V3: u32 = 0x2008_0522;
/// The most groups.
pub const NGROUPS_MAX: usize = 65_536;

pub(super) fn register(table: &mut CallTable) {
    table.handle(nr::GETUID, getuid);
    table.handle(nr::GETEUID, geteuid);
    table.handle(nr::GETGID, getgid);
    table.handle(nr::GETEGID, getegid);
    table.handle(nr::GETRESUID, getresuid);
    table.handle(nr::GETRESGID, getresgid);
    table.handle(nr::SETUID, setuid);
    table.handle(nr::SETGID, setgid);
    table.handle(nr::SETREUID, setreuid);
    table.handle(nr::SETREGID, setregid);
    table.handle(nr::SETRESUID, setresuid);
    table.handle(nr::SETRESGID, setresgid);
    table.handle(nr::SETFSUID, setfsuid);
    table.handle(nr::SETFSGID, setfsgid);
    table.handle(nr::GETGROUPS, getgroups);
    table.handle(nr::SETGROUPS, setgroups);
    table.handle(nr::CAPGET, capget);
    table.handle(nr::CAPSET, capset);
}

/// Stores the thread's new credentials. A change of an effective or filesystem ID, or a
/// permitted set not within the old, first makes the process not dumpable and clears its
/// parent-death signal under the state lock; then the credentials are stored (under a new ID
/// when `fresh`), and the leader's change sets the process's copy. The thread wears its new
/// identity before its next call.
pub fn commit_creds(ctx: &ThreadContext, new: Credentials, fresh: bool) {
    let old = ctx.creds();
    if old.change_drops_dumpable(&new) {
        let mut s = ctx.process.state.lock();
        s.dumpable = false;
        s.pdeath_signal = 0;
    }
    let new = Arc::new(new);
    let prev = if fresh {
        ctx.thread.creds.commit_fresh(Arc::clone(&new))
    } else {
        ctx.thread.creds.commit(Arc::clone(&new))
    };
    drop(prev);
    if ctx.thread.id() == ctx.process.id() {
        drop(ctx.process.set_credentials(new));
    }
}

/// A change of the real user to one that is not root and holds more tasks than its limit (the
/// caller left out) marks the thread; any other change of the real user clears the mark.
fn mark_nproc(ctx: &ThreadContext, old: &Credentials, new: &Credentials) {
    if old.ruid == new.ruid {
        return;
    }
    let limit = ctx.process.state.lock().rlimits.get(RLIMIT_NPROC).soft;
    let over = new.ruid != 0 && limit != RLIM_INFINITY && super::tasks_of(ctx, new.ruid) > limit;
    ctx.thread
        .proc
        .nproc_exceeded
        .store(over, Ordering::Release);
}

fn change_uids(
    ctx: &mut ThreadContext,
    f: impl FnOnce(&Credentials) -> SysResult<Credentials>,
) -> SysResult<u64> {
    let old = ctx.creds();
    let new = f(&old)?;
    mark_nproc(ctx, &old, &new);
    commit_creds(ctx, new, false);
    Ok(0)
}

pub fn getuid(ctx: &mut ThreadContext) -> SysResult<u64> {
    let c = ctx.creds();
    Ok(u64::from(uid_munged(&c.userns, c.ruid)))
}

pub fn geteuid(ctx: &mut ThreadContext) -> SysResult<u64> {
    let c = ctx.creds();
    Ok(u64::from(uid_munged(&c.userns, c.euid)))
}

pub fn getgid(ctx: &mut ThreadContext) -> SysResult<u64> {
    let c = ctx.creds();
    Ok(u64::from(gid_munged(&c.userns, c.rgid)))
}

pub fn getegid(ctx: &mut ThreadContext) -> SysResult<u64> {
    let c = ctx.creds();
    Ok(u64::from(gid_munged(&c.userns, c.egid)))
}

/// A user ID a call names, as a sentry ID: -1 stays -1 where `keep` (unchanged), else an unmapped
/// ID answers `EINVAL`.
fn uid_arg(ctx: &ThreadContext, id: u32, keep: bool) -> SysResult<u32> {
    if keep && id == NO_ID {
        return Ok(NO_ID);
    }
    let c = ctx.creds();
    to_kernel_uid(&c.userns, id).ok_or(Errno::EINVAL)
}

/// A group ID a call names, as a sentry ID.
fn gid_arg(ctx: &ThreadContext, id: u32, keep: bool) -> SysResult<u32> {
    if keep && id == NO_ID {
        return Ok(NO_ID);
    }
    let c = ctx.creds();
    to_kernel_gid(&c.userns, id).ok_or(Errno::EINVAL)
}

fn write_three(ctx: &ThreadContext, addrs: [u64; 3], ids: [u32; 3]) -> SysResult<u64> {
    for (a, v) in addrs.iter().zip(ids) {
        ctx.space
            .write(*a, &v.to_le_bytes())
            .map_err(|_| Errno::EFAULT)?;
    }
    Ok(0)
}

pub fn getresuid(ctx: &mut ThreadContext) -> SysResult<u64> {
    let c = ctx.creds();
    let m = |id: u32| uid_munged(&c.userns, id);
    write_three(
        ctx,
        [ctx.arg(0), ctx.arg(1), ctx.arg(2)],
        [m(c.ruid), m(c.euid), m(c.suid)],
    )
}

pub fn getresgid(ctx: &mut ThreadContext) -> SysResult<u64> {
    let c = ctx.creds();
    let m = |id: u32| gid_munged(&c.userns, id);
    write_three(
        ctx,
        [ctx.arg(0), ctx.arg(1), ctx.arg(2)],
        [m(c.rgid), m(c.egid), m(c.sgid)],
    )
}

pub fn setuid(ctx: &mut ThreadContext) -> SysResult<u64> {
    let uid = uid_arg(ctx, ctx.arg_u32(0), false)?;
    change_uids(ctx, |c| c.set_uid(uid))
}

pub fn setreuid(ctx: &mut ThreadContext) -> SysResult<u64> {
    let r = uid_arg(ctx, ctx.arg_u32(0), true)?;
    let e = uid_arg(ctx, ctx.arg_u32(1), true)?;
    change_uids(ctx, |c| c.set_reuid(r, e))
}

pub fn setresuid(ctx: &mut ThreadContext) -> SysResult<u64> {
    let r = uid_arg(ctx, ctx.arg_u32(0), true)?;
    let e = uid_arg(ctx, ctx.arg_u32(1), true)?;
    let s = uid_arg(ctx, ctx.arg_u32(2), true)?;
    change_uids(ctx, |c| c.set_resuid(r, e, s))
}

pub fn setgid(ctx: &mut ThreadContext) -> SysResult<u64> {
    let gid = gid_arg(ctx, ctx.arg_u32(0), false)?;
    change_uids(ctx, |c| c.set_gid(gid))
}

pub fn setregid(ctx: &mut ThreadContext) -> SysResult<u64> {
    let r = gid_arg(ctx, ctx.arg_u32(0), true)?;
    let e = gid_arg(ctx, ctx.arg_u32(1), true)?;
    change_uids(ctx, |c| c.set_regid(r, e))
}

pub fn setresgid(ctx: &mut ThreadContext) -> SysResult<u64> {
    let r = gid_arg(ctx, ctx.arg_u32(0), true)?;
    let e = gid_arg(ctx, ctx.arg_u32(1), true)?;
    let s = gid_arg(ctx, ctx.arg_u32(2), true)?;
    change_uids(ctx, |c| c.set_resgid(r, e, s))
}

/// `setfsuid`: answers the old ID; an unmapped ID changes nothing.
pub fn setfsuid(ctx: &mut ThreadContext) -> SysResult<u64> {
    let old = ctx.creds();
    let was = uid_munged(&old.userns, old.fsuid);
    if let Some(id) = to_kernel_uid(&old.userns, ctx.arg_u32(0))
        && let Some(new) = old.set_fsuid(id)
    {
        commit_creds(ctx, new, false);
    }
    Ok(u64::from(was))
}

/// `setfsgid`: answers the old ID; an unmapped ID changes nothing.
pub fn setfsgid(ctx: &mut ThreadContext) -> SysResult<u64> {
    let old = ctx.creds();
    let was = gid_munged(&old.userns, old.fsgid);
    if let Some(id) = to_kernel_gid(&old.userns, ctx.arg_u32(0))
        && let Some(new) = old.set_fsgid(id)
    {
        commit_creds(ctx, new, false);
    }
    Ok(u64::from(was))
}

/// `getgroups`.
pub fn getgroups(ctx: &mut ThreadContext) -> SysResult<u64> {
    let size = ctx.arg_i32(0);
    let list = ctx.arg(1);
    if size < 0 {
        return Err(Errno::EINVAL);
    }
    let c = ctx.creds();
    let n = c.groups.len();
    if size == 0 {
        return Ok(n as u64);
    }
    if (size as usize) < n {
        return Err(Errno::EINVAL);
    }
    let bytes: Vec<u8> = c
        .groups
        .iter()
        .flat_map(|&g| gid_munged(&c.userns, g).to_le_bytes())
        .collect();
    drop(c);
    // An empty list asks no write.
    crate::io::user::write(ctx, list, &bytes)?;
    Ok(n as u64)
}

/// `setgroups`: the right first (`CAP_SETGID` over the caller's own namespace, and in a made one
/// a group map with `setgroups` not denied), then the count, then the list, each group mapped.
pub fn setgroups(ctx: &mut ThreadContext) -> SysResult<u64> {
    let size = ctx.arg_i32(0);
    let list = ctx.arg(1);
    let old = ctx.creds();
    if !super::userns::may_setgroups(&old) {
        return Err(Errno::EPERM);
    }
    if size < 0 || size as usize > NGROUPS_MAX {
        return Err(Errno::EINVAL);
    }
    let mut bytes = vec![0u8; size as usize * 4];
    if size > 0 {
        ctx.space
            .read(list, &mut bytes)
            .map_err(|_| Errno::EFAULT)?;
    }
    let groups: Vec<u32> = bytes
        .chunks_exact(4)
        .map(|b| to_kernel_gid(&old.userns, u32::from_le_bytes([b[0], b[1], b[2], b[3]])))
        .collect::<Option<Vec<u32>>>()
        .ok_or(Errno::EINVAL)?;
    let new = old.set_groups(&groups)?;
    commit_creds(ctx, new, false);
    Ok(0)
}

/// Reads a capability header, the version first as the kernel does: one read of both words,
/// else the version alone (and the pid unread); an unknown version writes the newest back.
/// Answers the version's count of words (`None` for an unknown version) and the pid when read.
fn cap_header(ctx: &ThreadContext, hdr: u64) -> SysResult<(Option<usize>, Option<i32>)> {
    let mut whole = [0u8; 8];
    let (version, pid) = if crate::io::user::read(ctx, hdr, &mut whole).is_ok() {
        let [a, b, c, d, e, f, g, h] = whole;
        (
            u32::from_le_bytes([a, b, c, d]),
            Some(i32::from_le_bytes([e, f, g, h])),
        )
    } else {
        let mut b = [0u8; 4];
        crate::io::user::read(ctx, hdr, &mut b).map_err(|_| Errno::EFAULT)?;
        (u32::from_le_bytes(b), None)
    };
    let words = match version {
        CAP_V1 => Some(1),
        CAP_V2 | CAP_V3 => Some(2),
        _ => {
            ctx.space
                .write(hdr, &CAP_V3.to_le_bytes())
                .map_err(|_| Errno::EFAULT)?;
            None
        }
    };
    Ok((words, pid))
}

/// The pid word of a capability header, read once the version is known.
fn cap_pid(ctx: &ThreadContext, hdr: u64) -> SysResult<i32> {
    let at = hdr.checked_add(4).ok_or(Errno::EFAULT)?;
    let mut b = [0u8; 4];
    crate::io::user::read(ctx, at, &mut b).map_err(|_| Errno::EFAULT)?;
    Ok(i32::from_le_bytes(b))
}

/// `capget`.
pub fn capget(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (hdr, data) = (ctx.arg(0), ctx.arg(1));
    let (words, pid) = cap_header(ctx, hdr)?;
    let Some(words) = words else {
        return if data == 0 { Ok(0) } else { Err(Errno::EINVAL) };
    };
    if data == 0 {
        return Ok(0);
    }
    let pid = match pid {
        Some(pid) => pid,
        None => cap_pid(ctx, hdr)?,
    };
    if pid < 0 {
        return Err(Errno::EINVAL);
    }
    let own = super::ids::local(ctx, ctx.thread.id());
    let creds = if pid == 0 || pid == own {
        ctx.creds()
    } else {
        let global = ctx.process.pidns().global_id(pid).ok_or(Errno::ESRCH)?;
        let thread = ctx.kernel.table.lock().thread(global).cloned();
        crate::context::CredsRef::Read(thread.ok_or(Errno::ESRCH)?.creds.get())
    };
    let mut out = [0u8; 24];
    let mut at = 0;
    for w in 0..words {
        let shift = 32 * w;
        for set in [
            creds.caps.effective,
            creds.caps.permitted,
            creds.caps.inheritable,
        ] {
            out[at..at + 4].copy_from_slice(&((set >> shift) as u32).to_le_bytes());
            at += 4;
        }
    }
    drop(creds);
    crate::io::user::land(ctx, data, &out[..at])?;
    Ok(0)
}

/// `capset`.
pub fn capset(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (hdr, data) = (ctx.arg(0), ctx.arg(1));
    let (words, pid) = cap_header(ctx, hdr)?;
    let Some(words) = words else {
        return Err(Errno::EINVAL);
    };
    let pid = match pid {
        Some(pid) => pid,
        None => cap_pid(ctx, hdr)?,
    };
    let own = super::ids::local(ctx, ctx.thread.id());
    if pid != 0 && pid != own {
        return Err(Errno::EPERM);
    }
    let mut b = vec![0u8; words * 12];
    ctx.space.read(data, &mut b).map_err(|_| Errno::EFAULT)?;
    let mut sets = [0u64; 3];
    for w in 0..words {
        for (i, set) in sets.iter_mut().enumerate() {
            let at = w * 12 + i * 4;
            let v = u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
            *set |= u64::from(v) << (32 * w);
        }
    }
    let old = ctx.creds();
    let new = old.set_caps(sets[0], sets[1], sets[2])?;
    commit_creds(ctx, new, false);
    Ok(0)
}
