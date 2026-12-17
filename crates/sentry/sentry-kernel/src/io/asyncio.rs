//! `O_ASYNC`: the kinds of the files a call names, the files that have the flag, and the look
//! after a call that moves I/O.
//!
//! The guest kernel queues the signal of a file's I/O inside the call that moved the data, so a
//! call of the sentry that moves I/O takes the waiting events before it returns. The kinds bound
//! that work: a call whose files share no kind with the armed files, where neither side holds
//! "every", queues none of their signals, so it makes no look and keeps its carried call. While no
//! file has the flag a call pays one load.
//!
//! Only a file with a real descriptor arms; a sentry file (a terminal, a pseudo file) keeps the
//! flag and sends nothing. The watcher that takes the events is the signals subsystem's; this
//! module keeps the armed files and the published kinds it reads.

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Weak};

use crate::context::ThreadContext;
use crate::fs::{FileKind, OpenFile};
use crate::io::file::{FileRef, O_ASYNC};
use crate::kernel::Kernel;
use crate::lock::Lock;
use crate::map::{FastMap, fast_map};
use crate::platform::{Host, POLLERR, POLLHUP, POLLIN, POLLOUT, POLLPRI, SysResult};
use crate::signals::{
    AsyncEvent, SI_SIGIO, SIGBUS, SIGCHLD, SIGFPE, SIGILL, SIGIO, SIGSEGV, SIGSYS, SIGTRAP, SigInfo,
};
use crate::sys::nr;

/// Every file kind.
pub const ALL_KINDS: u8 = u8::MAX;
/// A Unix socket.
pub const KIND_UNIX: u8 = 0x01;
/// A socket of `AF_INET` or `AF_INET6`.
pub const KIND_INET: u8 = 0x02;
/// A pipe or a FIFO.
pub const KIND_PIPE: u8 = 0x04;
/// An inotify instance, a socket of another family (or of one the I/O calls do not know), a
/// terminal, a number the table does not hold.
pub const KIND_EVERY: u8 = 0x80;

/// The sentry-wide state of `O_ASYNC`.
#[derive(Debug)]
pub struct AsyncState {
    /// Whether any file is armed; published after `kinds`.
    armed: AtomicBool,
    /// The union of the armed files' kinds.
    kinds: AtomicU8,
    /// Ended open files that had the flag: a change makes the next look drop dead entries.
    ended: AtomicU64,
    /// The count `ended` had at the last drop.
    seen_ended: AtomicU64,
    /// The armed files by real descriptor, held weakly, with their kinds and the tenant's
    /// number that set the flag.
    files: Lock<FastMap<i32, Armed>>,
}

/// One armed file.
#[derive(Debug)]
struct Armed {
    file: Weak<OpenFile>,
    kinds: u8,
    number: i32,
}

impl AsyncState {
    /// Whether any file has the flag.
    pub fn armed(&self) -> bool {
        self.armed.load(Ordering::Acquire)
    }

    /// The union of the armed files' kinds.
    pub fn kinds(&self) -> u8 {
        self.kinds.load(Ordering::Acquire)
    }

    /// Recomputes and publishes the union, then the flag.
    fn publish(&self, files: &FastMap<i32, Armed>) {
        let kinds = files.values().fold(0u8, |k, a| k | a.kinds);
        self.kinds.store(kinds, Ordering::Release);
        self.armed.store(!files.is_empty(), Ordering::Release);
    }

    /// Records or drops a real descriptor's file in the map alone, with no arm of the guest's
    /// descriptor. A sentry file arms nothing. Dead entries go at an arm.
    #[track_caller]
    pub fn arm(&self, file: &FileRef, on: bool) {
        let _ = self.arm_with(None, file, 0, on);
    }

    /// Arms or disarms a real descriptor's file (the `O_ASYNC` change of `F_SETFL` or
    /// `FIOASYNC`) under the map's lock: the guest's descriptor first (its refusal changes
    /// nothing), then the entry with its kinds and the tenant's `number`, then the published
    /// kinds and flag. A sentry file arms nothing.
    #[track_caller]
    pub fn arm_with(
        &self,
        host: Option<&dyn Host>,
        file: &FileRef,
        number: i32,
        on: bool,
    ) -> SysResult<()> {
        let Some(fd) = file.raw() else {
            return Ok(());
        };
        let kinds = kinds_of_file(file);
        let mut files = self.files.lock();
        if let Some(h) = host {
            h.async_arm(fd, on)?;
        }
        if on {
            files.retain(|_, a| a.file.strong_count() > 0);
            files.insert(
                fd,
                Armed {
                    file: Arc::downgrade(file),
                    kinds,
                    number,
                },
            );
        } else {
            files.remove(&fd);
        }
        self.publish(&files);
        Ok(())
    }

    /// The armed files an event names: the one of its real descriptor, or every one for an
    /// overflow; each with its tenant's number.
    #[track_caller]
    fn targets(&self, event: &AsyncEvent) -> Vec<(Arc<OpenFile>, i32)> {
        let files = self.files.lock();
        match *event {
            AsyncEvent::Io { fd, .. } => files
                .get(&fd)
                .and_then(|a| a.file.upgrade().map(|f| (f, a.number)))
                .into_iter()
                .collect(),
            AsyncEvent::Overflow => files
                .values()
                .filter_map(|a| a.file.upgrade().map(|f| (f, a.number)))
                .collect(),
            AsyncEvent::Timer { .. } => Vec::new(),
        }
    }

