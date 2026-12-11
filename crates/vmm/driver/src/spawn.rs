//! The wait for a new VMM's API socket, and what a failed wait records.
//!
//! The wait connects, and where the socket does not accept yet it waits for an event: the
//! process's exit (its pidfd turns readable) or a bind in the socket's directory (an inotify watch
//! made before the first look, so a bind between the watch and the look still wakes it). A
//! socket that is bound but refuses (no event marks a `listen`) is polled at 50 µs, doubling to
//! 2 ms. Where there is no descriptor to wait on, as off Linux, the wait polls on that schedule.
//! A process that exits fails the wait at once with its status. A failed wait answers
//! `not_applied`, retryable after the time waited.
//!
//! Inotify instances are kept for the next wait, at most [`IDLE_MOST`]: closing one waits for a
//! grace period of the kernel's watch marks, while removing a watch does not.

use std::os::fd::BorrowedFd;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::{Duration, Instant};

use crate::error::{DriverError, Result};
use crate::exit::ExitStatus;
use crate::pool::spawn_wait_failed;

/// The first poll interval.
pub const POLL_FIRST: Duration = Duration::from_micros(50);
/// The longest poll interval.
pub const POLL_MAX: Duration = Duration::from_millis(2);
/// The most idle inotify instances kept for the next wait.
pub const IDLE_MOST: usize = 16;

/// The poll intervals of a spawn wait: 50 µs, doubling to 2 ms.
#[derive(Clone, Copy, Debug)]
pub struct PollSchedule {
    next: Duration,
}

impl Default for PollSchedule {
    fn default() -> Self {
        PollSchedule { next: POLL_FIRST }
    }
}

impl Iterator for PollSchedule {
    type Item = Duration;

    fn next(&mut self) -> Option<Duration> {
        let current = self.next;
        self.next = (current * 2).min(POLL_MAX);
        Some(current)
    }
}

/// What woke a wait for an event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Woken {
    /// The process's exit descriptor turned readable.
    Exited,
    /// A bind, or the step's end: look again.
    Look,
}

/// Waits until the API socket at `path` accepts a connection, the process exits (its exit
/// descriptor `exit_fd` turns readable, or `exited` answers its status), or `bound` passes since
/// `started`.
pub fn wait_for_api_socket(
    path: &Path,
    started: Instant,
    bound: Duration,
    exit_fd: Option<BorrowedFd<'_>>,
    mut exited: impl FnMut() -> Option<ExitStatus>,
) -> Result<UnixStream> {
    let deadline = started.checked_add(bound).unwrap_or(started);
    let mut schedule = PollSchedule::default();
    // The watch comes before the first look, so a bind between the two still wakes the wait.
    let watch = path.parent().and_then(BindWatch::new);
    loop {
        let refused = match UnixStream::connect(path) {
            Ok(stream) => return Ok(stream),
            Err(error) => error.kind() == std::io::ErrorKind::ConnectionRefused,
        };
        if let Some(status) = exited() {
            return Err(spawn_wait_failed(
                started.elapsed(),
                format!("the VMM {status} before its socket listened"),
            ));
        }
        let now = Instant::now();
        if now >= deadline {
            return Err(spawn_wait_failed(
                started.elapsed(),
                format!("the socket did not listen within {} ms", bound.as_millis()),
            ));
        }
        let left = deadline - now;
        let step = if watch.is_some() && exit_fd.is_some() && !refused {
            left
        } else {
            schedule.next().unwrap_or(POLL_MAX).min(left)
        };
        if wait_for_event(exit_fd, watch.as_ref(), step) == Woken::Exited {
            let reason = match exited() {
                Some(status) => format!("the VMM {status} before its socket listened"),
                None => "the VMM exited before its socket listened".to_string(),
            };
            return Err(spawn_wait_failed(started.elapsed(), reason));
        }
    }
}

