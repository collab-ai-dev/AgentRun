//! The types both interfaces share.

pub use agentrun_aspace_sys::{Errno, RegisterFile as Regs};

/// What a platform call answers: the value, or the guest kernel's own errno.
pub type SysResult<T = u64> = Result<T, Errno>;

/// Why an enter came back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exit {
    /// A system call; `nr` is the call number as the exit code gives it, the x32 bit kept.
    Syscall { nr: u64 },
    /// A fault or an exception; trap 14 is a page fault.
    Fault {
        signo: u32,
        code: i32,
        trap: u32,
        addr: u64,
        error: u64,
    },
    /// A signal notice of the sentry thread.
    Signal,
    /// A kick.
    Kick,
    /// The carried call ran and failed with this errno; the application did not run.
    CallFailed { errno: i32 },
    /// The carried call moved fewer bytes than the application takes whole.
    CallShort { count: u64 },
    /// The carried call did not run.
    CallNotRun,
    /// The FPU part of a signal frame failed.
    FrameFailed,
}

/// How the switcher answers a published call with no exit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// A fixed value (`getpid`, `gettid`).
    Value(i64),
    /// The kernel's own `sched_yield`.
    Yield,
    /// An uncontended private futex wake.
    Futex,
    /// A file call on a number the pages of numbers name.
    File,
}

/// The FPU part of a signal frame, left for the next enter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameFpu {
    /// Write the state to the area at `addr` of `size` bytes, then give the initial state.
    Save { addr: u64, size: usize },
    /// Load the state from the frame at `addr`.
    Restore { addr: u64 },
    /// Give the initial state.
    Init,
}

/// How a sentry thread sleeps in the guest kernel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskSleep {
    Running,
    Interruptible,
    Killable,
    Uninterruptible,
    /// Stopped, traced, ending, or a host that cannot tell.
    Other,
}

/// One entry of a `poll` set, laid out as the kernel's `struct pollfd`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PollEntry {
    pub fd: i32,
    pub events: i16,
    pub revents: i16,
}

pub const POLLIN: i16 = 0x1;
pub const POLLPRI: i16 = 0x2;
pub const POLLOUT: i16 = 0x4;
pub const POLLERR: i16 = 0x8;
pub const POLLHUP: i16 = 0x10;
pub const POLLNVAL: i16 = 0x20;

/// The clocks the core reads.
pub const CLOCK_REALTIME: u32 = 0;
pub const CLOCK_MONOTONIC: u32 = 1;
pub const CLOCK_BOOTTIME: u32 = 7;

/// The identity a thread wears for the guest kernel's file checks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileIdentity {
    pub fsuid: u32,
    pub fsgid: u32,
    pub groups: Vec<u32>,
    /// The effective capabilities, within the sentry's own.
    pub caps: u64,
}

/// A thread's usage since it took its tenant thread.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Usage {
    pub user_ns: u64,
    pub sys_ns: u64,
    pub maxrss_kb: u64,
    pub voluntary_switches: u64,
    pub involuntary_switches: u64,
}