    /// An armed open file ended.
    pub fn file_ended(&self) {
        self.ended.fetch_add(1, Ordering::AcqRel);
    }

    /// Drops dead entries when an armed file ended since the last drop; answers whether any
    /// armed file is left.
    #[track_caller]
    fn sweep(&self) -> bool {
        let ended = self.ended.load(Ordering::Acquire);
        if ended == self.seen_ended.load(Ordering::Acquire) {
            return self.armed();
        }
        self.seen_ended.store(ended, Ordering::Release);
        let mut files = self.files.lock();
        files.retain(|_, a| a.file.strong_count() > 0);
        self.publish(&files);
        !files.is_empty()
    }
}

impl Default for AsyncState {
    fn default() -> AsyncState {
        AsyncState {
            armed: AtomicBool::new(false),
            kinds: AtomicU8::new(0),
            ended: AtomicU64::new(0),
            seen_ended: AtomicU64::new(0),
            files: Lock::with_class(fast_map(), "io::asyncio files"),
        }
    }
}

/// The kinds of a file. A socket's family is the network subsystem's: until it tells, a socket
/// is of every kind.
pub fn kinds_of(kind: FileKind) -> u8 {
    match kind {
        FileKind::Pipe | FileKind::Fifo => KIND_PIPE,
        FileKind::Inotify | FileKind::Socket | FileKind::Terminal => KIND_EVERY,
        _ => 0,
    }
}

/// The kinds of an open file: a socket by its family (Unix, Internet, else every kind).
pub fn kinds_of_file(file: &OpenFile) -> u8 {
    if file.kind != FileKind::Socket {
        return kinds_of(file.kind);
    }
    let family = crate::net::tokens::socket_of(file).map(|s| s.kind.family);
    match family {
        Some(crate::net::consts::AF_UNIX) => KIND_UNIX,
        Some(crate::net::consts::AF_INET | crate::net::consts::AF_INET6) => KIND_INET,
        _ => KIND_EVERY,
    }
}

/// The arm of `O_ASYNC` by a call of the tenant: an arm starts the watcher first; the file
/// records the number that set the flag.
pub fn arm(ctx: &ThreadContext, number: i32, file: &FileRef, on: bool) -> SysResult<()> {
    if file.raw().is_none() {
        return Ok(());
    }
    let kernel = &ctx.kernel;
    if on {
        kernel.signals.watcher.ensure(kernel)?;
    }
    kernel
        .io
        .asyncio
        .arm_with(Some(&**kernel.host()), file, number, on)
}

/// The dispatch of the watcher's I/O events: each named file that still has the flag and an
/// owner sends its signal to the owner.
pub fn io_event(kernel: &Arc<Kernel>, event: &AsyncEvent) {
    let band = match *event {
        AsyncEvent::Io { band, .. } => Some(band),
        _ => None,
    };
    for (file, number) in kernel.io.asyncio.targets(event) {
        signal_owner(kernel, &file, number, band);
    }
}

/// `POLL_IN` and its kin: the code of an I/O event by its band.
fn poll_code(band: i64) -> i32 {
    let b = band as i16;
    if b & POLLIN != 0 {
        1
    } else if b & POLLOUT != 0 {
        2
    } else if b & POLLERR != 0 {
        4
    } else if b & POLLPRI != 0 {
        5
    } else if b & POLLHUP != 0 {
        6
    } else {
        3
    }
}

/// The signal of one file's event to its owner (a thread, a process, or each member of a
/// group): with no `F_SETSIG` signal, or for an overflow, `SIGIO` with `SI_KERNEL`; else that
/// signal with `SI_SIGIO` for the signals whose codes mean other things, or the event's code,
/// band and number. Each send needs the setter's effective uid 0, or its effective or real uid
/// equal to the target's saved or real uid.
fn signal_owner(kernel: &Arc<Kernel>, file: &OpenFile, number: i32, band: Option<i64>) {
    if file.status() & O_ASYNC == 0 {
        return;
    }
    let owner = kernel.io.owners.get_by_addr(file);
    if owner.id == 0 {
        return;
    }
    let info = match (band, owner.signal) {
        (None, _) | (_, 0) => SigInfo::kernel(SIGIO),
        (Some(band), signo) => {
            let code = if matches!(
                signo,
                SIGILL | SIGFPE | SIGSEGV | SIGBUS | SIGTRAP | SIGCHLD | SIGSYS
            ) {
                SI_SIGIO
            } else {
                poll_code(band)
            };
            SigInfo {
                signo,
                code,
                band,
                fd: number,
                ..SigInfo::default()
            }
        }
    };
    let allowed = |c: &crate::task::Credentials| {
        owner.euid == 0
            || owner.euid == c.suid
            || owner.euid == c.ruid
            || owner.ruid == c.suid
            || owner.ruid == c.ruid
    };
    let (thread, processes) = {
        let table = kernel.table.lock();
        match owner.kind {
            0 => (table.thread(owner.id).cloned(), Vec::new()),
            1 => (None, table.process(owner.id).cloned().into_iter().collect()),
            _ => (None, table.processes().cloned().collect::<Vec<_>>()),
        }
    };
    if let Some(t) = thread
        && let Some(p) = t.process()
        && allowed(&t.creds.get())
    {
        let _ = crate::signals::send_thread(kernel, &p, &t, info, false);
    }
    for p in processes {
        let member = owner.kind == 1 || p.state.lock().pgid == owner.id;
        if member && allowed(&p.credentials()) {
            let _ = crate::signals::send_process(kernel, &p, info, false);
        }
    }
}

