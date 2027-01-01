//! `sendfile`, `splice`, `tee` and `copy_file_range`. `vmsplice` is not served: its number has
//! no arm and answers `ENOSYS`.
//!
//! Two tests decide what a sentry file does in a transfer, mirroring the kernel's file of the same
//! kind: whether it **gives a splice** (the kernel's file has `splice_read`) and whether it
//! **takes a splice** (`splice_write`). A file the kernel refuses is refused before a byte moves.
//! Between two real descriptors the guest moves the bytes; a transfer with a sentry file on one
//! side copies through the sentry, and so does one into a socket that takes no pages.

use std::sync::Arc;

use crate::context::ThreadContext;
use crate::fs::{FileKind, OpenFile};
use crate::io::SentryKind;
use crate::io::file::{
    FileRef, O_APPEND, Sink, lookup, nonblocking, pipe_like, sentry_kind, sentry_of,
};
use crate::io::ready::{ReadyWait, look_at, timeout_of};
use crate::io::rw::{PIECE, fatal_pending, fsize_allowed, wait_fd};
use crate::io::sig::raise_thread;
use crate::io::user::{MAX_RW_COUNT, read_u64, write};
use crate::platform::{Errno, POLLHUP, POLLIN, POLLNVAL, POLLOUT, PollEntry, SysResult};
use crate::signals::{SIGPIPE, SIGXFSZ};
use crate::sys::{CallTable, nr};
use crate::task::rlimit::RLIM_INFINITY;

/// `SPLICE_F_NONBLOCK`.
pub const SPLICE_F_NONBLOCK: u32 = 2;
/// `SPLICE_F_MORE`.
pub const SPLICE_F_MORE: u32 = 4;
/// The flags `splice` and `tee` know.
pub const SPLICE_FLAGS: u64 = 0xf;
/// A sentry path of `splice` moves at most this a call.
pub const SPLICE_PIECE: usize = 64 * 1024;

/// Registers the transfers.
pub(crate) fn register(table: &mut CallTable) {
    table.handle(nr::SENDFILE, sys_sendfile);
    table.handle(nr::SPLICE, sys_splice);
    table.handle(nr::TEE, sys_tee);
    table.handle(nr::COPY_FILE_RANGE, sys_copy_file_range);
}

/// Whether the file gives a splice (the kernel's file has `splice_read`).
pub fn gives_splice(file: &OpenFile) -> bool {
    if file.real.is_some() {
        return true;
    }
    sentry_of(file).is_some_and(|o| o.gives_splice())
}

/// Whether the file takes a splice (`splice_write`): every real file but an eventfd, a timerfd
/// and an inotify instance; a sentry file by its kind.
pub fn takes_splice(file: &OpenFile) -> bool {
    if file.real.is_some() {
        return !matches!(
            file.kind,
            FileKind::EventFd | FileKind::TimerFd | FileKind::Inotify
        );
    }
    sentry_of(file).is_some_and(|o| o.takes_splice())
}

/// A real regular file or a memfd.
fn real_regular(file: &OpenFile) -> bool {
    file.real.is_some() && matches!(file.kind, FileKind::Regular | FileKind::MemFd)
}

fn read_offset(ctx: &ThreadContext, addr: u64) -> SysResult<Option<u64>> {
    if addr == 0 {
        return Ok(None);
    }
    read_u64(ctx, addr).map(Some)
}

fn write_offset(ctx: &ThreadContext, addr: u64, v: u64) -> SysResult<()> {
    write(ctx, addr, &v.to_ne_bytes())
}

