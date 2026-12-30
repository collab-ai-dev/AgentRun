//! Every VMM's exit, seen by one thread.
//!
//! What a deleted sandbox held waits for its VMM's exit: its disks, its network slot, its leaf,
//! its room in the admission. One plain thread waits on the pidfds of every VMM with one epoll
//! set, so an exit never waits behind the node's other work: it reaps the child, fires the
//! process's [`ExitSignal`] and so runs its callbacks. A callback only queues work; one that takes
//! long holds back every exit after it and is told of.
//!
//! A watcher that stops reaps nothing: the VMMs it watched run on, and the next start adopts them.

use std::io;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(target_os = "linux")]
use std::time::Duration;

#[cfg(target_os = "linux")]
use crate::exit::ExitStatus;
use crate::exit::{ExitSignal, ExitWatch};

/// A callback that takes longer than this is told of.
#[cfg(target_os = "linux")]
const SLOW_CALLBACKS: Duration = Duration::from_millis(20);
/// How long a child that nothing can watch has to die of its `SIGKILL`.
#[cfg(target_os = "linux")]
const UNWATCHED_EXIT: Duration = Duration::from_secs(2);

/// A process whose exit an [`ExitWatcher`] waits for.
#[derive(Debug)]
pub struct WatchedProcess {
    pid: u32,
    pidfd: OwnedFd,
    signal: ExitSignal,
    killed: AtomicBool,
}

impl WatchedProcess {
    /// The process's ID.
    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// The descriptor that names it.
    pub fn pidfd(&self) -> BorrowedFd<'_> {
        self.pidfd.as_fd()
    }

    /// A watch of its exit.
    pub fn exit(&self) -> ExitWatch {
        self.signal.watch()
    }

    /// Sends it `SIGKILL`; one that ended already takes none.
    pub fn kill(&self) -> io::Result<()> {
        self.killed.store(true, Ordering::Relaxed);
        #[cfg(target_os = "linux")]
        {
            match rustix::process::pidfd_send_signal(&self.pidfd, rustix::process::Signal::KILL) {
                Ok(()) | Err(rustix::io::Errno::SRCH) => Ok(()),
                Err(errno) => Err(errno.into()),
            }
        }
        #[cfg(not(target_os = "linux"))]
        {
            Err(unsupported())
        }
    }

    /// The process ended: a child is reaped for its status. One that is no child of this process
    /// (an adopted VMM), or was reaped already, is `KILLED` where it was killed.
    #[cfg(target_os = "linux")]
    fn ended(&self) {
        let status = reap(self.pidfd.as_fd()).unwrap_or(if self.killed.load(Ordering::Relaxed) {
            ExitStatus::KILLED
        } else {
            ExitStatus::Exited(-1)
        });
        self.signal.fire(status);
    }
}

#[cfg(not(target_os = "linux"))]
fn unsupported() -> io::Error {
    io::Error::new(
        io::ErrorKind::Unsupported,
        "a VMM process runs only on Linux",
    )
}

/// Reaps the ended child of `pidfd`: its status, or none where it is no child of this process or
/// was reaped already. It never waits: the kernel answers a ready pidfd at once.
#[cfg(target_os = "linux")]
fn reap(pidfd: BorrowedFd<'_>) -> Option<ExitStatus> {
    use rustix::process::{WaitId, WaitIdOptions, waitid};
    let options = WaitIdOptions::EXITED | WaitIdOptions::NOHANG;
    let status = waitid(WaitId::PidFd(pidfd), options).ok()??;
    let exited = status.exit_status().map(ExitStatus::Exited);
    exited.or_else(|| status.terminating_signal().map(ExitStatus::Signaled))
}

/// Ends a spawned process that nothing will ever watch: it is killed and reaped here, within 2 s.
#[cfg(target_os = "linux")]
fn end_child(pidfd: BorrowedFd<'_>) {
    use rustix::event::{PollFd, PollFlags, poll};
    let _ = rustix::process::pidfd_send_signal(pidfd, rustix::process::Signal::KILL);
    let bound = rustix::event::Timespec {
        tv_sec: i64::try_from(UNWATCHED_EXIT.as_secs()).unwrap_or(i64::MAX),
        tv_nsec: 0,
    };
    let _ = poll(
        &mut [PollFd::from_borrowed_fd(pidfd, PollFlags::IN)],
        Some(&bound),
    );
    if reap(pidfd).is_none() {
        tracing::warn!("a VMM that could not be watched did not end at its SIGKILL");
    }
}

#[cfg(target_os = "linux")]
mod epoll_thread {
    use std::collections::HashMap;
    use std::io;
    use std::os::fd::{AsFd as _, OwnedFd};
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::Instant;

    use parking_lot::Mutex;
    use rustix::buffer::spare_capacity;
    use rustix::event::{EventfdFlags, epoll, eventfd};

