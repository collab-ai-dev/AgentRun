//! The descriptor calls: `close`, `dup`, `dup2`, `dup3`, `close_range`.

use super::fd::{self, NR_OPEN_MAX};
use super::types::{CLOSE_RANGE_CLOEXEC, CLOSE_RANGE_UNSHARE, O_CLOEXEC};
use crate::context::ThreadContext;
use crate::platform::{Errno, SysResult};
use std::sync::Arc;

/// `close(fd)`.
pub fn sys_close(ctx: &mut ThreadContext) -> SysResult<u64> {
    let n = ctx.arg_i32(0);
    fd::close(ctx, n)
}

/// `dup(fd)`: the lowest free number.
pub fn sys_dup(ctx: &mut ThreadContext) -> SysResult<u64> {
    let old = ctx.arg_i32(0);
    let file = fd::file(ctx, old)?;
    fd::install(ctx, file, 0, false).map(|n| n as u64)
}

/// `dup2(old, new)`: `old == new` checks `old` and answers `new`.
pub fn sys_dup2(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (old, new) = (ctx.arg_u32(0), ctx.arg_u32(1));
    if old == new {
        fd::file(ctx, old as i32)?;
        return Ok(u64::from(new));
    }
    dup_to(ctx, old, new, false)
}

/// `dup3(old, new, flags)`: `old == new`, or a flag other than `O_CLOEXEC`, `EINVAL`.
pub fn sys_dup3(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (old, new, flags) = (ctx.arg_u32(0), ctx.arg_u32(1), ctx.arg_u32(2));
    if flags & !O_CLOEXEC != 0 || old == new {
        return Err(Errno::EINVAL);
    }
    dup_to(ctx, old, new, flags & O_CLOEXEC != 0)
}

/// Puts `old`'s file at `new`: `new` at or above the soft limit `EBADF`, then `old` (`EBADF`);
/// the replaced entry ends with no lock held, its flush error answering nobody.
fn dup_to(ctx: &mut ThreadContext, old: u32, new: u32, cloexec: bool) -> SysResult<u64> {
    if u64::from(new) >= ctx.process.nofile_limit() || new >= NR_OPEN_MAX as u32 {
        return Err(Errno::EBADF);
    }
    let file = fd::file(ctx, old as i32)?;
    // The table borrowed: no count of it; the looked-up file moves into the entry.
    let table = fd::table_ref(ctx);
    let owner = table.owner();
    let replaced = table.set(new as i32, file, cloexec)?;
    if let Some(old) = replaced {
        fd::release_locks(&ctx.kernel, owner, &old.file);
        fd::end_dropped(&ctx.kernel, &ctx.process, old.file);
    }
    Ok(u64::from(new))
}

/// `close_range(first, last, flags)`: flags other than `CLOSE_RANGE_UNSHARE` and
/// `CLOSE_RANGE_CLOEXEC`, or `first > last`, `EINVAL`; the ends clamped to `INT_MAX`; unshare
/// first, then mark or remove.
pub fn sys_close_range(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (first, last, flags) = (ctx.arg_u32(0), ctx.arg_u32(1), ctx.arg_u32(2));
    if flags & !(CLOSE_RANGE_UNSHARE | CLOSE_RANGE_CLOEXEC) != 0 || first > last {
        return Err(Errno::EINVAL);
    }
    let first = first.min(i32::MAX as u32) as i32;
    let last = last.min(i32::MAX as u32) as i32;
    if flags & CLOSE_RANGE_UNSHARE != 0 && fd::table_shared(ctx) {
        let copy = Arc::new(fd::table(ctx).copy());
        drop(fd::replace_table(ctx, copy));
    }
    let table = fd::table(ctx);
    if flags & CLOSE_RANGE_CLOEXEC != 0 {
        table.cloexec_range(first, last);
        return Ok(0);
    }
    let removed = table.remove_range(first, last);
    ctx.fs.cache.clear();
    for (_, entry) in removed {
        fd::release_locks(&ctx.kernel, table.owner(), &entry.file);
        fd::end_dropped(&ctx.kernel, &ctx.process, entry.file);
    }
    Ok(0)
}
