//! Linux AIO: `io_setup`, `io_destroy`, `io_submit`, `io_getevents`, `io_pgetevents` and
//! `io_cancel`.
//!
//! **A context** is a page address of the process's address map: one zeroed private read-only
//! page, which holds no ring, so a library falls back to `io_getevents`. The address map keeps its
//! contexts, so a fork's child has none, an exec drops the old image's, and the end of the address
//! space ends them; `mremap` moves a context with its page and refuses its growth (`EFAULT`). A
//! lookup needs the page mapped and readable (`EINVAL`). A context holds its capacity, a queue of
//! 32-byte events, its waiters and a dead mark; the capacities of every context together stay at
//! or below 65,536.
//!
//! **Each request runs inside `io_submit`**, as the positioned calls run it, so a blocking read
//! blocks the submitter, and its result is the event at once: nothing is ever in flight, and
//! `io_cancel` finds nothing to cancel.

use std::collections::{BTreeMap, VecDeque};
use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::context::ThreadContext;
use crate::fs::{FileKind, OpenFile};
use crate::io::file::{FileRef, has_read, has_write, lookup as lookup_fd, positioned};
use crate::io::poll::read_timespec;
use crate::io::rw::{Dir, RWF_DSYNC, RWF_HIPRI, RWF_SYNC, read_file, write_file};
use crate::io::sig::{restore_mask, swap_mask};
use crate::io::user::{self, MAX_RW_COUNT, Vectors, check_range, read_vectors};
use crate::ipc::{Waiters, wake};
use crate::lock::Lock;
use crate::mm::SpaceMap;
use crate::mm::calls::{MemLimits, place_mapping};
use crate::mm::record::{AddressMap, Mapping, PROT_READ};
use crate::platform::{Errno, Host, SysResult, monotonic_ns};
use crate::sys::{CallTable, nr};
use crate::wait::{Deadline, WaitEnd, Watch};

/// The capacities of every context together, at most (`fs.aio-max-nr`).
pub const AIO_MAX_NR: u64 = 65_536;
/// A capacity above this is no request at all (`EINVAL`).
pub const AIO_ASK_MAX: u64 = 4_194_304;
/// The size of one event.
pub const EVENT_SIZE: usize = 32;
/// The size of one request.
pub const IOCB_SIZE: usize = 64;
/// The request codes.
pub const IOCB_CMD_PREAD: u16 = 0;
pub const IOCB_CMD_PWRITE: u16 = 1;
pub const IOCB_CMD_FSYNC: u16 = 2;
pub const IOCB_CMD_FDSYNC: u16 = 3;
pub const IOCB_CMD_PREADV: u16 = 7;
pub const IOCB_CMD_PWRITEV: u16 = 8;
/// A request's flags: an eventfd to signal, and an I/O priority.
pub const IOCB_FLAG_RESFD: u32 = 1;
pub const IOCB_FLAG_IOPRIO: u32 = 2;
/// The size of the context's page.
const PAGE: u64 = 4096;
/// `CAP_SYS_ADMIN` and `CAP_SYS_NICE`, either of which a real-time I/O priority needs.
const CAP_SYS_ADMIN: u32 = 21;
const CAP_SYS_NICE: u32 = 23;

/// Registers the AIO calls.
pub(crate) fn register(table: &mut CallTable) {
    table.handle(nr::IO_SETUP, sys_io_setup);
    table.handle(nr::IO_DESTROY, sys_io_destroy);
    table.handle(nr::IO_SUBMIT, sys_io_submit);
    table.handle(nr::IO_GETEVENTS, sys_io_getevents);
    table.handle(nr::IO_PGETEVENTS, sys_io_pgetevents);
    table.handle(nr::IO_CANCEL, sys_io_cancel);
}

/// The sentry-wide sum of the contexts' capacities.
#[derive(Debug, Default)]
pub struct AioTotal(pub Arc<AtomicU64>);

