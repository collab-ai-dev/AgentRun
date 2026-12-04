//! inotify: an instance is a real guest inotify; a watch of a real file is the guest's, made
//! through an `O_PATH` descriptor the view opened (never a path). A node of the sentry's trees has
//! no real file to watch: where the sentry has no scratch tmpfs to mirror it in, its watch answers
//! `ENOENT`. fanotify is not served.

use std::sync::Arc;

use crate::context::ThreadContext;
use crate::fs::FileKind;
use crate::io::file::{
    O_CLOEXEC, O_DIRECTORY, O_NOFOLLOW, O_NONBLOCK, O_PATH, O_RDONLY, install, lookup, real_file,
};
use crate::platform::{Errno, HostFd, SysResult};
use crate::sys::{CallTable, nr};

/// The bits a watch's mask may hold.
pub const IN_VALID: u32 = 0xF700_EFFF;
pub const IN_DONT_FOLLOW: u32 = 0x0200_0000;
pub const IN_ONLYDIR: u32 = 0x0100_0000;
pub const IN_MASK_CREATE: u32 = 0x1000_0000;
pub const IN_MASK_ADD: u32 = 0x2000_0000;
/// The flags of `inotify_init1`.
pub const IN_CLOEXEC: u32 = O_CLOEXEC;
pub const IN_NONBLOCK: u32 = O_NONBLOCK;

/// Registers the inotify calls.
pub(crate) fn register(table: &mut CallTable) {
    table.handle(nr::INOTIFY_INIT, sys_inotify_init);
    table.handle(nr::INOTIFY_INIT1, sys_inotify_init1);
    table.handle(nr::INOTIFY_ADD_WATCH, sys_inotify_add_watch);
    table.handle(nr::INOTIFY_RM_WATCH, sys_inotify_rm_watch);
}

fn sys_inotify_init(ctx: &mut ThreadContext) -> SysResult<u64> {
    init(ctx, 0)
}

fn sys_inotify_init1(ctx: &mut ThreadContext) -> SysResult<u64> {
    let flags = ctx.arg_u32(0);
    init(ctx, flags)
}

/// An instance: `IN_CLOEXEC` and `IN_NONBLOCK`, others `EINVAL`. It opens read-only.
fn init(ctx: &mut ThreadContext, flags: u32) -> SysResult<u64> {
    if flags & !(IN_CLOEXEC | IN_NONBLOCK) != 0 {
        return Err(Errno::EINVAL);
    }
    let host = Arc::clone(ctx.kernel.host());
    let raw = host.inotify_init()?;
    let file = real_file(
        HostFd::new(raw, host),
        FileKind::Inotify,
        O_RDONLY | (flags & IN_NONBLOCK),
    );
    let n = install(ctx, &file, flags & IN_CLOEXEC != 0)?;
    Ok(n as u64)
}

/// The instance at `fd`: `EBADF` for a number not held or `O_PATH`, `EINVAL` for another kind.
fn instance(ctx: &mut ThreadContext, fd: i32) -> SysResult<i32> {
    let file = lookup(ctx, fd)?;
    if file.is_path() {
        return Err(Errno::EBADF);
    }
    if file.kind != FileKind::Inotify {
        return Err(Errno::EINVAL);
    }
    file.raw().ok_or(Errno::EINVAL)
}

fn sys_inotify_add_watch(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (fd, path, mask) = (ctx.arg_i32(0), ctx.arg(1), ctx.arg_u32(2));
    if mask == 0 || mask & !IN_VALID != 0 {
        return Err(Errno::EINVAL);
    }
    let ifd = instance(ctx, fd)?;
    if mask & IN_MASK_ADD != 0 && mask & IN_MASK_CREATE != 0 {
        return Err(Errno::EINVAL);
    }
    let path = crate::fs::path::read_path(ctx, path)?;
    let mut flags = O_PATH | O_CLOEXEC;
    if mask & IN_DONT_FOLLOW != 0 {
        flags |= O_NOFOLLOW;
    }
    if mask & IN_ONLYDIR != 0 {
        flags |= O_DIRECTORY;
    }
    // The view opens the target; the watch names its real descriptor.
    let n = crate::fs::open::open_path(ctx, crate::fs::types::AT_FDCWD, &path, flags, 0, 0)?;
    let table = crate::fs::fd::table(ctx);
    let entry = table.remove(n);
    let target = entry.as_ref().and_then(|e| e.file.raw());
    let answer = match (target, entry.as_ref()) {
        // The view resolved the target, links followed or not: the guest's watch names the
        // descriptor's own object and follows its link to it alone.
        (Some(t), _) => ctx
            .kernel
            .host()
            .inotify_add_watch(ifd, t, mask & !IN_DONT_FOLLOW),
        (None, Some(e)) => watch_mirror(ctx, ifd, &e.file, mask),
        (None, None) => Err(Errno::ENOENT),
    };
    drop(entry);
    answer.map(|wd| wd as u64)
}

/// A watch of a `/proc` or `/sys` node: its mirror is made and watched. A directory's mirror holds
/// a mirror file of each entry but links; any other sentry node answers `ENOENT`.
fn watch_mirror(
    ctx: &mut ThreadContext,
    ifd: i32,
    file: &crate::fs::OpenFile,
    mask: u32,
) -> SysResult<i32> {
    let path = file.path.clone().ok_or(Errno::ENOENT)?;
    if !super::mirror::mirrors_tree(&path) {
        return Err(Errno::ENOENT);
    }
    let entries = match file.kind {
        FileKind::PseudoDir => {
            let listed = match super::file::sentry_of(file) {
                Some(o) => o.list(ctx).unwrap_or(Ok(Vec::new()))?,
                None => Vec::new(),
            };
            Some(
                listed
                    .into_iter()
                    .filter(|(_, kind)| *kind != crate::pseudo::trees::DT_LNK)
                    .map(|(name, _)| name)
                    .collect::<Vec<_>>(),
            )
        }
        FileKind::Pseudo => None,
        _ => return Err(Errno::ENOENT),
    };
    let host = std::sync::Arc::clone(ctx.kernel.host());
    // The records of watches the guest ended since go first, with the mirrors nothing sees.
    if ctx.kernel.io.mirrors.any()
        && let Some(live) = host.inotify_watches(ifd)
    {
        for gone in ctx.kernel.io.mirrors.drop_ended(ifd, &live) {
            host.mirror_remove(&gone);
        }
    }
    let node = HostFd::new(host.mirror_make(&path, entries.as_deref())?, host);
    let wd = ctx.kernel.host().inotify_add_watch(ifd, node.raw(), mask)?;
    ctx.kernel.io.mirrors.add(ifd, wd, &path);
    Ok(wd)
}

fn sys_inotify_rm_watch(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (fd, wd) = (ctx.arg_i32(0), ctx.arg_i32(1));
    let ifd = instance(ctx, fd)?;
    ctx.kernel.host().inotify_rm_watch(ifd, wd)?;
    if ctx.kernel.io.mirrors.any()
        && let Some(path) = ctx.kernel.io.mirrors.remove(ifd, wd)
    {
        ctx.kernel.host().mirror_remove(&path);
    }
    Ok(0)
}

#[cfg(test)]
#[path = "inotify.test.rs"]
mod tests;
