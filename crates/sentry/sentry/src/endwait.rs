//! The end-wait: a thread that waits for the end of the first process and for nothing else. It
//! serves no request and runs no tenant, so it also holds the sweep's timer and runs each sweep
//! of old address spaces: a teardown there delays nobody. It sleeps in one `poll` of the wake
//! eventfd and the timer; a refused `poll` is retried after 1 ms.

use std::sync::Arc;
use std::sync::atomic::{AtomicI32, AtomicU64, Ordering};

use agentrun_sentry_control::{Event, ExitStatus as WireStatus};
use agentrun_sentry_kernel::platform::{Errno, POLLIN, PollEntry, SysResult};
use agentrun_sentry_kernel::task::ExitStatus;
use agentrun_sentry_kernel::{KernelEvent, Listener};
use parking_lot::Mutex;

use crate::control::Broadcast;

/// The pause after a refused `poll`.
pub const RETRY_NS: u64 = 1_000_000;
/// The end-wait thread's stack.
pub const STACK: usize = 64 * 1024;

/// What the end-wait needs of the guest kernel.
pub trait Waits {
    /// `poll`; an empty set with a timeout is a sleep.
    fn poll(&self, fds: &mut [PollEntry], timeout_ns: Option<u64>) -> SysResult<usize>;
    /// Reads the 8-byte count of an eventfd or a timerfd.
    fn read_count(&self, fd: i32) -> SysResult<u64>;
}

/// The end-wait's descriptors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EndWait {
    /// The eventfd the end's reporter writes.
    pub wake: i32,
    /// The sweep's timer where this thread holds it.
    pub timer: Option<i32>,
}

impl EndWait {
    /// Waits for one wake; each expiration of the timer runs `sweep` and the wait goes on.
    pub fn wait(&self, waits: &dyn Waits, sweep: &mut dyn FnMut()) {
        loop {
            let mut fds = [
                PollEntry {
                    fd: self.wake,
                    events: POLLIN,
                    revents: 0,
                },
                PollEntry {
                    fd: self.timer.unwrap_or(-1),
                    events: POLLIN,
                    revents: 0,
                },
            ];
            let n = if self.timer.is_some() { 2 } else { 1 };
            match waits.poll(&mut fds[..n], None) {
                Ok(_) => {}
                Err(e) if e == Errno::EINTR => continue,
                Err(_) => {
                    let _ = waits.poll(&mut [], Some(RETRY_NS));
                    continue;
                }
            }
            if n == 2 && fds[1].revents != 0 {
                let _ = waits.read_count(fds[1].fd);
                sweep();
            }
            if fds[0].revents != 0 {
                let _ = waits.read_count(self.wake);
                return;
            }
        }
    }
}

/// The exit status a sentry ends with: the code, or 128 plus the signal.
pub fn exit_code(status: ExitStatus) -> i32 {
    match status {
        ExitStatus::Exited(code) => code & 0xff,
        ExitStatus::Signaled { signo, .. } => 128 + signo as i32,
    }
}

/// The wire's form of an exit status.
pub fn wire_status(status: ExitStatus) -> (WireStatus, bool) {
    match status {
        ExitStatus::Exited(code) => (WireStatus::Exited(code & 0xff), false),
        ExitStatus::Signaled { signo, core } => (WireStatus::Signaled(signo as i32), core),
    }
}

/// Where the end of the first process is told: it writes the wake eventfd.
pub trait Wake: Send + Sync + std::fmt::Debug {
    fn wake(&self);
}

/// The core's listener: every event goes to the control channel's connections, and the end of
/// the first process, once the event is in its channel, records its code and wakes the
/// end-wait. A process other than the first, and every start event, wakes nothing.
#[derive(Debug)]
pub struct Events {
    broadcast: Option<Arc<Broadcast>>,
    first: AtomicI32,
    code: AtomicI32,
    ended: AtomicU64,
    /// The ends heard, as `(pid, code)`, between `expect_first` and `set_first`: a first process
    /// that is not held runs before its pid is named, and may end first. `None` when no such
    /// first process is on its way. `first` is written only under this lock.
    early: Mutex<Option<Vec<(i32, i32)>>>,
    wake: Box<dyn Wake>,
}

impl Events {
    pub fn new(broadcast: Option<Arc<Broadcast>>, wake: Box<dyn Wake>) -> Arc<Events> {
        Arc::new(Events {
            broadcast,
            first: AtomicI32::new(0),
            code: AtomicI32::new(0),
            ended: AtomicU64::new(0),
            early: Mutex::new(None),
            wake,
        })
    }

    /// Keeps every end heard from here until `set_first`, so that a first process that runs
    /// before its pid is named cannot end unseen. Called just before such a process is spawned.
    pub fn expect_first(&self) {
        let mut early = self.early.lock();
        if self.first.load(Ordering::SeqCst) == 0 {
            *early = Some(Vec::new());
        }
    }

    /// Names the first process, whose end the end-wait waits for. An end of it already heard
    /// since `expect_first` wakes the end-wait now.
    pub fn set_first(&self, pid: i32) {
        let found = {
            let mut early = self.early.lock();
            self.first.store(pid, Ordering::SeqCst);
            early
                .take()
                .and_then(|ends| ends.iter().find(|&&(p, _)| p == pid).map(|&(_, c)| c))
        };
        if let Some(code) = found {
            self.end(code);
        }
    }

    /// Records the first process's code and wakes the end-wait.
    fn end(&self, code: i32) {
        self.code.store(code, Ordering::SeqCst);
        self.ended.fetch_add(1, Ordering::SeqCst);
        self.wake.wake();
    }

    /// The first process's exit code, once it ended.
    pub fn code(&self) -> Option<i32> {
        (self.ended.load(Ordering::SeqCst) > 0).then(|| self.code.load(Ordering::SeqCst))
    }
}

impl Listener for Events {
    fn event(&self, event: &KernelEvent) {
        match *event {
            KernelEvent::Started { pid } => {
                if let Some(b) = &self.broadcast {
                    b.send(&Event::Started { pid });
                }
            }
            KernelEvent::Exited { pid, status } => {
                if let Some(b) = &self.broadcast {
                    let (status, core) = wire_status(status);
                    b.send(&Event::Exited { pid, status, core });
                }
                if pid == 0 {
                    return;
                }
                if self.first.load(Ordering::SeqCst) == 0 {
                    // Under the lock the naming takes: an end is kept or meets the name.
                    let mut early = self.early.lock();
                    if self.first.load(Ordering::SeqCst) == 0 {
                        if let Some(ends) = early.as_mut() {
                            ends.push((pid, exit_code(status)));
                        }
                        return;
                    }
                }
                if pid == self.first.load(Ordering::SeqCst) {
                    self.end(exit_code(status));
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "endwait.test.rs"]
mod tests;
