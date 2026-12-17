//! Pidfds: `pidfd_open`, `pidfd_getfd`, a clone's `CLONE_PIDFD`, and the notice a pidfd polls.
//!
//! A pidfd names a process, or a thread with `PIDFD_THREAD`. It polls a guest pipe that the
//! named task's notice makes at the first pidfd: a byte is written at the task's end (`POLLIN`),
//! and the write end closes when its ID goes (`POLLHUP` beside it): a process's at its reap, a
//! thread's that leads no process at its end.

use std::sync::Arc;

use crate::context::ThreadContext;
use crate::fs::types::{O_EXCL, O_NONBLOCK, O_RDWR, Stat};
use crate::fs::{FileKind, OpenFile};
use crate::io::file::{
    PollSource, SentryFile, SentryKind, install, lookup, object_as, sentry_file,
};
use crate::lock::Lock;
use crate::platform::{Errno, Host, HostFd, SysResult};
use crate::signals::PidfdTarget;
use crate::sys::{CallTable, nr};
use crate::task::{Process, Thread};

/// `PIDFD_NONBLOCK`: `O_NONBLOCK`.
pub const PIDFD_NONBLOCK: u32 = O_NONBLOCK;
/// `PIDFD_THREAD`: `O_EXCL`.
pub const PIDFD_THREAD: u32 = O_EXCL;

pub(super) fn register(table: &mut CallTable) {
    table.handle(nr::PIDFD_OPEN, pidfd_open);
    table.handle(nr::PIDFD_GETFD, pidfd_getfd);
}

const ENDED: u8 = 1;
const GONE: u8 = 2;

#[derive(Debug, Default)]
struct NoticeState {
    stage: u8,
    read: Option<HostFd>,
    write: Option<HostFd>,
}

/// What the pidfds of one task poll: made at the first pidfd, so a task no pidfd names makes no
/// pipe.
#[derive(Debug)]
pub struct PidfdNotice {
    state: Lock<NoticeState>,
}

impl Default for PidfdNotice {
    fn default() -> PidfdNotice {
        PidfdNotice {
            state: Lock::with_class(NoticeState::default(), "proc::pidfd notice"),
        }
    }
}

impl PidfdNotice {
    /// The read end a pidfd polls, made at the first call with the stage the task reached.
    #[track_caller]
    fn source(&self, host: &Arc<dyn Host>) -> SysResult<HostFd> {
        let mut s = self.state.lock();
        if let Some(r) = &s.read {
            return Ok(r.clone());
        }
        let (r, w) = host.io_pipe(false)?;
        let read = HostFd::new(r, Arc::clone(host));
        let write = HostFd::new(w, Arc::clone(host));
        if s.stage >= ENDED {
            let _ = host.io_write(write.raw(), &[1], None);
        }
        s.read = Some(read.clone());
        if s.stage < GONE {
            s.write = Some(write);
        }
        Ok(read)
    }

    /// The task ended: its pidfds read.
    #[track_caller]
    pub fn ended(&self, host: &dyn Host) {
        let mut s = self.state.lock();
        if s.stage >= ENDED {
            return;
        }
        s.stage = ENDED;
        if let Some(w) = &s.write {
            let _ = host.io_write(w.raw(), &[1], None);
        }
    }

    /// The task's ID went: its pidfds hang up.
    #[track_caller]
    pub fn reaped(&self, host: &dyn Host) {
        let write = {
            let mut s = self.state.lock();
            if s.stage < ENDED
                && let Some(w) = &s.write
            {
                let _ = host.io_write(w.raw(), &[1], None);
            }
            s.stage = GONE;
            s.write.take()
        };
        drop(write);
    }
}

impl PidfdNotice {
    /// The task's ID went while the task lives on (a thread that execs takes its leader's ID):
    /// the pidfds made so far read as reaped, and a later pidfd starts a notice of its own.
    #[track_caller]
    pub fn renew(&self, host: &dyn Host) {
        let old = {
            let mut s = self.state.lock();
            if s.stage < ENDED
                && let Some(w) = &s.write
            {
                let _ = host.io_write(w.raw(), &[1], None);
            }
            std::mem::take(&mut *s)
        };
        drop(old);
    }
}

/// A pidfd's object.
#[derive(Debug)]
pub struct PidFd {
    pub target: PidfdTarget,
    source: HostFd,
}

impl SentryFile for PidFd {
    fn kind(&self) -> SentryKind {
        SentryKind::Other
    }

    fn poll_source(&self) -> PollSource {
        PollSource::Fd(self.source.raw())
    }

    fn link(&self, _fd: i32) -> Vec<u8> {
        b"anon_inode:[pidfd]".to_vec()
    }