fn sys_sendfile(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (out_fd, in_fd, off_addr, count) = (ctx.arg_i32(0), ctx.arg_i32(1), ctx.arg(2), ctx.arg(3));
    // 1. The input, open for reading.
    let input = lookup(ctx, in_fd)?;
    if !input.readable() {
        return Err(Errno::EBADF);
    }
    // 2. The offset; an input that takes none `ESPIPE`.
    let offset = read_offset(ctx, off_addr)?;
    if offset.is_some()
        && !matches!(
            input.kind,
            FileKind::Regular | FileKind::MemFd | FileKind::Directory | FileKind::Pseudo
        )
    {
        return Err(Errno::ESPIPE);
    }
    // 3. The count and the offset.
    if (count as i64) < 0 {
        return Err(Errno::EINVAL);
    }
    if let Some(o) = offset
        && ((o as i64) < 0 || o.checked_add(count).is_none_or(|e| e > i64::MAX as u64))
    {
        return Err(Errno::EINVAL);
    }
    let count = count.min(MAX_RW_COUNT) as usize;
    // 4. The output, open for writing.
    let output = lookup(ctx, out_fd)?;
    if !output.writable() {
        return Err(Errno::EBADF);
    }
    // 5. An output that is no pipe, with `O_APPEND`.
    if !pipe_like(output.kind) && output.status() & O_APPEND != 0 {
        return Err(Errno::EINVAL);
    }
    // 6. The input is a regular file: a real one, a memfd or a pseudo file.
    if !(real_regular(&input) || input.kind == FileKind::Pseudo) {
        return Err(Errno::EINVAL);
    }
    // 7. The splice tests.
    if count == 0 {
        return Ok(0);
    }
    if !gives_splice(&input) || (!pipe_like(output.kind) && !takes_splice(&output)) {
        return Err(Errno::EINVAL);
    }
    let guest = real_regular(&input)
        && output.real.is_some()
        && !crate::net::calls::moves_take_bytes(&output)
        && !(real_regular(&output) && ctx.process.fsize_limit() != RLIM_INFINITY);
    let mut off = offset;
    let answer = if guest {
        guest_sendfile(ctx, &input, &output, &mut off, count)
    } else {
        copy_sendfile(ctx, &input, &output, &mut off, count)
    };
    if let (Some(o), Ok(_)) = (off, &answer) {
        write_offset(ctx, off_addr, o)?;
    }
    answer
}

/// The guest's `sendfile` on two real descriptors, in pieces of 1 MiB.
fn guest_sendfile(
    ctx: &mut ThreadContext,
    input: &FileRef,
    output: &FileRef,
    offset: &mut Option<u64>,
    count: usize,
) -> SysResult<u64> {
    let (Some(in_fd), Some(out_fd)) = (input.raw(), output.raw()) else {
        return Err(Errno::EINVAL);
    };
    let host = Arc::clone(ctx.kernel.host());
    let mut room = ReadyWait::of(output, POLLOUT);
    let mut done = 0usize;
    loop {
        if done > 0 && (ctx.thread.interrupted() || fatal_pending(ctx)) {
            break;
        }
        let piece = (count - done).min(PIECE);
        let answer = host.io_sendfile(out_fd, in_fd, offset.as_mut(), piece);
        match answer {
            Ok(0) => break,
            Ok(n) => {
                done += n;
                if done >= count {
                    break;
                }
            }
            Err(e) if e == Errno::EAGAIN => {
                // `EAGAIN` while the output has room is the input's.
                let has_room = look_at(ctx, out_fd, POLLOUT) & POLLOUT != 0;
                if has_room || nonblocking(output) {
                    return if done > 0 { Ok(done as u64) } else { Err(e) };
                }
                if let Err(w) = room.wait(ctx, out_fd, || timeout_of(output, POLLOUT)) {
                    return if done > 0 { Ok(done as u64) } else { Err(w) };
                }
            }
            Err(e) if e == Errno::EPIPE => {
                raise_thread(ctx, SIGPIPE);
                return if done > 0 { Ok(done as u64) } else { Err(e) };
            }
            Err(e) => return if done > 0 { Ok(done as u64) } else { Err(e) },
        }
    }
    Ok(done as u64)
}

