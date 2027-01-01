//! `ioctl`: the generic requests of any non-`O_PATH` file, then each kind's.
//!
//! | File | Requests |
//! |---|---|
//! | Any | `FIOCLEX`, `FIONCLEX`; `FIONBIO` (the sentry's flag only; the real descriptor stays non-blocking); `FIOASYNC` |
//! | A socket | `FIOSETOWN`, `SIOCSPGRP`, `FIOGETOWN`, `SIOCGPGRP` (`ENOTTY` on any other file) |
//! | A real descriptor | `FIONREAD`; the file requests of `fileioctl`; terminal requests and everything else `ENOTTY` |
//! | A terminal side | Its requests |
//! | A pseudo file | `FIONREAD`: the size less the position; everything else `ENOTTY` |
//! | `/dev/random`, `/dev/urandom` | `FIONREAD` `EINVAL`; everything else `ENOTTY` |
//! | Any other sentry file | `ENOTTY` |
//!
//! A request that only reads a value lands it at the thread's return.

use crate::context::ThreadContext;
use crate::fs::FileKind;
use crate::io::file::{O_ASYNC, O_NONBLOCK, lookup, sentry_of};
use crate::io::user::{land, read_i32};
use crate::platform::{Errno, SysResult};
use crate::refusal::RefusalKind;
use crate::sys::{CallTable, nr};

pub const FIONREAD: u32 = 0x541B;
pub const FIONBIO: u32 = 0x5421;
pub const FIONCLEX: u32 = 0x5450;
pub const FIOCLEX: u32 = 0x5451;
pub const FIOASYNC: u32 = 0x5452;
pub const FIOSETOWN: u32 = 0x8901;
pub const SIOCSPGRP: u32 = 0x8902;
pub const FIOGETOWN: u32 = 0x8903;
pub const SIOCGPGRP: u32 = 0x8904;

/// Registers `ioctl`.
pub(crate) fn register(table: &mut CallTable) {
    table.handle(nr::IOCTL, sys_ioctl);
}

fn sys_ioctl(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (fd, request, arg) = (ctx.arg_i32(0), ctx.arg_u32(1), ctx.arg(2));
    let file = lookup(ctx, fd)?;
    if file.is_path() {
        return Err(Errno::EBADF);
    }
    match request {
        FIOCLEX | FIONCLEX => {
            crate::fs::fd::table_ref(ctx).set_cloexec(fd, request == FIOCLEX)?;
            return Ok(0);
        }
        FIONBIO => {
            let on = read_i32(ctx, arg)? != 0;
            let s = file.status();
            file.set_status(if on { s | O_NONBLOCK } else { s & !O_NONBLOCK });
            return Ok(0);
        }
        FIOASYNC => {
            let on = read_i32(ctx, arg)? != 0;
            if !matches!(
                file.kind,
                FileKind::Socket
                    | FileKind::Pipe
                    | FileKind::Fifo
                    | FileKind::Inotify
                    | FileKind::Terminal
            ) {
                return Err(Errno::ENOTTY);
            }
            let s = file.status();
            if (s & O_ASYNC != 0) != on {
                crate::io::asyncio::arm(ctx, fd, &file, on)?;
                file.set_status(if on { s | O_ASYNC } else { s & !O_ASYNC });
            }
            return Ok(0);
        }
        FIOSETOWN | SIOCSPGRP | FIOGETOWN | SIOCGPGRP => {
            if file.kind != FileKind::Socket {
                return Err(Errno::ENOTTY);
            }
            if matches!(request, FIOGETOWN | SIOCGPGRP) {
                let owner = crate::io::fcntl::get_owner(ctx, &file) as i32;
                land(ctx, arg, &owner.to_ne_bytes())?;
            } else {
                let id = read_i32(ctx, arg)?;
                crate::io::fcntl::set_owner(ctx, &file, id)?;
            }
            return Ok(0);
        }
        _ => {}
    }
    if file.kind == FileKind::Socket {
        return socket_ioctl(ctx, &file, request, arg);
    }
    if let Some(o) = sentry_of(&file).cloned() {
        return o.ioctl(ctx, &file, request, arg);
    }
    if let Some(answer) = crate::io::fileioctl::real_file_ioctl(ctx, &file, request, arg) {
        return answer;
    }
    match (request, file.raw()) {
        (FIONREAD, Some(raw)) => {
            let n = ctx.kernel.host().io_fionread(raw)?;
            land(ctx, arg, &n.to_ne_bytes())?;
            Ok(0)
        }
        _ => Err(Errno::ENOTTY),
    }
}

/// `TIOCOUTQ`.
pub const TIOCOUTQ: u32 = 0x5411;
/// `SIOCGSTAMP`.
pub const SIOCGSTAMP: u32 = 0x8906;
/// `SIOCATMARK`.
pub const SIOCATMARK: u32 = 0x8905;
/// `SIOCOUTQNSD`.
pub const SIOCOUTQNSD: u32 = 0x894B;
/// `SIOCGIFCONF`.
pub const SIOCGIFCONF: u32 = 0x8912;
/// `SIOCETHTOOL`.
pub const SIOCETHTOOL: u32 = 0x8946;
/// The network device reads a socket takes, each of one `ifreq`.
pub const DEVICE_READS: [u32; 12] = [
    0x8910, 0x8913, 0x8915, 0x8917, 0x8919, 0x891B, 0x891D, 0x8921, 0x8927, 0x8933, 0x8942, 0x8970,
];
/// The size of `struct ifreq`.
pub const IFREQ_SIZE: usize = 40;
/// The largest `SIOCGIFCONF` buffer.
pub const IFCONF_MAX: usize = 64 * 1024;