/// One completed request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Event {
    pub data: u64,
    /// The request's address.
    pub obj: u64,
    pub res: i64,
}

impl Event {
    /// The 32 bytes of a `struct io_event`.
    pub fn bytes(&self) -> [u8; EVENT_SIZE] {
        let mut b = [0u8; EVENT_SIZE];
        b[..8].copy_from_slice(&self.data.to_ne_bytes());
        b[8..16].copy_from_slice(&self.obj.to_ne_bytes());
        b[16..24].copy_from_slice(&self.res.to_ne_bytes());
        b
    }
}

#[derive(Debug, Default)]
struct State {
    events: VecDeque<Event>,
    /// Requests that took a place and have no event yet.
    reserved: u64,
    waiters: Waiters,
    dead: bool,
}

/// An AIO context.
pub struct Context {
    pub capacity: u64,
    state: Lock<State>,
    total: Arc<AtomicU64>,
    host: Arc<dyn Host>,
    ended: AtomicBool,
}

impl fmt::Debug for Context {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Context")
            .field("capacity", &self.capacity)
            .finish_non_exhaustive()
    }
}

impl Context {
    /// The events waiting.
    pub fn queued(&self) -> usize {
        self.state.lock().events.len()
    }

    /// Takes a place for a request: a full context `EAGAIN`.
    fn reserve(&self) -> SysResult<()> {
        let mut s = self.state.lock();
        if s.events.len() as u64 + s.reserved >= self.capacity {
            return Err(Errno::EAGAIN);
        }
        s.reserved += 1;
        Ok(())
    }

    fn unreserve(&self) {
        let mut s = self.state.lock();
        s.reserved = s.reserved.saturating_sub(1);
    }

    /// Queues a request's event in its place and wakes the waiters.
    fn complete(&self, event: Event) {
        let woken = {
            let mut s = self.state.lock();
            s.reserved = s.reserved.saturating_sub(1);
            s.events.push_back(event);
            s.waiters.take()
        };
        wake(&*self.host, woken);
    }

    /// Takes at most `nr` events, oldest first.
    fn take(&self, nr: u64) -> Vec<Event> {
        let mut s = self.state.lock();
        let n = (nr.min(s.events.len() as u64)) as usize;
        s.events.drain(..n).collect()
    }

    /// Puts events back at the front, in their order.
    fn put_back(&self, events: Vec<Event>) {
        let mut s = self.state.lock();
        for e in events.into_iter().rev() {
            s.events.push_front(e);
        }
    }

    fn dead(&self) -> bool {
        self.state.lock().dead
    }

    /// The end: dead, the capacity given back once, the waiters woken.
    fn end(&self) {
        if self.ended.swap(true, Ordering::AcqRel) {
            return;
        }
        self.total.fetch_sub(self.capacity, Ordering::AcqRel);
        let woken = {
            let mut s = self.state.lock();
            s.dead = true;
            s.waiters.take()
        };
        wake(&*self.host, woken);
    }
}

/// A context as the address map holds it, under its page's address: its drop ends it.
#[derive(Debug)]
pub struct Entry(pub Arc<Context>);

impl Drop for Entry {
    fn drop(&mut self) {
        self.0.end();
    }
}

/// The contexts of an address map, by the address of each one's page.
pub type Contexts = BTreeMap<u64, Entry>;

/// Whether `mremap` of the range at `old` would grow a context's page: `EFAULT`.
pub fn refuses_growth(m: &AddressMap, old: u64, old_len: u64, new_len: u64) -> bool {
    new_len > old_len
        && m.aio
            .range(old..old.saturating_add(old_len.max(1)))
            .next()
            .is_some()
}