#[cfg(target_os = "linux")]
fn wait_for_event(
    exit_fd: Option<BorrowedFd<'_>>,
    watch: Option<&BindWatch>,
    step: Duration,
) -> Woken {
    use rustix::event::{PollFd, PollFlags, Timespec, poll};
    let mut fds: Vec<PollFd<'_>> = Vec::with_capacity(2);
    if let Some(fd) = exit_fd.as_ref() {
        fds.push(PollFd::new(fd, PollFlags::IN));
    }
    if let Some(watch) = watch {
        fds.push(PollFd::new(&watch.instance, PollFlags::IN));
    }
    if fds.is_empty() {
        std::thread::sleep(step);
        return Woken::Look;
    }
    let timeout = Timespec::try_from(step).unwrap_or(Timespec {
        tv_sec: 0,
        tv_nsec: 1_000_000,
    });
    loop {
        match poll(&mut fds, Some(&timeout)) {
            Ok(_) => break,
            Err(rustix::io::Errno::INTR) => continue,
            Err(_) => {
                std::thread::sleep(step.min(POLL_MAX));
                return Woken::Look;
            }
        }
    }
    let exit_ready = exit_fd.is_some() && !fds[0].revents().is_empty();
    if let Some(watch) = watch
        && fds.last().is_some_and(|fd| !fd.revents().is_empty())
    {
        watch.drain();
    }
    if exit_ready {
        Woken::Exited
    } else {
        Woken::Look
    }
}

#[cfg(not(target_os = "linux"))]
fn wait_for_event(
    exit_fd: Option<BorrowedFd<'_>>,
    watch: Option<&BindWatch>,
    step: Duration,
) -> Woken {
    let _ = (exit_fd, watch);
    std::thread::sleep(step);
    Woken::Look
}

/// A watch of the binds in a socket's directory.
#[cfg(target_os = "linux")]
#[derive(Debug)]
struct BindWatch {
    instance: std::os::fd::OwnedFd,
    wd: i32,
}

#[cfg(target_os = "linux")]
static IDLE: parking_lot::Mutex<Vec<std::os::fd::OwnedFd>> = parking_lot::Mutex::new(Vec::new());

#[cfg(target_os = "linux")]
impl BindWatch {
    /// A watch of the creations in `dir`: an idle instance, or a new one. None where no instance
    /// or watch can be made: the wait then polls.
    fn new(dir: &Path) -> Option<BindWatch> {
        use rustix::fs::inotify;
        let instance = match IDLE.lock().pop() {
            Some(instance) => instance,
            None => inotify::init(inotify::CreateFlags::CLOEXEC | inotify::CreateFlags::NONBLOCK)
                .ok()?,
        };
        match inotify::add_watch(&instance, dir, inotify::WatchFlags::CREATE) {
            Ok(wd) => Some(BindWatch { instance, wd }),
            Err(_) => {
                keep_idle(instance);
                None
            }
        }
    }

    /// Reads every queued event, so the next poll waits for a new one.
    fn drain(&self) {
        drain(&self.instance);
    }
}

#[cfg(target_os = "linux")]
fn drain(instance: &std::os::fd::OwnedFd) {
    let mut buffer = [std::mem::MaybeUninit::<u8>::uninit(); 1024];
    let mut reader = rustix::fs::inotify::Reader::new(instance, &mut buffer);
    while reader.next().is_ok() {}
}

#[cfg(target_os = "linux")]
fn keep_idle(instance: std::os::fd::OwnedFd) {
    let mut idle = IDLE.lock();
    if idle.len() < IDLE_MOST {
        idle.push(instance);
    }
}

#[cfg(target_os = "linux")]
impl Drop for BindWatch {
    fn drop(&mut self) {
        use rustix::fs::inotify;
        match inotify::remove_watch(&self.instance, self.wd) {
            // A watch the kernel already dropped with its directory is EINVAL.
            Ok(()) | Err(rustix::io::Errno::INVAL) => {
                // The removal queues IN_IGNORED: the next borrower must not wake on it.
                drain(&self.instance);
                if let Ok(instance) = self.instance.try_clone() {
                    keep_idle(instance);
                }
            }
            // An instance that may still watch is closed with this one.
            Err(_) => {}
        }
    }
}

/// No watch off Linux: the wait polls.
#[cfg(not(target_os = "linux"))]
#[derive(Debug)]
struct BindWatch;