/// The requests of a socket: `FIONREAD`, `TIOCOUTQ`, `SIOCATMARK` and `SIOCOUTQNSD` of a TCP
/// stream, `SIOCGSTAMP`, `SIOCGIFCONF` and the
/// network device reads, which for a Unix socket of a namespace a process made go to that
/// namespace's query socket; `SIOCETHTOOL` `EOPNOTSUPP`; everything else `ENOTTY`.
fn socket_ioctl(
    ctx: &mut ThreadContext,
    file: &crate::io::file::FileRef,
    request: u32,
    arg: u64,
) -> SysResult<u64> {
    use crate::io::user::{read, write};
    let host = ctx.kernel.host();
    let raw = file.raw().ok_or(Errno::ENOTTY)?;
    let record = crate::net::tokens::socket_of(file);
    // A Unix socket of a made namespace asks that namespace's helper about its devices.
    let device_fd = |for_devices: bool| -> SysResult<(i32, Option<crate::platform::HostFd>)> {
        match record {
            Some(s)
                if for_devices
                    && s.kind.family == crate::net::consts::AF_UNIX
                    && s.ns.is_made() =>
            {
                let q = s.ns.query_socket(host)?;
                Ok((q.raw(), Some(q)))
            }
            _ => Ok((raw, None)),
        }
    };
    let features = ctx.kernel.net.features;
    match request {
        FIONREAD => {
            let n = host.io_fionread(raw)?;
            land(ctx, arg, &n.to_ne_bytes())?;
            Ok(0)
        }
        SIOCATMARK if !features.urgent_data => {
            Err(ctx.refuse(RefusalKind::ClosedFeature, Errno::ENOTTY))
        }
        SIOCGSTAMP if !features.socket_timestamps => {
            Err(ctx.refuse(RefusalKind::ClosedFeature, Errno::ENOTTY))
        }
        SIOCATMARK | SIOCOUTQNSD if !record.is_some_and(|s| s.kind.is_tcp()) => Err(Errno::ENOTTY),
        TIOCOUTQ | SIOCATMARK | SIOCOUTQNSD => {
            let mut b = [0u8; 4];
            host.net_ioctl(raw, request, &mut b)?;
            land(ctx, arg, &b)?;
            Ok(0)
        }
        SIOCGSTAMP => {
            let mut b = [0u8; 16];
            host.net_ioctl(raw, request, &mut b)?;
            write(ctx, arg, &b)?;
            Ok(0)
        }
        SIOCGIFCONF => {
            let mut conf = [0u8; 16];
            read(ctx, arg, &mut conf)?;
            let len = i32::from_ne_bytes([conf[0], conf[1], conf[2], conf[3]]);
            let buf = u64::from_ne_bytes(conf[8..16].try_into().unwrap_or([0; 8]));
            let (fd, _held) = device_fd(true)?;
            let used = if buf == 0 {
                host.net_ifconf(fd, None)?
            } else {
                let room = (len.max(0) as usize).min(IFCONF_MAX);
                let mut records = vec![0u8; room];
                let used = host.net_ifconf(fd, Some(&mut records))?.min(room);
                write(ctx, buf, &records[..used])?;
                used
            };
            conf[0..4].copy_from_slice(&(used as i32).to_ne_bytes());
            write(ctx, arg, &conf[..4])?;
            Ok(0)
        }
        SIOCETHTOOL => Err(Errno::EOPNOTSUPP),
        r if DEVICE_READS.contains(&r) => {
            let mut req = [0u8; IFREQ_SIZE];
            read(ctx, arg, &mut req)?;
            let (fd, _held) = device_fd(true)?;
            host.net_ioctl(fd, r, &mut req)?;
            write(ctx, arg, &req)?;
            Ok(0)
        }
        _ => Err(Errno::ENOTTY),
    }
}

/// `FIONREAD` of a file with a size and a position: the size less the position, as an `int`.
pub fn fionread_of(ctx: &ThreadContext, arg: u64, size: u64, pos: u64) -> SysResult<u64> {
    // The kernel's `i_size_read(inode) - file->f_pos`, cut to an int: a position past the end
    // answers a negative count.
    let n = (size as i64).wrapping_sub(pos as i64) as i32;
    land(ctx, arg, &n.to_ne_bytes())?;
    Ok(0)
}

/// The generic requests the sentry objects leave to this module.
pub fn generic(request: u32) -> bool {
    matches!(
        request,
        FIOCLEX | FIONCLEX | FIONBIO | FIOASYNC | FIOSETOWN | SIOCSPGRP | FIOGETOWN | SIOCGPGRP
    )
}

#[cfg(test)]
#[path = "ioctl.test.rs"]
mod tests;