/// Reads a piece of the input into `buf`: a real input at an offset (its position when none
/// given), a pseudo file at its own position.
fn read_piece(
    ctx: &mut ThreadContext,
    input: &FileRef,
    at: Option<u64>,
    buf: &mut Vec<u8>,
    max: usize,
) -> SysResult<usize> {
    buf.clear();
    if let Some(fd) = input.raw() {
        buf.resize(max, 0);
        let n = ctx.kernel.host().io_read(fd, buf, at)?;
        buf.truncate(n);
        return Ok(n);
    }
    let Some(o) = sentry_of(input).cloned() else {
        return Err(Errno::EINVAL);
    };
    let mut sink = crate::io::file::BufSink { buf, limit: max };
    o.read(ctx, input, &mut sink, max, at)
}

/// Writes a piece to the output; a blocking pipe or socket waits for room. A socket the sentry
/// must see the bytes of takes them through the sentry's send.
fn write_piece(ctx: &mut ThreadContext, output: &FileRef, data: &[u8]) -> SysResult<usize> {
    if crate::net::calls::write_needs_send(output) {
        return crate::net::calls::send_bytes(ctx, output, data, false).map(|n| n as usize);
    }
    if let Some(fd) = output.raw() {
        let mut room = ReadyWait::of(output, POLLOUT);
        loop {
            match ctx.kernel.host().io_write(fd, data, None) {
                Err(e) if e == Errno::EAGAIN && !nonblocking(output) => {
                    room.wait(ctx, fd, || timeout_of(output, POLLOUT))?;
                }
                Err(e) if e == Errno::EPIPE => {
                    raise_thread(ctx, SIGPIPE);
                    return Err(e);
                }
                other => return other,
            }
        }
    }
    let Some(o) = sentry_of(output).cloned() else {
        return Err(Errno::EINVAL);
    };
    o.write(ctx, output, data, None)
}

/// The sentry's copy: 1 MiB a step, until a read of 0, a short write, an interrupt between two
/// steps, or an error. A real input with no offset reads at its position, set after the bytes
/// the output took; a pseudo file moves its position back by what the output left. A read error
/// answers the error even after a piece moved.
fn copy_sendfile(
    ctx: &mut ThreadContext,
    input: &FileRef,
    output: &FileRef,
    offset: &mut Option<u64>,
    count: usize,
) -> SysResult<u64> {
    let host = Arc::clone(ctx.kernel.host());
    let real_pos = match (offset.is_none(), input.raw()) {
        (true, Some(fd)) => Some(host.io_lseek(fd, 0, crate::io::rw::SEEK_CUR)?),
        _ => None,
    };
    let mut at = offset.or(real_pos);
    let mut buf = Vec::new();
    let mut done = 0usize;
    let answer = loop {
        if done > 0 && (ctx.thread.interrupted() || fatal_pending(ctx)) {
            break Ok(done);
        }
        let want = (count - done).min(PIECE);
        let want = match fsize_allowed(ctx, output, None, want as u64) {
            Ok(n) => n as usize,
            Err(e) => break if done > 0 { Ok(done) } else { Err(e) },
        };
        let n = match read_piece(ctx, input, at, &mut buf, want) {
            Ok(n) => n,
            Err(e) => {
                *offset = None;
                return Err(e);
            }
        };
        if n == 0 {
            break Ok(done);
        }
        let w = match write_piece(ctx, output, &buf[..n]) {
            Ok(w) => w,
            Err(e) => {
                if at.is_none()
                    && let Some(o) = sentry_of(input)
                {
                    o.unread(n as u64);
                }
                break if done > 0 { Ok(done) } else { Err(e) };
            }
        };
        if w < n
            && at.is_none()
            && let Some(o) = sentry_of(input)
        {
            o.unread((n - w) as u64);
        }
        done += w;
        if let Some(a) = at.as_mut() {
            *a += w as u64;
        }
        if w < n || done >= count {
            break Ok(done);
        }
    };
    if offset.is_some() {
        *offset = at;
    } else if let (Some(fd), Some(pos)) = (input.raw(), at) {
        let _ = host.io_lseek(fd, pos as i64, crate::io::rw::SEEK_SET);
    }
    answer.map(|n| n as u64)
}

