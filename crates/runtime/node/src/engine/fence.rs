//! The admission fence: it closes for any of its reasons, each with its own owner, and none
//! clears another. A closed fence refuses new admissions and keeps adopted sandboxes serving.

use std::fmt;
use std::sync::atomic::{AtomicU8, Ordering};

/// Why the fence is closed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FenceReason {
    /// The operator's drain, stored before its answer.
    Drain,
    /// Recovery could not rebuild a reservation; the sweep clears it once rebuilt.
    Unreserved,
    /// Inventory and settling run; the serving phase clears it.
    Recovering,
    /// Live VMMs that no row accounts for; the sweep clears it once they are gone.
    Unaccounted,
    /// The sweep's write probe fails; the next probe that lands clears it.
    StoreDegraded,
    /// Registration found the node ID bound to another tag.
    TagConflict,
}

impl FenceReason {
    /// Every reason.
    pub const ALL: [FenceReason; 6] = [
        FenceReason::Drain,
        FenceReason::Unreserved,
        FenceReason::Recovering,
        FenceReason::Unaccounted,
        FenceReason::StoreDegraded,
        FenceReason::TagConflict,
    ];

    /// The reason's text, as health and the fact stream name it.
    pub const fn as_str(self) -> &'static str {
        match self {
            FenceReason::Drain => "drain",
            FenceReason::Unreserved => "unreserved",
            FenceReason::Recovering => "recovering",
            FenceReason::Unaccounted => "unaccounted",
            FenceReason::StoreDegraded => "store_degraded",
            FenceReason::TagConflict => "tag_conflict",
        }
    }

    const fn bit(self) -> u8 {
        1 << (self as u8)
    }
}

impl fmt::Display for FenceReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The operator drain's progress.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DrainProgress {
    /// No drain is held.
    Open,
    /// A drain is held and a sandbox that is not warm stock lives, or an admission is in flight.
    Draining,
    /// A drain is held and nothing it waits for remains.
    Empty,
}

impl DrainProgress {
    /// The progress's text.
    pub const fn as_str(self) -> &'static str {
        match self {
            DrainProgress::Open => "open",
            DrainProgress::Draining => "draining",
            DrainProgress::Empty => "empty",
        }
    }
}

/// The admission fence: a set of reasons, each set and cleared by its owner alone.
#[derive(Debug, Default)]
pub struct AdmissionFence {
    reasons: AtomicU8,
}

impl AdmissionFence {
    /// An open fence.
    pub fn new() -> Self {
        AdmissionFence::default()
    }

    /// Closes the fence for `reason`; answers whether the reason was new.
    pub fn close(&self, reason: FenceReason) -> bool {
        let before = self.reasons.fetch_or(reason.bit(), Ordering::SeqCst);
        if before & reason.bit() == 0 {
            tracing::info!(reason = reason.as_str(), "the admission fence closes");
            true
        } else {
            false
        }
    }

    /// Clears `reason`; answers whether it was set. Other reasons stay.
    pub fn clear(&self, reason: FenceReason) -> bool {
        let before = self.reasons.fetch_and(!reason.bit(), Ordering::SeqCst);
        if before & reason.bit() != 0 {
            tracing::info!(reason = reason.as_str(), "an admission fence reason clears");
            true
        } else {
            false
        }
    }

    /// Sets or clears `reason`.
    pub fn set(&self, reason: FenceReason, closed: bool) {
        if closed {
            self.close(reason);
        } else {
            self.clear(reason);
        }
    }

    /// Whether `reason` is set.
    pub fn has(&self, reason: FenceReason) -> bool {
        self.reasons.load(Ordering::SeqCst) & reason.bit() != 0
    }

    /// Whether the fence is closed for any reason.
    pub fn is_closed(&self) -> bool {
        self.reasons.load(Ordering::SeqCst) != 0
    }

    /// The reasons set now.
    pub fn reasons(&self) -> Vec<FenceReason> {
        let bits = self.reasons.load(Ordering::SeqCst);
        FenceReason::ALL
            .into_iter()
            .filter(|reason| bits & reason.bit() != 0)
            .collect()
    }
}

#[cfg(test)]
#[path = "fence.test.rs"]
mod tests;