    fn stat(&self) -> SysResult<Stat> {
        Ok(Stat {
            dev: 0x13,
            mode: 0o600,
            nlink: 1,
            blksize: 4096,
            ..Stat::default()
        })
    }
}

/// The target a pidfd names, `None` for a file that is no pidfd.
pub fn target_of(file: &OpenFile) -> Option<PidfdTarget> {
    object_as::<PidFd>(file).map(|p| p.target.clone())
}

/// The target a signal sent through `file` reaches: a pidfd's, or the process of an open
/// `/proc/<id>` directory.
pub fn signal_target_of(file: &OpenFile) -> Option<PidfdTarget> {
    target_of(file).or_else(|| crate::pseudo::trees::process_dir_of(file).map(PidfdTarget::Process))
}

/// A new pidfd of `target`, read-write, with `O_NONBLOCK` when asked.
pub fn make(ctx: &ThreadContext, target: PidfdTarget, nonblock: bool) -> SysResult<Arc<OpenFile>> {
    let host = ctx.kernel.host();
    let source = match &target {
        PidfdTarget::Process(p) => p.proc.pidfd.source(host)?,
        // A `PIDFD_THREAD` pidfd of the leader polls the process's pipe: it reads at the
        // process's end, whenever the leader thread ends.
        PidfdTarget::Thread(t, None) => match t.process() {
            Some(p) => p.proc.pidfd.source(host)?,
            None => t.proc.pidfd.source(host)?,
        },
        PidfdTarget::Thread(t, _) => t.proc.pidfd.source(host)?,
    };
    let status = O_RDWR | if nonblock { O_NONBLOCK } else { 0 };
    Ok(sentry_file(
        FileKind::PidFd,
        status,
        Arc::new(PidFd { target, source }),
        None,
    ))
}

/// The process and the thread of a table ID.
fn task_of(ctx: &ThreadContext, global: i32) -> (Option<Arc<Process>>, Option<Arc<Thread>>) {
    let table = ctx.kernel.table.lock();
    (
        table.process(global).cloned(),
        table.thread(global).cloned(),
    )
}

/// `pidfd_open(pid, flags)`.
pub fn pidfd_open(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (pid, flags) = (ctx.arg_i32(0), ctx.arg_u32(1));
    if flags & !(PIDFD_NONBLOCK | PIDFD_THREAD) != 0 || pid <= 0 {
        return Err(Errno::EINVAL);
    }
    let global = ctx.process.pidns().global_id(pid).ok_or(Errno::ESRCH)?;
    let thread_scope = flags & PIDFD_THREAD != 0;
    let target = match task_of(ctx, global) {
        (Some(p), t) => match t {
            Some(t) if thread_scope => PidfdTarget::Thread(t, None),
            _ => PidfdTarget::Process(p),
        },
        (None, Some(t)) if thread_scope => {
            let p = t.process();
            PidfdTarget::Thread(t, p)
        }
        (None, Some(_)) => return Err(Errno::ENOENT),
        (None, None) => return Err(Errno::ESRCH),
    };
    let file = make(ctx, target, flags & PIDFD_NONBLOCK != 0)?;
    install(ctx, &file, true).map(|n| n as u64)
}

/// `pidfd_getfd(pidfd, targetfd, flags)`: a copy of a number of the named process's table.
pub fn pidfd_getfd(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (pidfd, targetfd, flags) = (ctx.arg_i32(0), ctx.arg_i32(1), ctx.arg_u32(2));
    if flags != 0 {
        return Err(Errno::EINVAL);
    }
    let file = lookup(ctx, pidfd)?;
    let target = target_of(&file).ok_or(Errno::EBADF)?;
    let (process, thread) = match target {
        PidfdTarget::Process(p) => {
            let t = p.threads().into_iter().next();
            (p, t)
        }
        PidfdTarget::Thread(t, _) => {
            let p = t.process().ok_or(Errno::ESRCH)?;
            (p, Some(t))
        }
    };
    if process.state.lock().reaped {
        return Err(Errno::ESRCH);
    }
    let theirs = match &thread {
        Some(t) => t.creds.get(),
        None => process.credentials(),
    };
    let mine = ctx.creds();
    if !crate::ptrace::may_access(&mine, &ctx.process, &theirs, &process) {
        return Err(Errno::EPERM);
    }
    let thread = thread.filter(|t| t.alive()).ok_or(Errno::ESRCH)?;
    let table = thread.fs.files.get();
    let wanted = table.get(targetfd).ok_or(Errno::EBADF)?;
    crate::fs::fd::install(ctx, wanted, 0, true).map(|n| n as u64)
}

#[cfg(test)]
#[path = "pidfd.test.rs"]
mod tests;