/// The checks `splice` and `tee` make of their files.
fn files(ctx: &mut ThreadContext, in_fd: i32, out_fd: i32) -> SysResult<(FileRef, FileRef)> {
    let input = lookup(ctx, in_fd)?;
    let output = lookup(ctx, out_fd)?;
    if !input.readable() || !output.writable() {
        return Err(Errno::EBADF);
    }
    Ok((input, output))
}

fn sys_splice(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (in_fd, off_in, out_fd, off_out, len, flags) = (
        ctx.arg_i32(0),
        ctx.arg(1),
        ctx.arg_i32(2),
        ctx.arg(3),
        ctx.arg(4),
        ctx.arg(5),
    );
    if len == 0 {
        return Ok(0);
    }
    if flags & !SPLICE_FLAGS != 0 {
        return Err(Errno::EINVAL);
    }
    let (input, output) = files(ctx, in_fd, out_fd)?;
    let nonblock =
        flags as u32 & SPLICE_F_NONBLOCK != 0 || nonblocking(&input) || nonblocking(&output);
    let len = len.min(MAX_RW_COUNT) as usize;
    if input.real.is_some() && output.real.is_some() {
        if crate::net::calls::moves_take_bytes(&output) {
            let more = flags as u32 & SPLICE_F_MORE != 0;
            return splice_into_send(ctx, &input, off_in, &output, off_out, len, nonblock, more);
        }
        return guest_splice(ctx, &input, off_in, &output, off_out, len, nonblock);
    }
    sentry_splice(ctx, &input, off_in, &output, off_out, len, nonblock)
}

/// The guest's `splice` with `SPLICE_F_NONBLOCK`, bounded by `RLIMIT_FSIZE` of a regular
/// output; a blocking call that meets `EAGAIN` polls both sides once and waits on the one not
/// ready, for a socket no longer than its timeout.
#[allow(clippy::too_many_arguments)]
fn guest_splice(
    ctx: &mut ThreadContext,
    input: &FileRef,
    off_in: u64,
    output: &FileRef,
    off_out: u64,
    len: usize,
    nonblock: bool,
) -> SysResult<u64> {
    let (Some(in_fd), Some(out_fd)) = (input.raw(), output.raw()) else {
        return Err(Errno::EINVAL);
    };
    let mut oin = read_offset(ctx, off_in)?;
    let mut oout = read_offset(ctx, off_out)?;
    let len = fsize_allowed(ctx, output, oout, len as u64)? as usize;
    let host = Arc::clone(ctx.kernel.host());
    let mut bytes = ReadyWait::of(input, POLLIN);
    let mut room = ReadyWait::of(output, POLLOUT);
    let answer = loop {
        match host.io_splice(
            in_fd,
            oin.as_mut(),
            out_fd,
            oout.as_mut(),
            len,
            SPLICE_F_NONBLOCK,
        ) {
            Err(e) if e == Errno::EAGAIN && !nonblock => {
                // A side is ready where it reports what the call needs, or its end: an unread
                // entry of a socket's error queue is neither.
                let ready =
                    |fd, events| look_at(ctx, fd, events) & (events | POLLHUP | POLLNVAL) != 0;
                let waited = if !ready(in_fd, POLLIN) {
                    bytes.wait(ctx, in_fd, || timeout_of(input, POLLIN))
                } else if !ready(out_fd, POLLOUT) {
                    room.wait(ctx, out_fd, || timeout_of(output, POLLOUT))
                } else if ctx.thread.interrupted() {
                    Err(Errno::ERESTARTSYS)
                } else {
                    std::thread::yield_now();
                    Ok(())
                };
                if let Err(w) = waited {
                    break Err(w);
                }
            }
            Err(e) if e == Errno::EPIPE => {
                raise_thread(ctx, SIGPIPE);
                break Err(e);
            }
            other => break other,
        }
    };
    if let Some(o) = oin {
        write_offset(ctx, off_in, o)?;
    }
    if let Some(o) = oout {
        write_offset(ctx, off_out, o)?;
    }
    answer.map(|n| n as u64)
}

