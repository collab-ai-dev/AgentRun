//! Signalfds: `signalfd`, `signalfd4`, the read of one record, and the eventfd mirror that a
//! wait polls.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Weak};

use super::info::MARK_TIMER;
use super::{SIGINFO_SIZE, UNBLOCKABLE, read_u64};
use crate::context::ThreadContext;
use crate::fs::{FileKind, OpenFile};
use crate::io::file::{
    O_CLOEXEC, O_NONBLOCK, O_RDWR, PollSource, SentryFile, SentryKind, Sink, install, lookup,
    nonblocking, object_arc, sentry_file,
};
use crate::platform::{Errno, Host, HostFd, SysResult};
use crate::task::{Process, Thread};
use crate::wait::{WaitEnd, Watch};

/// `SFD_CLOEXEC` and `SFD_NONBLOCK`.
pub const SFD_CLOEXEC: u32 = O_CLOEXEC;
pub const SFD_NONBLOCK: u32 = O_NONBLOCK;

/// A signalfd: its mask, its eventfd mirror, and the process that made it.
#[derive(Debug)]
pub struct SignalFd {
    mask: AtomicU64,
    mirror: HostFd,
    owner: Weak<Process>,
}

impl SignalFd {
    pub fn mask(&self) -> u64 {
        self.mask.load(Ordering::SeqCst)
    }

    /// Sets the mirror: a signal of the mask waits.
    fn set(&self, host: &dyn Host) {
        let _ = host.write(self.mirror.raw(), &1u64.to_ne_bytes());
    }

    /// Drains the mirror.
    fn drain(&self, host: &dyn Host) {
        let mut b = [0u8; 8];
        let _ = host.read(self.mirror.raw(), &mut b);
    }

    /// After a take, and before an `EAGAIN`, a reader of the process that made the signalfd
    /// settles the mirror: drain it when nothing of the mask waits for the process or any of its
    /// threads, look again, and set it back when a send crossed the drain.
    fn settle(&self, ctx: &ThreadContext) {
        let Some(owner) = self.owner.upgrade() else {
            return;
        };
        if !Arc::ptr_eq(&owner, &ctx.process) {
            return;
        }
        let host = ctx.kernel.host();
        if waits(&owner, self.mask()) {
            return;
        }
        self.drain(&**host);
        if waits(&owner, self.mask()) {
            self.set(&**host);
        }
    }
}

impl SignalFd {
    /// Whether the mirror's readiness is stale: nothing of the mask waits for the process that
    /// made the signalfd or any of its threads. A stale mirror is drained (and set again when a
    /// send crossed the drain), so a wait does not report it.
    pub fn stale(&self, host: &dyn Host) -> bool {
        let Some(owner) = self.owner.upgrade() else {
            return false;
        };
        if waits(&owner, self.mask()) {
            return false;
        }
        self.drain(host);
        if waits(&owner, self.mask()) {
            self.set(host);
            return false;
        }
        true
    }
}

/// Whether a signal of `mask` waits for the process or any of its threads.
fn waits(process: &Process, mask: u64) -> bool {
    process.signals.pending.set() & mask != 0
        || process
            .threads()
            .iter()
            .any(|t| t.signals.pending.set() & mask != 0)
}

fn waits_for(thread: &Thread, process: &Process, mask: u64) -> bool {
    (thread.signals.pending.set() | process.signals.pending.set()) & mask != 0
}

impl SentryFile for SignalFd {
    fn kind(&self) -> SentryKind {
        SentryKind::Other
    }