/// `mremap` moved `[old, old + len)` to `dest`: each context's page in it moves along.
pub fn moved(m: &mut AddressMap, old: u64, len: u64, dest: u64) {
    if m.aio.is_empty() || old == dest {
        return;
    }
    let keys: Vec<u64> = m
        .aio
        .range(old..old.saturating_add(len))
        .map(|(k, _)| *k)
        .collect();
    let mut entries = Vec::with_capacity(keys.len());
    for k in keys {
        if let Some(e) = m.aio.remove(&k) {
            entries.push((dest + (k - old), e));
        }
    }
    for (k, e) in entries {
        m.aio.insert(k, e);
    }
}

/// The context of `id`: its page must be mapped and readable (`EINVAL`).
fn context_of(ctx: &ThreadContext, id: u64) -> SysResult<Arc<Context>> {
    let map = ctx.process.mm.map.get();
    let m = map.lock();
    let entry = m.aio.get(&id).ok_or(Errno::EINVAL)?;
    match m.find(id) {
        Some(r) if r.prot & PROT_READ != 0 => Ok(Arc::clone(&entry.0)),
        _ => Err(Errno::EINVAL),
    }
}

/// `io_setup(nr, ctxp)`.
fn sys_io_setup(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (nr, ctxp) = (u64::from(ctx.arg_u32(0)), ctx.arg(1));
    if user::read_u64(ctx, ctxp)? != 0 || nr == 0 {
        return Err(Errno::EINVAL);
    }
    if nr > AIO_ASK_MAX {
        return Err(Errno::EINVAL);
    }
    if nr > AIO_MAX_NR {
        return Err(Errno::EAGAIN);
    }
    let total = Arc::clone(&ctx.kernel.io.aio.0);
    total
        .fetch_update(Ordering::AcqRel, Ordering::Acquire, |t| {
            (t + nr <= AIO_MAX_NR).then_some(t + nr)
        })
        .map_err(|_| Errno::EAGAIN)?;
    // From here the entry gives the capacity back at its drop, on any failure too.
    let entry = Entry(Arc::new(Context {
        capacity: nr,
        state: Lock::new(State::default()),
        total,
        host: Arc::clone(ctx.kernel.host()),
        ended: AtomicBool::new(false),
    }));
    let limits = MemLimits::of(ctx);
    let map_limit = ctx.kernel.mm.map_limit();
    let map = ctx.process.mm.map.get();
    let at = {
        let mut m = map.lock();
        if m.over_count(0, None, map_limit) || limits.as_passes(&m, 0, PAGE) {
            return Err(Errno::ENOMEM);
        }
        let at = place_mapping(&m, 0, PAGE, None, true).ok_or(Errno::ENOMEM)?;
        ctx.space.map(&SpaceMap {
            addr: at,
            len: PAGE,
            prot: PROT_READ,
            ..SpaceMap::default()
        })?;
        m.cut(at, at + PAGE);
        let mut record = Mapping::anon(at, at + PAGE, PROT_READ);
        record.locked = m.mcl_future;
        m.insert(record);
        m.aio.insert(at, entry);
        at
    };
    if user::write(ctx, ctxp, &at.to_ne_bytes()).is_err() {
        let gone = {
            let mut m = map.lock();
            let gone = m.aio.remove(&at);
            let _ = ctx.space.unmap(at, PAGE);
            m.cut(at, at + PAGE);
            gone
        };
        drop(gone);
        return Err(Errno::EFAULT);
    }
    Ok(0)
}

/// `io_destroy(id)`: unmaps the page, marks the context dead and wakes its waiters.
fn sys_io_destroy(ctx: &mut ThreadContext) -> SysResult<u64> {
    let id = ctx.arg(0);
    context_of(ctx, id)?;
    let map = ctx.process.mm.map.get();
    let gone = {
        let mut m = map.lock();
        let gone = m.aio.remove(&id).ok_or(Errno::EINVAL)?;
        let _ = ctx.space.unmap(id, PAGE);
        m.cut(id, id + PAGE);
        gone
    };
    drop(gone);
    Ok(0)
}