/// A pipe into a socket that takes bytes and no pages (a netlink socket, a Unix socket with
/// `SO_PASSCRED` at either end, a UDP or ping socket): at most 64 KiB, as one send of the sentry.
/// What the socket did not take stays in the pipe.
#[allow(clippy::too_many_arguments)]
fn splice_into_send(
    ctx: &mut ThreadContext,
    input: &FileRef,
    off_in: u64,
    output: &FileRef,
    off_out: u64,
    len: usize,
    nonblock: bool,
    more: bool,
) -> SysResult<u64> {
    if !pipe_like(input.kind) {
        return Err(Errno::EINVAL);
    }
    if off_in != 0 {
        return Err(Errno::ESPIPE);
    }
    if off_out != 0 {
        return Err(Errno::EINVAL);
    }
    let Some(in_fd) = input.raw() else {
        return Err(Errno::EINVAL);
    };
    let took = splice_through_tee(ctx, in_fd, len.min(SPLICE_PIECE), nonblock, |ctx, bytes| {
        crate::net::calls::send_bytes(ctx, output, bytes, more).map(|n| n as usize)
    })?;
    Ok(took as u64)
}

/// Whether a sentry file takes an offset in a transfer: a pseudo file or a device.
fn takes_offset(file: &OpenFile) -> bool {
    matches!(file.kind, FileKind::Pseudo | FileKind::Device)
}

/// A pipe sink: a `splice`'s write of a terminal's or a sentry file's bytes into a pipe's real
/// descriptor. A full pipe takes nothing; a closed one answers `EPIPE`.
struct PipeSink {
    host: Arc<dyn crate::platform::Host>,
    fd: i32,
    room: usize,
}

impl Sink for PipeSink {
    fn room(&self) -> usize {
        self.room
    }

    fn take(&mut self, bytes: &[u8]) -> SysResult<usize> {
        let n = bytes.len().min(self.room);
        if n == 0 {
            return Ok(0);
        }
        match self.host.io_write(self.fd, &bytes[..n], None) {
            Ok(w) => {
                self.room -= w;
                Ok(w)
            }
            Err(e) if e == Errno::EAGAIN => Ok(0),
            Err(e) => Err(e),
        }
    }
}