    /// One record: the caller's queue, then the process's.
    fn read(
        &self,
        ctx: &mut ThreadContext,
        file: &OpenFile,
        sink: &mut dyn Sink,
        count: usize,
        _offset: Option<u64>,
    ) -> SysResult<usize> {
        if count < SIGINFO_SIZE {
            return Err(Errno::EINVAL);
        }
        let mask = self.mask();
        let thread = Arc::clone(&ctx.thread);
        let process = Arc::clone(&ctx.process);
        loop {
            let taken = thread
                .signals
                .pending
                .take(!mask)
                .or_else(|| process.signals.pending.take(!mask));
            if let Some(mut info) = taken {
                if info.has(MARK_TIMER) {
                    crate::time::timer_taken(ctx, &mut info);
                }
                self.settle(ctx);
                let record = info.signalfd_record();
                return sink.take(&record);
            }
            self.settle(ctx);
            if nonblocking(file) {
                return Err(Errno::EAGAIN);
            }
            let host = Arc::clone(ctx.kernel.host());
            let mask = self.mask();
            // A signal of the mask sent while the reader waits wakes it, as a wait for that
            // signal, even where the thread blocks it.
            thread.signals.waitmask.store(mask, Ordering::SeqCst);
            let waited = thread.block_until(&host, None, Watch::Park, |_| {
                waits_for(&thread, &process, mask).then_some(())
            });
            thread.signals.waitmask.store(0, Ordering::SeqCst);
            match waited {
                Ok(()) => {}
                Err(WaitEnd::Interrupted) => return Err(Errno::ERESTARTSYS),
                Err(WaitEnd::Timeout) => return Err(Errno::EAGAIN),
                Err(WaitEnd::Error(e)) => return Err(e),
            }
        }
    }

    fn poll_source(&self) -> PollSource {
        PollSource::Fd(self.mirror.raw())
    }
}

/// Writes 1 to the mirror of every signalfd of `process` whose mask holds `signo`.
pub(crate) fn notify(process: &Process, host: &dyn Host, signo: u32) {
    let b = crate::task::pending::bit(signo);
    let fds: Vec<Arc<SignalFd>> = {
        let mut l = process.signals.signalfds.lock();
        if l.is_empty() {
            return;
        }
        l.retain(|w| w.strong_count() > 0);
        l.iter().filter_map(Weak::upgrade).collect()
    };
    for f in fds {
        if f.mask() & b != 0 {
            f.set(host);
        }
    }
}

/// `signalfd(fd, mask, size)`.
pub(crate) fn signalfd(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (fd, mask, size) = (ctx.arg_i32(0), ctx.arg(1), ctx.arg(2));
    make(ctx, fd, mask, size, 0)
}

/// `signalfd4(fd, mask, size, flags)`.
pub(crate) fn signalfd4(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (fd, mask, size, flags) = (ctx.arg_i32(0), ctx.arg(1), ctx.arg(2), ctx.arg_u32(3));
    make(ctx, fd, mask, size, flags)
}

fn make(ctx: &mut ThreadContext, fd: i32, mask: u64, size: u64, flags: u32) -> SysResult<u64> {
    if size != 8 || flags & !(SFD_CLOEXEC | SFD_NONBLOCK) != 0 {
        return Err(Errno::EINVAL);
    }
    let mask = read_u64(ctx, mask)? & !UNBLOCKABLE;
    let host = Arc::clone(ctx.kernel.host());
    if fd != -1 {
        let file = lookup(ctx, fd)?;
        let sfd = object_arc::<SignalFd>(&file).ok_or(Errno::EINVAL)?;
        sfd.mask.store(mask, Ordering::SeqCst);
        if waits_for(&ctx.thread, &ctx.process, mask) || waits(&ctx.process, mask) {
            sfd.set(&*host);
        }
        return Ok(fd as u32 as u64);
    }
    let pending = waits_for(&ctx.thread, &ctx.process, mask) || waits(&ctx.process, mask);
    let raw = host.eventfd(u32::from(pending), false)?;
    let sfd = Arc::new(SignalFd {
        mask: AtomicU64::new(mask),
        mirror: HostFd::new(raw, Arc::clone(&host)),
        owner: Arc::downgrade(&ctx.process),
    });
    {
        // A full list first drops the signalfds that went, so a process that no signal reaches
        // holds about twice its live signalfds at most.
        let mut list = ctx.process.signals.signalfds.lock();
        if list.len() >= 16 && list.len() == list.capacity() {
            list.retain(|w| w.strong_count() > 0);
        }
        list.push(Arc::downgrade(&sfd));
    }
    let status = O_RDWR | (flags & SFD_NONBLOCK);
    let file = sentry_file(FileKind::SignalFd, status, sfd, None);
    let n = install(ctx, &file, flags & SFD_CLOEXEC != 0)?;
    Ok(n as u32 as u64)
}