/// The look of a call whose kinds may signal the armed files: with no lock, a poll of the
/// watcher's events with no wait; an event waits: a round takes them. None: a round in progress
/// (an odd count) is waited for, so every event this call's I/O queued was sent.
fn look(kernel: &Arc<Kernel>) {
    let watcher = &kernel.signals.watcher;
    if !watcher.started() {
        return;
    }
    if matches!(kernel.host().async_poll(Some(0)), Ok(true)) {
        watcher.take_round(kernel);
    } else if watcher.round() % 2 == 1 {
        watcher.wait_round();
    }
}

/// Two kind sets may signal each other when either holds "every" or they share a bit.
pub const fn may_signal(a: u8, b: u8) -> bool {
    a & KIND_EVERY != 0 || b & KIND_EVERY != 0 || a & b != 0
}

/// The argument positions of the files a call that moves I/O names; `None` for a call that moves
/// none, and every kind for `close_range`.
fn files_of(call: u64) -> Option<&'static [usize]> {
    let call = u32::try_from(call).ok()?;
    Some(match call {
        nr::CLOSE => &[0],
        nr::DUP2 | nr::DUP3 => &[1],
        nr::CLOSE_RANGE => &[],
        nr::SENDFILE | nr::TEE => &[0, 1],
        nr::SPLICE | nr::COPY_FILE_RANGE => &[0, 2],
        nr::READ
        | nr::WRITE
        | nr::READV
        | nr::WRITEV
        | nr::PREAD64
        | nr::PWRITE64
        | nr::PREADV
        | nr::PWRITEV
        | nr::PREADV2
        | nr::PWRITEV2
        | nr::SENDTO
        | nr::RECVFROM
        | nr::SENDMSG
        | nr::RECVMSG
        | nr::SENDMMSG
        | nr::RECVMMSG
        | nr::SHUTDOWN
        | nr::CONNECT
        | nr::ACCEPT
        | nr::ACCEPT4 => &[0],
        _ => return None,
    })
}

/// The kinds of the files of call `nr`, recorded before its dispatch: every kind while no file
/// has `O_ASYNC` (the flag may come during the call); 0 for a call that moves no I/O; else the
/// kinds of the files the call names as it starts.
#[inline]
pub fn file_kinds(ctx: &ThreadContext, nr: u64) -> u8 {
    if !ctx.kernel.io.asyncio.armed() {
        return ALL_KINDS;
    }
    armed_file_kinds(ctx, nr)
}

#[inline(never)]
fn armed_file_kinds(ctx: &ThreadContext, nr: u64) -> u8 {
    let Some(args) = files_of(nr) else {
        return 0;
    };
    if args.is_empty() {
        return ALL_KINDS;
    }
    let table = ctx.thread.fs.files.get();
    args.iter().fold(0u8, |k, &i| {
        k | match table.get(ctx.arg_i32(i)) {
            Some(f) => kinds_of_file(&f),
            None => KIND_EVERY,
        }
    })
}

/// The finish's look after a call: while a file has `O_ASYNC` and the call moves I/O, drop the
/// dead entries when a flagged file ended; then, when the call's kinds may signal the armed
/// files' kinds, the signals subsystem's watcher takes the waiting events. Then the queued
/// terminal hang-ups go out, holding no lock.
#[inline]
pub fn after_call(ctx: &mut ThreadContext, nr: u64, _result: &SysResult<u64>) {
    if ctx.kernel.io.asyncio.armed() {
        armed_after_call(ctx, nr);
    }
    crate::pseudo::deliver_hangups(&ctx.kernel);
}

#[inline(never)]
fn armed_after_call(ctx: &ThreadContext, nr: u64) {
    let state = &ctx.kernel.io.asyncio;
    if files_of(nr).is_some() && state.sweep() && may_signal(ctx.file_kinds, state.kinds()) {
        look(&ctx.kernel);
    }
}

/// Whether a file with `O_ASYNC` exists that the I/O of a regular file can make signal: an armed
/// file of every kind (an inotify instance, a socket of another family). The file answers are
/// then taken back.
pub fn async_signals_regular_io(kernel: &Kernel) -> bool {
    let state = &kernel.io.asyncio;
    state.armed() && state.kinds() & KIND_EVERY != 0
}

#[cfg(test)]
#[path = "asyncio.test.rs"]
mod tests;