/// A request as the 64 bytes of a `struct iocb` hold it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Iocb {
    pub data: u64,
    pub rw_flags: u32,
    pub opcode: u16,
    pub reqprio: i16,
    pub fildes: u32,
    pub buf: u64,
    pub nbytes: u64,
    pub offset: i64,
    pub reserved2: u64,
    pub flags: u32,
    pub resfd: u32,
}

impl Iocb {
    pub fn parse(b: &[u8; IOCB_SIZE]) -> Iocb {
        let u64_at = |i: usize| {
            let mut x = [0u8; 8];
            x.copy_from_slice(&b[i..i + 8]);
            u64::from_ne_bytes(x)
        };
        let u32_at = |i: usize| u32::from_ne_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        Iocb {
            data: u64_at(0),
            rw_flags: u32_at(12),
            opcode: u16::from_ne_bytes([b[16], b[17]]),
            reqprio: i16::from_ne_bytes([b[18], b[19]]),
            fildes: u32_at(20),
            buf: u64_at(24),
            nbytes: u64_at(32),
            offset: u64_at(40) as i64,
            reserved2: u64_at(48),
            flags: u32_at(56),
            resfd: u32_at(60),
        }
    }
}

/// The check of an I/O priority, as `ioprio_set` makes it: the class is the top 3 bits of the
/// 16; the real-time class needs `CAP_SYS_ADMIN` or `CAP_SYS_NICE` (`EPERM`); the class none takes
/// no level; an unknown class `EINVAL`.
pub fn check_ioprio(ctx: &ThreadContext, prio: i16) -> SysResult<()> {
    let prio = i32::from(prio);
    let class = (prio >> 13) & 7;
    let level = prio & 7;
    match class {
        1 => {
            let creds = ctx.creds();
            if !creds.has(CAP_SYS_ADMIN) && !creds.has(CAP_SYS_NICE) {
                return Err(Errno::EPERM);
            }
            Ok(())
        }
        2 | 3 => Ok(()),
        0 if level == 0 => Ok(()),
        _ => Err(Errno::EINVAL),
    }
}

/// A result as an event holds it: a restart code is `-EINTR`.
fn result_of(r: SysResult<u64>) -> i64 {
    match r {
        Ok(n) => n as i64,
        Err(e)
            if e == Errno::ERESTARTSYS
                || e == Errno::ERESTARTNOINTR
                || e == Errno::ERESTARTNOHAND
                || e == Errno::ERESTART_RESTARTBLOCK =>
        {
            -i64::from(Errno::EINTR.0)
        }
        Err(e) => -i64::from(e.0),
    }
}

/// A read or a write request: the priority, the flags (`EOPNOTSUPP`), the access mode
/// (`EBADF`), a kind with no such operation (`EINVAL`), the buffers, a negative offset
/// (`EINVAL`); then the positioned call (the plain one on a file with no position). A failed
/// write-out of a `DSYNC` or `SYNC` write is the result.
fn rw(
    ctx: &mut ThreadContext,
    file: &FileRef,
    iocb: &Iocb,
    dir: Dir,
    vectored: bool,
) -> SysResult<i64> {
    if iocb.flags & IOCB_FLAG_IOPRIO != 0 {
        check_ioprio(ctx, iocb.reqprio)?;
    }
    if iocb.rw_flags & !(RWF_HIPRI | RWF_DSYNC | RWF_SYNC) != 0 {
        return Err(Errno::EOPNOTSUPP);
    }
    let (allowed, has) = match dir {
        Dir::Read => (file.readable(), has_read(file.kind)),
        Dir::Write => (file.writable(), has_write(file.kind)),
    };
    if !allowed {
        return Err(Errno::EBADF);
    }
    if !has || file.kind == FileKind::Directory {
        return Err(Errno::EINVAL);
    }
    let vectors = if vectored {
        read_vectors(ctx, iocb.buf, iocb.nbytes)?
    } else {
        let len = iocb.nbytes.min(MAX_RW_COUNT);
        check_range(iocb.buf, len)?;
        Vectors::one(iocb.buf, len)
    };
    if iocb.offset < 0 {
        return Err(Errno::EINVAL);
    }
    let at = positioned(file).then_some(iocb.offset as u64);
    let run = |ctx: &mut ThreadContext, at: Option<u64>| match dir {
        Dir::Read => read_file(ctx, file, &vectors, at),
        Dir::Write => write_file(ctx, file, &vectors, at),
    };
    let mut got = run(ctx, at);
    if got == Err(Errno::ESPIPE) && at.is_some() {
        got = run(ctx, None);
    }
    if dir == Dir::Write
        && matches!(got, Ok(n) if n > 0)
        && iocb.rw_flags & (RWF_DSYNC | RWF_SYNC) != 0
        && let (Some(fd), FileKind::Regular | FileKind::MemFd) = (file.raw(), file.kind)
        && let Err(e) = ctx
            .kernel
            .host()
            .io_fsync(fd, iocb.rw_flags & RWF_SYNC == 0)
    {
        got = Err(e);
    }
    Ok(result_of(got))
}