/// The sentry's paths of `splice`: at most 64 KiB a call.
#[allow(clippy::too_many_arguments)]
fn sentry_splice(
    ctx: &mut ThreadContext,
    input: &FileRef,
    off_in: u64,
    output: &FileRef,
    off_out: u64,
    len: usize,
    nonblock: bool,
) -> SysResult<u64> {
    let in_pipe = pipe_like(input.kind) && input.real.is_some();
    let out_pipe = pipe_like(output.kind) && output.real.is_some();
    // An offset on a pipe side.
    if (in_pipe && off_in != 0) || (out_pipe && off_out != 0) {
        return Err(Errno::ESPIPE);
    }
    let oin = read_offset(ctx, off_in)?;
    let oout = read_offset(ctx, off_out)?;
    if !in_pipe && !out_pipe {
        return Err(Errno::EINVAL);
    }
    for (o, f) in [(oin, input), (oout, output)] {
        if let Some(v) = o
            && ((v as i64) < 0 || !takes_offset(f))
        {
            return Err(Errno::EINVAL);
        }
    }
    let len = len.min(SPLICE_PIECE);
    if in_pipe {
        // A pipe into a sentry file.
        if !takes_splice(output) || output.status() & O_APPEND != 0 {
            return Err(Errno::EINVAL);
        }
        let plain = matches!(
            sentry_kind(output),
            Some(SentryKind::Device(
                crate::io::Device::Null
                    | crate::io::Device::Zero
                    | crate::io::Device::Random
                    | crate::io::Device::Urandom
            ))
        );
        let Some(in_fd) = input.raw() else {
            return Err(Errno::EINVAL);
        };
        if plain {
            let mut buf = vec![0u8; len];
            let n = loop {
                match ctx.kernel.host().io_read(in_fd, &mut buf, None) {
                    Err(e) if e == Errno::EAGAIN && !nonblock => {
                        wait_fd(ctx, in_fd, POLLIN)?;
                    }
                    other => break other?,
                }
            };
            return Ok(n as u64);
        }
        let Some(o) = sentry_of(output).cloned() else {
            return Err(Errno::EINVAL);
        };
        let took = splice_through_tee(ctx, in_fd, len, nonblock, |ctx, bytes| {
            o.write(ctx, output, bytes, oout)
        })?;
        if took > 0
            && let Some(v) = oout
        {
            write_offset(ctx, off_out, v + took as u64)?;
        }
        return Ok(took as u64);
    }
    // A sentry file into a pipe.
    if !gives_splice(input) {
        return Err(Errno::EINVAL);
    }
    let Some(out_fd) = output.raw() else {
        return Err(Errno::EINVAL);
    };
    let Some(o) = sentry_of(input).cloned() else {
        return Err(Errno::EINVAL);
    };
    let host = Arc::clone(ctx.kernel.host());
    // A non-blocking splice into a full pipe answers `EAGAIN`; a blocking one waits for room.
    loop {
        let mut p = [PollEntry {
            fd: out_fd,
            events: POLLOUT,
            revents: 0,
        }];
        let _ = host.poll(&mut p, Some(0));
        if p[0].revents != 0 {
            break;
        }
        if nonblock {
            return Err(Errno::EAGAIN);
        }
        wait_fd(ctx, out_fd, POLLOUT)?;
    }
    let mut sink = PipeSink {
        host: Arc::clone(&host),
        fd: out_fd,
        room: len,
    };
    let answer = if input.kind == FileKind::Terminal {
        // The terminal gives the pipe its bytes while it stays locked, and keeps what the pipe
        // did not take.
        o.read(ctx, input, &mut sink, len, None)
    } else {
        let mut buf = Vec::new();
        let n = read_piece(ctx, input, oin, &mut buf, len)?;
        let w = sink.take(&buf[..n])?;
        if w < n && oin.is_none() {
            o.unread((n - w) as u64);
        }
        if let Some(v) = oin {
            write_offset(ctx, off_in, v + w as u64)?;
        }
        Ok(w)
    };
    match answer {
        Err(e) if e == Errno::EPIPE => {
            raise_thread(ctx, SIGPIPE);
            Err(e)
        }
        other => other.map(|n| n as u64),
    }
}

/// A copy through `tee`: the input pipe's bytes, at most `len`, are teed into a pipe of the call's
/// own and given to `put`, and only as many as it took are read from the input. A reader of the
/// input between the two takes bytes that went out already: the guest has no call that holds the
/// input over both.
fn splice_through_tee(
    ctx: &mut ThreadContext,
    in_fd: i32,
    len: usize,
    nonblock: bool,
    put: impl FnOnce(&mut ThreadContext, &[u8]) -> SysResult<usize>,
) -> SysResult<usize> {
    let host = Arc::clone(ctx.kernel.host());
    let (r, w) = host.io_pipe(false)?;
    let (r, w) = (
        crate::platform::HostFd::new(r, Arc::clone(&host)),
        crate::platform::HostFd::new(w, Arc::clone(&host)),
    );
    // 1. Tee into the call's own pipe.
    let teed = loop {
        match host.io_tee(in_fd, w.raw(), len, SPLICE_F_NONBLOCK) {
            Err(e) if e == Errno::EAGAIN && !nonblock => {
                wait_fd(ctx, in_fd, POLLIN)?;
            }
            other => break other?,
        }
    };
    if teed == 0 {
        return Ok(0);
    }
    // 2. Read the copy and give it to the output; an error keeps every byte in the input.
    let mut buf = vec![0u8; teed];
    let n = host.io_read(r.raw(), &mut buf, None)?;
    let took = put(ctx, &buf[..n])?;
    // 3. Read from the input as many bytes as the output took.
    let mut left = took.min(n);
    while left > 0 {
        match host.io_read(in_fd, &mut buf[..left], None) {
            Ok(0) | Err(_) => break,
            Ok(k) => left -= k,
        }
    }
    Ok(took)
}

