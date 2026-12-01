//! The descriptor makers of the I/O kinds: `pipe`, `pipe2`, `eventfd`, `eventfd2` and
//! `memfd_create`. Each real descriptor the host makes is non-blocking and close-on-exec; the
//! tenant's `O_NONBLOCK` is the sentry's bookkeeping. A call that installed numbers and then fails
//! takes each back, but only while the number still holds the file it put there.

use std::sync::Arc;

use crate::context::ThreadContext;
use crate::fs::FileKind;
use crate::io::file::{
    O_CLOEXEC, O_DIRECT, O_LARGEFILE, O_NONBLOCK, O_RDONLY, O_RDWR, O_WRONLY, install, real_file,
    take_back,
};
use crate::io::user::{read_string, write};
use crate::platform::{Errno, HostFd, SysResult};
use crate::refusal::RefusalKind;
use crate::sys::{CallTable, nr};

/// `O_NOTIFICATION_PIPE`, which `pipe2` refuses.
pub const O_NOTIFICATION_PIPE: u32 = O_EXCL_BIT;
const O_EXCL_BIT: u32 = 0o200;

/// `EFD_SEMAPHORE`.
pub const EFD_SEMAPHORE: u32 = 1;
/// `MFD_CLOEXEC`, `MFD_ALLOW_SEALING`.
pub const MFD_CLOEXEC: u32 = 1;
pub const MFD_ALLOW_SEALING: u32 = 2;
/// The longest memfd name, before its `memfd:` prefix.
pub const MFD_NAME_MAX: usize = 249;

/// Registers the makers.
pub(crate) fn register(table: &mut CallTable) {
    table.handle(nr::PIPE, sys_pipe);
    table.handle(nr::PIPE2, sys_pipe2);
    table.handle(nr::EVENTFD, sys_eventfd);
    table.handle(nr::EVENTFD2, sys_eventfd2);
    table.handle(nr::MEMFD_CREATE, sys_memfd_create);
}

fn sys_pipe(ctx: &mut ThreadContext) -> SysResult<u64> {
    let addr = ctx.arg(0);
    pipe2(ctx, addr, 0)
}

fn sys_pipe2(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (addr, flags) = (ctx.arg(0), ctx.arg_u32(1));
    pipe2(ctx, addr, flags)
}

/// Makes a pipe and installs its two ends: the read end first. A failed install of the second
/// end, or a failed copy of the two numbers, takes the installed numbers back.
pub fn pipe2(ctx: &mut ThreadContext, addr: u64, flags: u32) -> SysResult<u64> {
    if flags & !(O_CLOEXEC | O_NONBLOCK | O_DIRECT) != 0 {
        return Err(Errno::EINVAL);
    }
    let host = Arc::clone(ctx.kernel.host());
    let (r, w) = host.io_pipe(flags & O_DIRECT != 0)?;
    let (r, w) = (HostFd::new(r, Arc::clone(&host)), HostFd::new(w, host));
    let status = flags & (O_NONBLOCK | O_DIRECT);
    let cloexec = flags & O_CLOEXEC != 0;
    let rfile = real_file(r, FileKind::Pipe, O_RDONLY | status);
    let wfile = real_file(w, FileKind::Pipe, O_WRONLY | status);
    let rfd = install(ctx, &rfile, cloexec)?;
    let wfd = match install(ctx, &wfile, cloexec) {
        Ok(n) => n,
        Err(e) => {
            take_back(ctx, rfd, &rfile);
            return Err(e);
        }
    };
    let mut numbers = [0u8; 8];
    numbers[..4].copy_from_slice(&rfd.to_ne_bytes());
    numbers[4..].copy_from_slice(&wfd.to_ne_bytes());
    if let Err(e) = write(ctx, addr, &numbers) {
        take_back(ctx, wfd, &wfile);
        take_back(ctx, rfd, &rfile);
        return Err(e);
    }
    Ok(0)
}

fn sys_eventfd(ctx: &mut ThreadContext) -> SysResult<u64> {
    let initial = ctx.arg_u32(0);
    eventfd2(ctx, initial, 0)
}

fn sys_eventfd2(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (initial, flags) = (ctx.arg_u32(0), ctx.arg_u32(1));
    eventfd2(ctx, initial, flags)
}

/// An eventfd: `EFD_CLOEXEC`, `EFD_NONBLOCK` and `EFD_SEMAPHORE`, others `EINVAL`.
pub fn eventfd2(ctx: &mut ThreadContext, initial: u32, flags: u32) -> SysResult<u64> {
    if flags & !(O_CLOEXEC | O_NONBLOCK | EFD_SEMAPHORE) != 0 {
        return Err(Errno::EINVAL);
    }
    let host = Arc::clone(ctx.kernel.host());
    let raw = host.io_eventfd(initial, flags & EFD_SEMAPHORE != 0)?;
    let fd = HostFd::new(raw, host);
    let status = O_RDWR | (flags & O_NONBLOCK);
    let file = real_file(fd, FileKind::EventFd, status);
    let n = install(ctx, &file, flags & O_CLOEXEC != 0)?;
    Ok(n as u64)
}

fn sys_memfd_create(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (name, flags) = (ctx.arg(0), ctx.arg_u32(1));
    if flags & !(MFD_CLOEXEC | MFD_ALLOW_SEALING) != 0 {
        return Err(ctx.refuse(RefusalKind::MemfdFlag, Errno::EINVAL));
    }
    let name = match read_string(ctx, name, MFD_NAME_MAX) {
        Ok(n) => n,
        Err(e) if e == Errno::ENAMETOOLONG => return Err(Errno::EINVAL),
        Err(e) => return Err(e),
    };
    let host = Arc::clone(ctx.kernel.host());
    let raw = host.io_memfd(&name, flags & MFD_ALLOW_SEALING != 0)?;
    let fd = HostFd::new(raw, host);
    let file = real_file(fd, FileKind::MemFd, O_RDWR | O_LARGEFILE);
    let n = install(ctx, &file, flags & MFD_CLOEXEC != 0)?;
    Ok(n as u64)
}

#[cfg(test)]
#[path = "make.test.rs"]
mod tests;