/// An `fsync` or `fdatasync` request: the buffer, offset, length and flags must be 0 (`EINVAL`);
/// a kind with no sync `EINVAL`.
fn sync(ctx: &ThreadContext, file: &OpenFile, iocb: &Iocb, data_only: bool) -> SysResult<i64> {
    if iocb.buf != 0 || iocb.offset != 0 || iocb.nbytes != 0 || iocb.rw_flags != 0 {
        return Err(Errno::EINVAL);
    }
    if let Some(raw) = file.raw() {
        if !matches!(
            file.kind,
            FileKind::Regular | FileKind::MemFd | FileKind::Directory | FileKind::Symlink
        ) {
            return Err(Errno::EINVAL);
        }
        return Ok(result_of(
            ctx.kernel.host().io_fsync(raw, data_only).map(|()| 0),
        ));
    }
    match crate::io::file::sentry_of(file) {
        Some(o) => Ok(result_of(o.fsync().map(|()| 0))),
        None => Err(Errno::EINVAL),
    }
}

/// A descriptor a request names: closed or `O_PATH` `EBADF`.
fn request_fd(ctx: &mut ThreadContext, fd: u32) -> SysResult<FileRef> {
    let file = lookup_fd(ctx, fd as i32)?;
    if file.is_path() {
        return Err(Errno::EBADF);
    }
    Ok(file)
}

/// One request after its place is taken: the descriptor (`EBADF`), the eventfd to signal
/// (`EBADF`, a non-eventfd `EINVAL`), the key written 0 (`EFAULT`), the code; then it runs.
fn run_one(ctx: &mut ThreadContext, addr: u64, iocb: &Iocb) -> SysResult<(Event, Option<FileRef>)> {
    let file = request_fd(ctx, iocb.fildes)?;
    let resfd = if iocb.flags & IOCB_FLAG_RESFD != 0 {
        let f = request_fd(ctx, iocb.resfd)?;
        if f.kind != FileKind::EventFd || f.raw().is_none() {
            return Err(Errno::EINVAL);
        }
        Some(f)
    } else {
        None
    };
    user::write(ctx, addr + 8, &0u32.to_ne_bytes())?;
    let res = match iocb.opcode {
        IOCB_CMD_PREAD => rw(ctx, &file, iocb, Dir::Read, false)?,
        IOCB_CMD_PWRITE => rw(ctx, &file, iocb, Dir::Write, false)?,
        IOCB_CMD_PREADV => rw(ctx, &file, iocb, Dir::Read, true)?,
        IOCB_CMD_PWRITEV => rw(ctx, &file, iocb, Dir::Write, true)?,
        IOCB_CMD_FSYNC => sync(ctx, &file, iocb, false)?,
        IOCB_CMD_FDSYNC => sync(ctx, &file, iocb, true)?,
        _ => return Err(Errno::EINVAL),
    };
    Ok((
        Event {
            data: iocb.data,
            obj: addr,
            res,
        },
        resfd,
    ))
}

