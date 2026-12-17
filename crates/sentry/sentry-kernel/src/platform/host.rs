//! What the core uses of the guest kernel.

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::AtomicU32;

use super::Space;
use super::types::{FileIdentity, PollEntry, SysResult, TaskSleep, Usage};

/// The core's part of [`Host`](super::Host).
pub trait HostCore: Send + Sync + fmt::Debug {
    /// A new, empty address space.
    fn create_space(&self) -> SysResult<Arc<dyn Space>>;

    /// A plain sentry thread.
    fn spawn(&self, f: Box<dyn FnOnce() + Send>) -> SysResult<()>;

    /// A tenant thread, whose job learns whether its host thread is new (true) or served another
    /// tenant thread before (false).
    fn spawn_tenant(&self, f: Box<dyn FnOnce(bool) + Send>) -> SysResult<()> {
        self.spawn(Box::new(move || f(true)))
    }

    /// The calling sentry thread's host thread ID.
    fn gettid(&self) -> i32;

    /// Sleeps while `word` holds `expected` (the guest kernel compares under its own lock), until
    /// an unpark, the timeout or a signal; it tells the caller none of them.
    fn park(&self, word: &AtomicU32, expected: u32, timeout_ns: Option<u64>);

    /// Wakes the sleepers of `word`.
    fn unpark(&self, word: &AtomicU32);

    /// Polls; an empty set is a sleep.
    fn poll(&self, fds: &mut [PollEntry], timeout_ns: Option<u64>) -> SysResult<usize>;

    /// An eventfd (the wake eventfd of a descriptor wait).
    fn eventfd(&self, initial: u32, semaphore: bool) -> SysResult<i32>;

    /// A pipe (the exit pipes of pidfds); `packet` makes it `O_DIRECT`.
    fn pipe2(&self, packet: bool) -> SysResult<(i32, i32)>;

    fn read(&self, fd: i32, buf: &mut [u8]) -> SysResult<usize>;

    fn write(&self, fd: i32, buf: &[u8]) -> SysResult<usize>;

    /// Closes a real descriptor; the close's answer comes back once through the descriptor
    /// subsystem's own call.
    fn close(&self, fd: i32);

    /// A timerfd (the sweep of old address spaces).
    fn timerfd_create(&self, clock: u32) -> SysResult<i32>;

    /// Sets a timerfd: each array is a `struct itimerspec` (interval seconds, interval
    /// nanoseconds, value seconds, value nanoseconds); answers the old setting.
    fn timerfd_settime(&self, fd: i32, flags: u32, new: [i64; 4]) -> SysResult<[i64; 4]>;

    /// Seconds and nanoseconds of a clock.
    fn clock_gettime(&self, clock: u32) -> SysResult<(i64, i64)>;

    /// Sets the calling thread's timer slack.
    fn set_timer_slack(&self, ns: u64) -> SysResult<()>;

    /// The time stamp counter.
    fn cycles(&self) -> u64 {
        0
    }

    /// Wears a file identity; `None` wears the sentry's own. After an error the thread's identity
    /// is unknown.
    fn wear(&self, id: Option<&FileIdentity>) -> SysResult<()>;

    /// The tenant's one user, where the sentry holds no capability.
    fn one_user(&self) -> Option<&FileIdentity> {
        None
    }

    /// The size of the calling thread's application FPU image.
    fn fpu_size(&self) -> SysResult<usize>;

    fn fpu_get(&self, buf: &mut [u8]) -> SysResult<()>;

    /// Writes the image; `None` resets the state.
    fn fpu_set(&self, buf: Option<&[u8]>) -> SysResult<()>;

    /// The feature mask a signal frame's software area names.
    fn xfeatures(&self) -> u64;

    /// User and system nanoseconds of a sentry thread, 0 for the caller.
    fn thread_cpu(&self, tid: i32) -> SysResult<(u64, u64)>;

    /// The run time of a sentry thread in nanoseconds, its scheduling clock; default: the sum of
    /// its user and system time.
    fn thread_runtime(&self, tid: i32) -> SysResult<u64> {
        let (user, system) = self.thread_cpu(tid)?;
        Ok(user.saturating_add(system))
    }

    /// The caller's usage since it took its tenant thread.
    fn own_usage(&self) -> SysResult<Usage>;

    /// The reads, read bytes, writes and write bytes the switcher answered for a sentry thread.
    fn answered_io(&self, _tid: i32) -> [u64; 4] {
        [0; 4]
    }

    /// How a sentry thread sleeps in the guest kernel.
    fn task_sleep(&self, _tid: i32) -> TaskSleep {
        TaskSleep::Other
    }

    /// The launcher's limits as (soft, hard), read once at start.
    fn launcher_rlimits(&self) -> [(u64, u64); 16];

    /// The sentry's own executable ranges as (start, end), the end the first address past.
    fn reserved_ranges(&self) -> Vec<(u64, u64)>;
}
