//! The `ioctl` requests of a real file that is no socket: the file attribute flags
//! (`FS_IOC_GETFLAGS`, `FS_IOC_SETFLAGS`, `FS_IOC_FSGETXATTR`, `FS_IOC_FSSETXATTR`), the extent
//! map (`FS_IOC_FIEMAP`), and the clones (`FICLONE`, `FICLONERANGE`, `FIDEDUPERANGE`).
//!
//! The reads are the guest's on the file's own descriptor and land at the thread's return. A
//! change reads its argument, then refuses a read-only view mount (`EROFS`), then is the guest's,
//! in the thread's identity: the sentry holds no `CAP_LINUX_IMMUTABLE`, so the immutable and
//! append-only flags answer `EPERM` to root too. The sentry serves no shared extents: a clone
//! makes the kernel's checks and answers `EOPNOTSUPP`.

use crate::context::ThreadContext;
use crate::fs::FileKind;
use crate::fs::meta::{by_fd, mount_of, stat_file};
use crate::fs::types::{S_IFDIR, S_IFREG, Stat};
use crate::io::file::{FileRef, O_APPEND};
use crate::io::user::{self, land};
use crate::platform::{Errno, SysResult};

pub const FS_IOC_GETFLAGS: u32 = 0x8008_6601;
pub const FS_IOC_SETFLAGS: u32 = 0x4008_6602;
pub const FS_IOC_FSGETXATTR: u32 = 0x801C_581F;
pub const FS_IOC_FSSETXATTR: u32 = 0x401C_5820;
pub const FS_IOC_FIEMAP: u32 = 0xC020_660B;
pub const FICLONE: u32 = 0x4004_9409;
pub const FICLONERANGE: u32 = 0x4020_940D;
pub const FIDEDUPERANGE: u32 = 0xC018_9436;
/// The size of a `struct fsxattr`.
pub const FSXATTR_SIZE: usize = 28;
/// The size of a `struct fiemap` before its extents, and of one extent.
pub const FIEMAP_HEADER: usize = 32;
pub const FIEMAP_EXTENT: usize = 56;
/// An extent count above this is no request (`EINVAL`).
pub const FIEMAP_MAX_EXTENTS: u32 = u32::MAX / FIEMAP_EXTENT as u32 - 1;
/// The most extents one request maps.
pub const FIEMAP_MAPPED: u32 = 512;
/// A dedupe request's size at most: one page.
const DEDUPE_MAX: usize = 4096;

/// The requests of a real file that is no socket; `None` for any other request.
pub fn real_file_ioctl(
    ctx: &mut ThreadContext,
    file: &FileRef,
    request: u32,
    arg: u64,
) -> Option<SysResult<u64>> {
    let fd = file.raw()?;
    Some(match request {
        FS_IOC_GETFLAGS => get(ctx, fd, request, arg, 4),
        FS_IOC_FSGETXATTR => get(ctx, fd, request, arg, FSXATTR_SIZE),
        FS_IOC_SETFLAGS => set(ctx, file, fd, request, arg, 4),
        FS_IOC_FSSETXATTR => set(ctx, file, fd, request, arg, FSXATTR_SIZE),
        FS_IOC_FIEMAP if matches!(file.kind, FileKind::Regular | FileKind::MemFd) => {
            fiemap(ctx, fd, arg)
        }
        FICLONE => clone(ctx, file, arg as i32),
        FICLONERANGE => {
            let mut b = [0u8; 32];
            match user::read(ctx, arg, &mut b) {
                Ok(()) => clone(ctx, file, i64::from_ne_bytes(word(&b, 0)) as i32),
                Err(e) => Err(e),
            }
        }
        FIDEDUPERANGE => dedupe(ctx, file, arg),
        _ => return None,
    })
}

fn word(b: &[u8], at: usize) -> [u8; 8] {
    let mut w = [0u8; 8];
    w.copy_from_slice(&b[at..at + 8]);
    w
}

/// A read of `len` bytes from the guest, landed at the thread's return.
fn get(ctx: &ThreadContext, fd: i32, request: u32, arg: u64, len: usize) -> SysResult<u64> {
    let mut b = vec![0u8; len];
    ctx.kernel.host().io_ioctl(fd, request, &mut b)?;
    land(ctx, arg, &b)?;
    Ok(0)
}

/// A change: the argument read, the view mount's read-only, then the guest's.
fn set(
    ctx: &mut ThreadContext,
    file: &FileRef,
    fd: i32,
    request: u32,
    arg: u64,
    len: usize,
) -> SysResult<u64> {
    let mut b = vec![0u8; len];
    user::read(ctx, arg, &mut b)?;
    if mount_of(ctx, file.mount, file.path.as_deref()).is_some_and(|m| m.read_only()) {
        return Err(Errno::EROFS);
    }
    ctx.kernel.host().io_ioctl(fd, request, &mut b)?;
    Ok(0)
}