fn sys_tee(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (in_fd, out_fd, len, flags) = (ctx.arg_i32(0), ctx.arg_i32(1), ctx.arg(2), ctx.arg(3));
    if flags & !SPLICE_FLAGS != 0 {
        return Err(Errno::EINVAL);
    }
    if len == 0 {
        return Ok(0);
    }
    let (input, output) = files(ctx, in_fd, out_fd)?;
    let (Some(i), Some(o)) = (input.raw(), output.raw()) else {
        return Err(Errno::EINVAL);
    };
    let nonblock =
        flags as u32 & SPLICE_F_NONBLOCK != 0 || nonblocking(&input) || nonblocking(&output);
    let host = Arc::clone(ctx.kernel.host());
    let len = len.min(MAX_RW_COUNT) as usize;
    loop {
        match host.io_tee(i, o, len, SPLICE_F_NONBLOCK) {
            Err(e) if e == Errno::EAGAIN && !nonblock => {
                let mut p = [PollEntry {
                    fd: i,
                    events: POLLIN,
                    revents: 0,
                }];
                let _ = host.poll(&mut p, Some(0));
                let (fd, ev) = if p[0].revents == 0 {
                    (i, POLLIN)
                } else {
                    (o, POLLOUT)
                };
                wait_fd(ctx, fd, ev)?;
            }
            Err(e) if e == Errno::EPIPE => {
                raise_thread(ctx, SIGPIPE);
                return Err(e);
            }
            other => return other.map(|n| n as u64),
        }
    }
}

fn sys_copy_file_range(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (in_fd, off_in, out_fd, off_out, len, flags) = (
        ctx.arg_i32(0),
        ctx.arg(1),
        ctx.arg_i32(2),
        ctx.arg(3),
        ctx.arg(4),
        ctx.arg_u32(5),
    );
    let input = lookup(ctx, in_fd)?;
    let output = lookup(ctx, out_fd)?;
    if input.is_path() || output.is_path() {
        return Err(Errno::EBADF);
    }
    let mut oin = read_offset(ctx, off_in)?;
    let mut oout = read_offset(ctx, off_out)?;
    if flags != 0 {
        return Err(Errno::EINVAL);
    }
    let (Some(i), Some(o)) = (input.raw(), output.raw()) else {
        return Err(Errno::EINVAL);
    };
    // A range past the largest offset, from either side, answers `EOVERFLOW` before the length
    // is cut, as the guest kernel counts it.
    let past = |at: Option<u64>| {
        let count = len as i64;
        count < 0 || (at.unwrap_or(0) as i64).checked_add(count).is_none()
    };
    if past(oin) || past(oout) {
        return Err(Errno::EOVERFLOW);
    }
    let mut len = len.min(MAX_RW_COUNT) as usize;
    let limit = ctx.process.fsize_limit();
    if limit != RLIM_INFINITY {
        if output.kind == FileKind::Directory || input.kind == FileKind::Directory {
            return Err(Errno::EISDIR);
        }
        if !real_regular(&input) || !real_regular(&output) {
            return Err(Errno::EINVAL);
        }
        if !input.readable() || !output.writable() || output.status() & O_APPEND != 0 {
            return Err(Errno::EBADF);
        }
        let host = ctx.kernel.host();
        let pos = match oout {
            Some(p) => p,
            None => host.io_lseek(o, 0, crate::io::rw::SEEK_CUR)?,
        };
        if pos >= limit {
            host.io_copy_file_range(i, oin.as_mut(), o, oout.as_mut(), 0)?;
            raise_thread(ctx, SIGXFSZ);
            return Err(Errno::EFBIG);
        }
        len = len.min((limit - pos) as usize);
    }
    let n = ctx
        .kernel
        .host()
        .io_copy_file_range(i, oin.as_mut(), o, oout.as_mut(), len)?;
    if n > 0 {
        if let Some(v) = oin {
            write_offset(ctx, off_in, v)?;
        }
        if let Some(v) = oout {
            write_offset(ctx, off_out, v)?;
        }
    }
    Ok(n as u64)
}

#[cfg(test)]
#[path = "splice.test.rs"]
mod tests;
