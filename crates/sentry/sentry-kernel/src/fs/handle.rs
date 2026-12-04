//! File handles and syncs: `name_to_handle_at`, `open_by_handle_at`, `sync` and `syncfs`.
//!
//! `name_to_handle_at` answers the guest kernel's handle of a real file with the ID of the view
//! mount the lookup resolved, and `EOPNOTSUPP` for an object of the sentry's own trees. No call
//! opens a file by its handle: a handle reaches any object of its filesystem, past the view, so
//! `open_by_handle_at` checks its directory descriptor as the kernel does and answers `EPERM` to
//! every caller. `sync` syncs the filesystem of each mount of the caller's view and answers 0.

use super::fd;
use super::fs_state;
use super::meta::{by_fd, mount_of};
use super::path::{self, resolve};
use super::types::{AT_EMPTY_PATH, AT_FDCWD, AT_SYMLINK_FOLLOW, O_NOFOLLOW, O_PATH};
use crate::context::ThreadContext;
use crate::io::user;
use crate::platform::{Errno, HostFd, SysResult};
use crate::sys::{CallTable, nr};

/// The most bytes of a handle.
pub const MAX_HANDLE_SZ: u32 = 128;
/// `AT_HANDLE_MNT_ID_UNIQUE`: the mount ID is 64 bits.
pub const AT_HANDLE_MNT_ID_UNIQUE: u32 = 0x001;
/// `AT_HANDLE_FID`: a handle that need not open.
pub const AT_HANDLE_FID: u32 = 0x200;
/// The size of `struct file_handle` before its bytes.
pub const HANDLE_HEADER: usize = 8;

/// Registers the handle and sync calls.
pub(crate) fn register(table: &mut CallTable) {
    table.handle(nr::NAME_TO_HANDLE_AT, sys_name_to_handle_at);
    table.handle(nr::OPEN_BY_HANDLE_AT, sys_open_by_handle_at);
    table.handle(nr::SYNC, sys_sync);
    table.handle(nr::SYNCFS, sys_syncfs);
}

/// A handle the guest kernel answered.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileHandle {
    /// `handle_type`.
    pub kind: i32,
    /// `handle_bytes`: the handle's length, or the room it needs when it did not fit.
    pub size: u32,
    /// The handle's bytes; empty when it did not fit.
    pub bytes: Vec<u8>,
    /// The room was too small (`EOVERFLOW`).
    pub overflow: bool,
}

/// `name_to_handle_at(dirfd, path, handle, mount_id, flags)`, in the kernel's order: a flag
/// outside the four `EINVAL`; an empty path without `AT_EMPTY_PATH` `ENOENT`; the lookup; an
/// object of the sentry `EOPNOTSUPP`; a room above 128 bytes `EINVAL`; then the guest's handle,
/// or `EOVERFLOW` with the room it needs. The view mount's ID is written in both cases.
fn sys_name_to_handle_at(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (dirfd, path_addr, handle, mount_id, flags) = (
        ctx.arg_i32(0),
        ctx.arg(1),
        ctx.arg(2),
        ctx.arg(3),
        ctx.arg_u32(4),
    );
    if flags & !(AT_SYMLINK_FOLLOW | AT_EMPTY_PATH | AT_HANDLE_FID | AT_HANDLE_MNT_ID_UNIQUE) != 0 {
        return Err(Errno::EINVAL);
    }
    let p = path::read_path(ctx, path_addr)?;
    let follow = flags & AT_SYMLINK_FOLLOW != 0;
    let (fd, mount): (HostFd, u64) = if p.is_empty() {
        if flags & AT_EMPTY_PATH == 0 {
            return Err(Errno::ENOENT);
        }
        let f = by_fd(ctx, dirfd)?;
        let Some(real) = f.real.clone() else {
            return Err(Errno::EOPNOTSUPP);
        };
        let mount = mount_of(ctx, f.mount, f.path.as_deref()).map_or(f.mount, |m| m.id);
        (real, mount)
    } else {
        resolve(ctx, dirfd, &p, follow, |ctx, t| {
            if t.tree().is_some() {
                path::stat_target(ctx, t, follow)?;
                return Err(Errno::EOPNOTSUPP);
            }
            if t.rel.is_empty()
                && t.at_mount_root()
                && let Some(root) = t.mount.root()
            {
                return Ok((root.clone(), t.mount.id));
            }
            let open = O_PATH | if follow { 0 } else { O_NOFOLLOW };
            Ok((path::open_target(ctx, t, open, 0)?.0, t.mount.id))
        })?
    };
    let room = user::read_u32(ctx, handle)?;
    if room > MAX_HANDLE_SZ {
        return Err(Errno::EINVAL);
    }
    let h = ctx
        .kernel
        .host()
        .name_to_handle(fd.raw(), room, flags & AT_HANDLE_FID != 0)?;
    let overflow = h.overflow || h.bytes.len() > room as usize;
    let mut answer: SysResult<u64> = if overflow {
        Err(Errno::EOVERFLOW)
    } else {
        Ok(0)
    };
    let id_written = if flags & AT_HANDLE_MNT_ID_UNIQUE != 0 {
        user::write(ctx, mount_id, &mount.to_ne_bytes())
    } else {
        user::write(ctx, mount_id, &(mount as i32).to_ne_bytes())
    };
    if id_written.is_err() {
        return Err(Errno::EFAULT);
    }
    let mut out = Vec::with_capacity(HANDLE_HEADER + h.bytes.len());
    out.extend_from_slice(&h.size.to_ne_bytes());
    out.extend_from_slice(&h.kind.to_ne_bytes());
    if !overflow {
        out.extend_from_slice(&h.bytes);
    }
    if user::write(ctx, handle, &out).is_err() {
        answer = Err(Errno::EFAULT);
    }
    answer
}

/// `open_by_handle_at(dirfd, handle, flags)`: a directory descriptor other than `AT_FDCWD` that
/// names no file, or names an `O_PATH` one, `EBADF`; then `EPERM` for every caller.
fn sys_open_by_handle_at(ctx: &mut ThreadContext) -> SysResult<u64> {
    let dirfd = ctx.arg_i32(0);
    if dirfd != AT_FDCWD {
        let file = fd::file(ctx, dirfd).map_err(|_| Errno::EBADF)?;
        if file.is_path() {
            return Err(Errno::EBADF);
        }
    }
    Err(Errno::EPERM)
}

/// `sync()`: the filesystem of each mount of the caller's view, each descriptor once; always 0.
fn sys_sync(ctx: &mut ThreadContext) -> SysResult<u64> {
    let view = std::sync::Arc::clone(&fs_state(ctx).view);
    let mut seen: Vec<i32> = Vec::new();
    for m in view.mounts() {
        if let Some(root) = m.root() {
            let raw = root.raw();
            if !seen.contains(&raw) {
                seen.push(raw);
                let _ = ctx.kernel.host().syncfs(raw);
            }
        }
    }
    Ok(0)
}

/// `syncfs(fd)`: an `O_PATH` descriptor `EBADF`; a real file's filesystem by the guest; a file of
/// the sentry 0.
fn sys_syncfs(ctx: &mut ThreadContext) -> SysResult<u64> {
    let fd = ctx.arg_i32(0);
    let file = fd::file(ctx, fd)?;
    if file.is_path() {
        return Err(Errno::EBADF);
    }
    match file.raw() {
        Some(real) => ctx.kernel.host().syncfs(real).map(|()| 0),
        None => Ok(0),
    }
}

#[cfg(test)]
#[path = "handle.test.rs"]
mod tests;