/// One request: the reserved field (`EINVAL`) and a negative size (`EINVAL`), a place in the
/// context (`EAGAIN`), then the request; its event is queued, and its eventfd gets 1.
fn submit_one(ctx: &mut ThreadContext, c: &Context, addr: u64, iocb: &Iocb) -> SysResult<()> {
    if iocb.reserved2 != 0 || (iocb.nbytes as i64) < 0 {
        return Err(Errno::EINVAL);
    }
    c.reserve()?;
    match run_one(ctx, addr, iocb) {
        Ok((event, resfd)) => {
            c.complete(event);
            if let Some(fd) = resfd.as_ref().and_then(|f| f.raw()) {
                let _ = ctx.kernel.host().io_write(fd, &1u64.to_ne_bytes(), None);
            }
            Ok(())
        }
        Err(e) => {
            c.unreserve();
            Err(e)
        }
    }
}

/// `io_submit(id, nr, list)`: a negative count `EINVAL`; the context (`EINVAL`); the count cut
/// to the capacity; each request in order. The first failure answers its errno, a later one the
/// count done.
fn sys_io_submit(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (id, nr, list) = (ctx.arg(0), ctx.arg(1) as i64, ctx.arg(2));
    if nr < 0 {
        return Err(Errno::EINVAL);
    }
    let c = context_of(ctx, id)?;
    let nr = (nr as u64).min(c.capacity);
    let mut done = 0u64;
    let mut first = None;
    while done < nr {
        // A request runs at once: a fatal signal ends the list between two of them.
        if done > 0 && crate::io::rw::fatal_pending(ctx) {
            break;
        }
        let at = list.wrapping_add(done.wrapping_mul(8));
        let one = user::read_u64(ctx, at).and_then(|addr| {
            let mut b = [0u8; IOCB_SIZE];
            user::read(ctx, addr, &mut b)?;
            submit_one(ctx, &c, addr, &Iocb::parse(&b))
        });
        if let Err(e) = one {
            first = Some(e);
            break;
        }
        done += 1;
    }
    match first {
        Some(e) if done == 0 => Err(e),
        _ => Ok(done),
    }
}

/// How long a wait for events lasts.
#[derive(Clone, Copy, Debug)]
enum Wait {
    Forever,
    /// One look.
    None,
    Until(Deadline),
}

/// The checks of `io_getevents`: the counts (`EINVAL`), the context (`EINVAL`), the timeout
/// (`EFAULT`, `EINVAL`).
fn event_args(ctx: &ThreadContext) -> SysResult<(Arc<Context>, u64, u64, u64, Wait)> {
    let (id, min_nr, nr, events, timeout) = (
        ctx.arg(0),
        ctx.arg(1) as i64,
        ctx.arg(2) as i64,
        ctx.arg(3),
        ctx.arg(4),
    );
    if min_nr > nr || min_nr < 0 || nr < 0 {
        return Err(Errno::EINVAL);
    }
    let c = context_of(ctx, id)?;
    let wait = if timeout == 0 {
        Wait::Forever
    } else {
        match read_timespec(ctx, timeout)? {
            0 => Wait::None,
            ns => Wait::Until(Deadline {
                at_ns: monotonic_ns(&**ctx.kernel.host()).saturating_add(ns),
                slack: true,
            }),
        }
    };
    Ok((c, min_nr as u64, nr as u64, events, wait))
}