    use super::{SLOW_CALLBACKS, WatchedProcess};

    /// The token of the descriptor that stops the thread; a process's is above it.
    const STOP: u64 = 0;
    /// The exits one wait answers at most.
    const EVENTS: usize = 64;

    /// The epoll set and what each of its tokens names.
    #[derive(Debug)]
    pub(super) struct Watching {
        epoll: OwnedFd,
        stop: OwnedFd,
        processes: Mutex<HashMap<u64, Arc<WatchedProcess>>>,
        next: AtomicU64,
    }

    impl Watching {
        pub(super) fn new() -> io::Result<Arc<Self>> {
            let epoll = epoll::create(epoll::CreateFlags::CLOEXEC)?;
            let stop = eventfd(0, EventfdFlags::CLOEXEC | EventfdFlags::NONBLOCK)?;
            let data = epoll::EventData::new_u64(STOP);
            epoll::add(&epoll, &stop, data, epoll::EventFlags::IN)?;
            Ok(Arc::new(Watching {
                epoll,
                stop,
                processes: Mutex::new(HashMap::new()),
                next: AtomicU64::new(STOP + 1),
            }))
        }

        pub(super) fn add(&self, process: &Arc<WatchedProcess>) -> io::Result<()> {
            let token = self.next.fetch_add(1, Ordering::Relaxed);
            // Known before the set names it: a process that already ended is ready at once.
            self.processes.lock().insert(token, Arc::clone(process));
            let data = epoll::EventData::new_u64(token);
            epoll::add(&self.epoll, process.pidfd(), data, epoll::EventFlags::IN).map_err(|error| {
                self.processes.lock().remove(&token);
                io::Error::from(error)
            })
        }

        pub(super) fn stop(&self) {
            let _ = rustix::io::write(&self.stop, &1u64.to_ne_bytes());
        }

        pub(super) fn serve(&self) {
            let mut events = Vec::with_capacity(EVENTS);
            loop {
                match epoll::wait(&self.epoll, spare_capacity(&mut events), None) {
                    Ok(_) | Err(rustix::io::Errno::INTR) => {}
                    Err(error) => {
                        tracing::error!(%error, "the VMMs' exits are watched no more");
                        return;
                    }
                }
                for event in events.drain(..) {
                    let data = event.data;
                    if data.u64() == STOP {
                        return;
                    }
                    self.end(data.u64());
                }
            }
        }

        fn end(&self, token: u64) {
            let Some(process) = self.processes.lock().remove(&token) else {
                return;
            };
            let _ = epoll::delete(&self.epoll, process.pidfd.as_fd());
            let started = Instant::now();
            if catch_unwind(AssertUnwindSafe(|| process.ended())).is_err() {
                tracing::error!(
                    pid = process.pid,
                    "what waited for a VMM's exit panicked at it"
                );
            }
            let took = started.elapsed();
            if took > SLOW_CALLBACKS {
                tracing::warn!(
                    pid = process.pid,
                    took_ms = took.as_millis(),
                    "what waited for a VMM's exit held back the exits after it"
                );
            }
        }
    }
}

/// The thread that waits for every VMM's exit. It stops with the last handle of it.
#[derive(Debug)]
pub struct ExitWatcher {
    #[cfg(target_os = "linux")]
    watching: Arc<epoll_thread::Watching>,
}

impl ExitWatcher {
    /// Starts the thread, named `name`. Off Linux there is no VMM to watch: every watch is refused.
    pub fn start(name: &str) -> io::Result<Self> {
        #[cfg(target_os = "linux")]
        {
            let watching = epoll_thread::Watching::new()?;
            let served = Arc::clone(&watching);
            std::thread::Builder::new()
                .name(name.to_owned())
                .spawn(move || served.serve())?;
            Ok(ExitWatcher { watching })
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = name;
            Ok(ExitWatcher {})
        }
    }

    /// Watches the process `pid` that `pidfd` names. Where it cannot be watched, one this process
    /// spawned (`spawned`) is ended, since nobody else ever would; an adopted one is left as it is.
    pub fn watch(
        &self,
        pid: u32,
        pidfd: OwnedFd,
        spawned: bool,
    ) -> io::Result<Arc<WatchedProcess>> {
        let (signal, _) = ExitSignal::new();
        let process = Arc::new(WatchedProcess {
            pid,
            pidfd,
            signal,
            killed: AtomicBool::new(false),
        });
        #[cfg(target_os = "linux")]
        {
            self.watching.add(&process).inspect_err(|_| {
                if spawned {
                    end_child(process.pidfd());
                }
            })?;
            Ok(process)
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (process, spawned);
            Err(unsupported())
        }
    }
}

#[cfg(target_os = "linux")]
impl Drop for ExitWatcher {
    fn drop(&mut self) {
        self.watching.stop();
    }
}

#[cfg(test)]
#[path = "exits.test.rs"]
mod tests;