#[cfg(not(target_os = "linux"))]
impl BindWatch {
    fn new(dir: &Path) -> Option<BindWatch> {
        let _ = dir;
        None
    }
}

/// The most bytes read of each diagnostic file.
pub const DIAGNOSTIC_READ_BYTES: u64 = 512;
/// The most threads whose state and stack a failed wait records.
pub const DIAGNOSTIC_THREADS: usize = 8;
/// How much of the VMM's log a failed wait records.
pub const DIAGNOSTIC_LOG_BYTES: u64 = 2 << 10;

/// What a failed spawn wait records: each entry a source and what it read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SpawnDiagnostics {
    pub entries: Vec<(String, String)>,
}

impl SpawnDiagnostics {
    /// One line of every entry, for a single log record.
    pub fn render(&self) -> String {
        let mut out = String::new();
        for (source, text) in &self.entries {
            if !out.is_empty() {
                out.push_str("; ");
            }
            out.push_str(source);
            out.push('=');
            out.push_str(text.trim());
        }
        out
    }

    /// Reads the process's `stat`, `wchan`, `schedstat` and `status`, the states and stacks of up
    /// to 8 threads, the leaf's `cpu.stat` and `memory.events`, the host's pressure and the end
    /// of the VMM's log, each read bounded. Off Linux there is no `/proc` or cgroup to read, and
    /// only the log's end is found.
    pub fn collect(pid: u32, leaf: Option<&Path>, log: Option<&Path>) -> Self {
        SpawnDiagnostics::collect_under(Path::new("/proc"), pid, leaf, log)
    }

    /// [`SpawnDiagnostics::collect`] with `/proc` mounted at `proc`.
    pub fn collect_under(proc: &Path, pid: u32, leaf: Option<&Path>, log: Option<&Path>) -> Self {
        let mut out = SpawnDiagnostics::default();
        let proc_dir = proc.join(pid.to_string());
        for name in ["stat", "wchan", "schedstat", "status"] {
            out.read(
                &format!("proc.{name}"),
                &proc_dir.join(name),
                DIAGNOSTIC_READ_BYTES,
            );
        }
        if let Ok(tasks) = std::fs::read_dir(proc_dir.join("task")) {
            for task in tasks.flatten().take(DIAGNOSTIC_THREADS) {
                let tid = task.file_name().to_string_lossy().into_owned();
                out.read(
                    &format!("task.{tid}.stat"),
                    &task.path().join("stat"),
                    DIAGNOSTIC_READ_BYTES,
                );
                out.read(
                    &format!("task.{tid}.stack"),
                    &task.path().join("stack"),
                    DIAGNOSTIC_READ_BYTES,
                );
            }
        }
        if let Some(leaf) = leaf {
            out.read(
                "leaf.cpu.stat",
                &leaf.join("cpu.stat"),
                DIAGNOSTIC_READ_BYTES,
            );
            out.read(
                "leaf.memory.events",
                &leaf.join("memory.events"),
                DIAGNOSTIC_READ_BYTES,
            );
        }
        for resource in ["cpu", "memory", "io"] {
            out.read(
                &format!("pressure.{resource}"),
                &proc.join("pressure").join(resource),
                DIAGNOSTIC_READ_BYTES,
            );
        }
        if let Some(log) = log {
            out.read("vmm.log", log, DIAGNOSTIC_LOG_BYTES);
        }
        out
    }

    fn read(&mut self, source: &str, path: &Path, max: u64) {
        if let Ok(text) = crate::vmm_log::read_tail(path, max)
            && !text.is_empty()
        {
            self.entries.push((source.to_string(), text));
        }
    }
}

/// A failed wait's error with its diagnostics in the reason.
pub fn spawn_wait_error(error: DriverError, diagnostics: &SpawnDiagnostics) -> DriverError {
    match error {
        DriverError::Failed {
            operation,
            disposition,
            reason,
            retry_after,
            location,
        } => DriverError::Failed {
            operation,
            disposition,
            reason: format!("{reason} [{}]", diagnostics.render()),
            retry_after,
            location,
        },
        other => other,
    }
}

#[cfg(test)]
#[path = "spawn.test.rs"]
mod tests;