/// Waits for `min_nr` events, the context's end, the deadline or an interruption, then takes at
/// most `nr` and writes them; a fault puts them back (`EFAULT`). Some taken: their count; none:
/// `interrupted` when interrupted, `EINVAL` for a dead context, else 0.
fn get_events(
    ctx: &mut ThreadContext,
    c: &Context,
    min_nr: u64,
    nr: u64,
    events: u64,
    wait: Wait,
    interrupted: Errno,
) -> SysResult<u64> {
    let mut was_interrupted = false;
    let deadline = match wait {
        Wait::Forever => Some(None),
        Wait::Until(d) => Some(Some(d)),
        Wait::None => None,
    };
    if let (Some(deadline), true) = (deadline, min_nr > 0) {
        let host = Arc::clone(ctx.kernel.host());
        let thread = Arc::clone(&ctx.thread);
        let got = ctx.thread.block_until(&host, deadline, Watch::Park, |_| {
            let mut s = c.state.lock();
            if s.events.len() as u64 >= min_nr || s.dead {
                return Some(());
            }
            s.waiters.add(&thread);
            None
        });
        c.state.lock().waiters.remove(&ctx.thread);
        match got {
            Ok(()) | Err(WaitEnd::Timeout) => {}
            Err(WaitEnd::Interrupted) => was_interrupted = true,
            Err(WaitEnd::Error(e)) => return Err(e),
        }
    }
    let taken = c.take(nr);
    if taken.is_empty() {
        if was_interrupted {
            return Err(interrupted);
        }
        if c.dead() {
            return Err(Errno::EINVAL);
        }
        return Ok(0);
    }
    let mut out = Vec::with_capacity(taken.len() * EVENT_SIZE);
    for e in &taken {
        out.extend_from_slice(&e.bytes());
    }
    if user::write(ctx, events, &out).is_err() {
        c.put_back(taken);
        return Err(Errno::EFAULT);
    }
    Ok(taken.len() as u64)
}

/// `io_getevents(id, min_nr, nr, events, timeout)`: an interruption with no event `EINTR`.
fn sys_io_getevents(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (c, min_nr, nr, events, wait) = event_args(ctx)?;
    get_events(ctx, &c, min_nr, nr, events, wait, Errno::EINTR)
}

/// `io_pgetevents(id, min_nr, nr, events, timeout, usig)`: the signal argument is read first
/// (the set pointer, then the size 8 bytes past it: `EFAULT`); then the checks of
/// `io_getevents`; then the mask (a null set swaps none; a size other than 8 `EINVAL`; the set
/// read, `EFAULT`), swapped in for the wait. An interruption with no event `ERESTARTNOHAND`.
fn sys_io_pgetevents(ctx: &mut ThreadContext) -> SysResult<u64> {
    let usig = ctx.arg(5);
    let sig = if usig == 0 {
        None
    } else {
        let size_at = usig.checked_add(8).ok_or(Errno::EFAULT)?;
        let set = user::read_u64(ctx, usig)?;
        let size = user::read_u64(ctx, size_at)?;
        Some((set, size))
    };
    let (c, min_nr, nr, events, wait) = event_args(ctx)?;
    let mask = match sig {
        Some((set, size)) if set != 0 => {
            if size != 8 {
                return Err(Errno::EINVAL);
            }
            Some(user::read_u64(ctx, set)?)
        }
        _ => None,
    };
    let masked = mask.map(|m| swap_mask(ctx, m)).is_some();
    let answer = get_events(ctx, &c, min_nr, nr, events, wait, Errno::ERESTARTNOHAND);
    if masked {
        restore_mask(ctx, &answer);
    }
    answer
}

/// `io_cancel(id, iocb, result)`: the request's key first (`EFAULT`, also where the address
/// wraps; a key other than 0 `EINVAL`), then the context (`EINVAL`); nothing is in flight, so
/// every call that passes them answers `EINVAL`.
fn sys_io_cancel(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (id, iocb) = (ctx.arg(0), ctx.arg(1));
    let key_at = iocb.checked_add(8).ok_or(Errno::EFAULT)?;
    if user::read_u32(ctx, key_at)? != 0 {
        return Err(Errno::EINVAL);
    }
    context_of(ctx, id)?;
    Err(Errno::EINVAL)
}

#[cfg(test)]
#[path = "aio.test.rs"]
mod tests;
