//! The platform boundary: the two interfaces through which the core reaches the guest kernel,
//! `Space` (one application address space) and `Host` (the guest kernel as the sentry sees it).
//!
//! Both are object-safe traits held as `Arc<dyn Space>` and `Arc<dyn Host>`. Each is the union of
//! the core's part ([`SpaceCore`], [`HostCore`]) and one part for each subsystem, defined in that
//! subsystem's module so a subsystem adds its methods without touching another's file:
//!
//! | Part | Module | Holds |
//! |---|---|---|
//! | [`SpaceCore`], [`HostCore`] | here | What the core uses: enters, kicks, memory reads, park, poll, identity, FPU, usage |
//! | [`crate::mm::SpaceMm`], [`crate::mm::HostMm`] | `mm` | Mappings, fork and handles of a space; scheduling, affinity, limits |
//! | [`crate::fs::SpaceFs`], [`crate::fs::HostFs`] | `fs` | Path lookups of a space; descriptor life, file I/O, paths, attributes, the makers of mounts |
//! | [`crate::signals::HostSignals`] | `signals` | The watcher, POSIX timers, clocks past the core's |
//! | [`crate::futex::SpaceFutex`] | `futex` | The waiter table |
//! | [`crate::io::SpaceIo`], [`crate::io::HostIo`] | `io` | I/O on application pages; pipes, eventfds, memfds, epoll, inotify, terminals |
//! | [`crate::net::HostNet`] | `net` | Sockets, the network namespace broker |
//!
//! A type is a [`Space`] or a [`Host`] once it implements every part.

mod fd;
mod host;
pub mod numbers;
mod space;
mod types;

pub use fd::{FdNumber, HostFd, NumberHold, RealFile};
pub use host::HostCore;
pub use numbers::{Naming, Numbers};
pub use space::{SpaceCore, SpaceCounts};
pub use types::{
    Answer, CLOCK_BOOTTIME, CLOCK_MONOTONIC, CLOCK_REALTIME, Errno, Exit, FileIdentity, FrameFpu,
    POLLERR, POLLHUP, POLLIN, POLLNVAL, POLLOUT, POLLPRI, PollEntry, Regs, SysResult, TaskSleep,
    Usage,
};

use crate::{fs, futex, io, mm, net, signals};

/// One application address space.
pub trait Space: SpaceCore + mm::SpaceMm + fs::SpaceFs + io::SpaceIo + futex::SpaceFutex {}

impl<T: SpaceCore + mm::SpaceMm + fs::SpaceFs + io::SpaceIo + futex::SpaceFutex> Space for T {}

/// The guest kernel as the sentry sees it.
pub trait Host:
    HostCore + mm::HostMm + fs::HostFs + signals::HostSignals + io::HostIo + net::HostNet
{
}

impl<T: HostCore + mm::HostMm + fs::HostFs + signals::HostSignals + io::HostIo + net::HostNet> Host
    for T
{
}

/// The monotonic time in nanoseconds; 0 when the host cannot read its clock.
pub fn monotonic_ns(host: &dyn Host) -> u64 {
    host.clock_gettime(CLOCK_MONOTONIC)
        .map(|(s, ns)| {
            (s.max(0) as u64)
                .saturating_mul(1_000_000_000)
                .saturating_add(ns.max(0) as u64)
        })
        .unwrap_or(0)
}