/// `FS_IOC_FIEMAP`: the header read; an extent count above the bound `EINVAL`; at most 512
/// extents asked of the guest; the header written back with the caller's count, and the extents
/// the guest mapped.
fn fiemap(ctx: &ThreadContext, fd: i32, arg: u64) -> SysResult<u64> {
    let mut head = [0u8; FIEMAP_HEADER];
    user::read(ctx, arg, &mut head)?;
    let count = u32::from_ne_bytes([head[24], head[25], head[26], head[27]]);
    if count > FIEMAP_MAX_EXTENTS {
        return Err(Errno::EINVAL);
    }
    let asked = count.min(FIEMAP_MAPPED);
    let mut b = vec![0u8; FIEMAP_HEADER + asked as usize * FIEMAP_EXTENT];
    b[..FIEMAP_HEADER].copy_from_slice(&head);
    b[24..28].copy_from_slice(&asked.to_ne_bytes());
    ctx.kernel.host().io_ioctl(fd, FS_IOC_FIEMAP, &mut b)?;
    let mapped = u32::from_ne_bytes([b[20], b[21], b[22], b[23]]);
    b[24..28].copy_from_slice(&count.to_ne_bytes());
    let written = mapped.min(asked) as usize;
    user::write(ctx, arg, &b[..FIEMAP_HEADER + written * FIEMAP_EXTENT])?;
    Ok(0)
}

/// The stat of an open file of the caller's table.
fn stat_of(ctx: &mut ThreadContext, fd: i32) -> SysResult<Stat> {
    let f = by_fd(ctx, fd)?;
    stat_file(ctx, &f)
}

/// `FICLONE` and `FICLONERANGE` into `dst`: the source descriptor (`EBADF`, `O_PATH` too); two
/// filesystems `EXDEV`; a directory `EISDIR`; not two regular files `EINVAL`; a source not open
/// for reading, a destination not open for writing or with `O_APPEND`, `EBADF`; then
/// `EOPNOTSUPP`.
fn clone(ctx: &mut ThreadContext, dst: &FileRef, src_fd: i32) -> SysResult<u64> {
    let src = crate::fs::fd::file(ctx, src_fd)?;
    if src.is_path() {
        return Err(Errno::EBADF);
    }
    let s = stat_of(ctx, src_fd)?;
    let d = match dst.raw() {
        Some(raw) => ctx.kernel.host().fstat(raw)?,
        None => return Err(Errno::EXDEV),
    };
    if src.raw().is_none() || s.dev != d.dev {
        return Err(Errno::EXDEV);
    }
    if s.kind() == S_IFDIR || d.kind() == S_IFDIR {
        return Err(Errno::EISDIR);
    }
    if s.kind() != S_IFREG || d.kind() != S_IFREG {
        return Err(Errno::EINVAL);
    }
    if !src.readable() || !dst.writable() || dst.status() & O_APPEND != 0 {
        return Err(Errno::EBADF);
    }
    Err(Errno::EOPNOTSUPP)
}

/// `FIDEDUPERANGE`: a request above one page `ENOMEM`; the request read (`EFAULT`); a source not
/// open for reading, or a reserved field set, `EINVAL`; a directory `EISDIR`; a regular file
/// `EOPNOTSUPP`; else `EINVAL`.
fn dedupe(ctx: &mut ThreadContext, file: &FileRef, arg: u64) -> SysResult<u64> {
    let mut c = [0u8; 2];
    user::read(ctx, arg.wrapping_add(16), &mut c)?;
    let count = usize::from(u16::from_ne_bytes(c));
    let size = 24 + count * 32;
    if size > DEDUPE_MAX {
        return Err(Errno::ENOMEM);
    }
    let mut b = vec![0u8; size];
    user::read(ctx, arg, &mut b)?;
    if !file.readable() {
        return Err(Errno::EINVAL);
    }
    if b[18..24].iter().any(|&x| x != 0) {
        return Err(Errno::EINVAL);
    }
    let Some(raw) = file.raw() else {
        return Err(Errno::EINVAL);
    };
    let st = ctx.kernel.host().fstat(raw)?;
    match st.kind() {
        S_IFDIR => Err(Errno::EISDIR),
        S_IFREG => Err(Errno::EOPNOTSUPP),
        _ => Err(Errno::EINVAL),
    }
}

#[cfg(test)]
#[path = "fileioctl.test.rs"]
mod tests;
