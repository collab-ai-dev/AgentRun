//! Refusals: a call number with no arm, and the ten kinds of the sentry's own rules. Each goes
//! through one function of the thread's context, which counts it and logs the first of its kind.
//! A refusal is the error path of one call, so the counts share their cache lines and a served
//! call pays nothing.

use std::sync::atomic::{AtomicU64, Ordering};

use crate::context::ThreadContext;
use crate::log::{Level, Limit, Value};
use crate::platform::Errno;

/// A refusal by a rule of the sentry's own. The order is the order of the counts in the metrics.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RefusalKind {
    /// `SO_ATTACH_FILTER` on a socket that is no device-event socket.
    SocketFilter = 0,
    /// `SO_ATTACH_REUSEPORT_CBPF`.
    ReuseportFilter = 1,
    /// `shmget` with `SHM_HUGETLB`.
    HugeShm = 2,
    /// `mmap` with `MAP_HUGETLB`.
    HugeMap = 3,
    /// `memfd_create` with a flag other than `MFD_CLOEXEC` and `MFD_ALLOW_SEALING`.
    MemfdFlag = 4,
    /// A socket a message carries in, of a kind `socket` does not make.
    ReceivedSocket = 5,
    /// A route netlink read of a shape off the list.
    RouteRead = 6,
    /// A route netlink request that changes.
    RouteChange = 7,
    /// A group of route events off the list.
    RouteGroup = 8,
    /// `TCP_FASTOPEN` of a listener.
    FastOpen = 9,
    /// A use of what the start closed of the guest's sockets.
    ClosedFeature = 10,
}

/// The number of kinds.
pub const KINDS: usize = 11;

impl RefusalKind {
    pub const ALL: [RefusalKind; KINDS] = [
        RefusalKind::SocketFilter,
        RefusalKind::ReuseportFilter,
        RefusalKind::HugeShm,
        RefusalKind::HugeMap,
        RefusalKind::MemfdFlag,
        RefusalKind::ReceivedSocket,
        RefusalKind::RouteRead,
        RefusalKind::RouteChange,
        RefusalKind::RouteGroup,
        RefusalKind::FastOpen,
        RefusalKind::ClosedFeature,
    ];

    /// The kind's index in the counts.
    pub const fn index(self) -> usize {
        self as usize
    }

    /// The kind's name, the metrics' `what` label.
    pub const fn name(self) -> &'static str {
        match self {
            RefusalKind::SocketFilter => "socket-filter",
            RefusalKind::ReuseportFilter => "reuseport-filter",
            RefusalKind::HugeShm => "huge-shm",
            RefusalKind::HugeMap => "huge-map",
            RefusalKind::MemfdFlag => "memfd-flag",
            RefusalKind::ReceivedSocket => "received-socket",
            RefusalKind::RouteRead => "route-read",
            RefusalKind::RouteChange => "route-change",
            RefusalKind::RouteGroup => "route-group",
            RefusalKind::FastOpen => "fast-open",
            RefusalKind::ClosedFeature => "closed-feature",
        }
    }
}

/// Keys of the refused-call counts: numbers below 1,024 each, one key for every number above.
pub const REFUSED_CALL_KEYS: usize = 1025;

/// The key of refused call `nr`.
pub fn refused_call_key(nr: u64) -> usize {
    usize::try_from(nr).map_or(REFUSED_CALL_KEYS - 1, |n| n.min(REFUSED_CALL_KEYS - 1))
}

/// The sentry-wide refusal counts.
#[derive(Debug)]
pub struct Refusals {
    pub calls: Box<[AtomicU64]>,
    pub kinds: [AtomicU64; KINDS],
}

impl Default for Refusals {
    fn default() -> Refusals {
        Refusals {
            calls: (0..REFUSED_CALL_KEYS).map(|_| AtomicU64::new(0)).collect(),
            kinds: std::array::from_fn(|_| AtomicU64::new(0)),
        }
    }
}

impl Refusals {
    /// The count of refused call `nr` (numbers from 1,024 up share one).
    pub fn call(&self, nr: u64) -> u64 {
        self.calls[refused_call_key(nr)].load(Ordering::Relaxed)
    }

    /// The count of a kind.
    pub fn kind(&self, kind: RefusalKind) -> u64 {
        self.kinds[kind.index()].load(Ordering::Relaxed)
    }
}

impl ThreadContext {
    /// Refuses a request by a rule of the sentry's own: counts the kind, logs its first at warning
    /// level, and answers the errno the caller answers.
    pub fn refuse(&mut self, kind: RefusalKind, errno: Errno) -> Errno {
        let before = self.kernel.stats.refusals.kinds[kind.index()].fetch_add(1, Ordering::Relaxed);
        if before == 0 {
            self.kernel.log().record(
                Level::Warn,
                Limit::Refused,
                "refused request",
                &[
                    ("what", Value::Str(kind.name())),
                    ("nr", Value::Uint(self.call.nr)),
                    ("pid", Value::Int(i64::from(self.process.id()))),
                    ("errno", Value::Int(i64::from(errno.0))),
                ],
            );
        }
        errno
    }

    /// Counts a request answered 0 with no effect, in its kind; logs the first.
    pub fn no_effect(&mut self, kind: RefusalKind) {
        let before = self.kernel.stats.refusals.kinds[kind.index()].fetch_add(1, Ordering::Relaxed);
        if before == 0 {
            self.kernel.log().record(
                Level::Warn,
                Limit::Refused,
                "request with no effect",
                &[
                    ("what", Value::Str(kind.name())),
                    ("nr", Value::Uint(self.call.nr)),
                    ("pid", Value::Int(i64::from(self.process.id()))),
                ],
            );
        }
    }

    /// The default arm: counts call `nr` by number and logs the first of each count.
    pub(crate) fn no_handler(&mut self, nr: u64) -> Errno {
        let key = refused_call_key(nr);
        let before = self.kernel.stats.refusals.calls[key].fetch_add(1, Ordering::Relaxed);
        if before == 0 {
            self.kernel.log().record(
                Level::Warn,
                Limit::Refused,
                "refused call",
                &[
                    ("nr", Value::Uint(nr)),
                    ("pid", Value::Int(i64::from(self.process.id()))),
                ],
            );
        }
        Errno::ENOSYS
    }
}

#[cfg(test)]
#[path = "refusal.test.rs"]
mod tests;
