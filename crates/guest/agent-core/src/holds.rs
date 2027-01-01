//! What holds the guest's liveness checks: a freeze, a hold of the workload, a hook before a
//! checkpoint, a restore. A process that is stopped, or whose filesystem is, answers no check, and
//! that says nothing of its health. What ended meanwhile is not started again before the hold is
//! over ([`unheld`]).
//!
//! A hold may begin and end inside one check, so it is not enough to ask whether one stands: each
//! one is counted as it begins, and a check that failed counts only where nothing held it from its
//! begin to its end ([`CheckHolds::tells`]).

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

/// The holds of the checks at one moment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CheckHolds {
    /// Whether one stands.
    pub held: bool,
    /// How many have begun.
    pub begun: u64,
}

impl CheckHolds {
    /// These holds and `others`.
    #[must_use]
    pub fn and(self, others: CheckHolds) -> CheckHolds {
        CheckHolds {
            held: self.held || others.held,
            begun: self.begun.wrapping_add(others.begun),
        }
    }

    /// Whether a check that began under these holds and failed under `after` tells of what it
    /// asked.
    pub fn tells(self, after: CheckHolds) -> bool {
        !self.held && !after.held && self.begun == after.begun
    }
}

/// One source of holds. Asking it waits for nothing, however long its hold takes to begin.
#[derive(Debug, Default)]
pub struct HoldCount {
    stands: AtomicBool,
    begun: AtomicU64,
}

impl HoldCount {
    /// A hold begins: from before its first effect.
    pub fn begin(&self) {
        self.begun.fetch_add(1, Ordering::SeqCst);
        self.stands.store(true, Ordering::SeqCst);
    }

    /// The hold is over: nothing of it is left.
    pub fn end(&self) {
        self.stands.store(false, Ordering::SeqCst);
    }

    /// The holds as they stand.
    pub fn now(&self) -> CheckHolds {
        CheckHolds {
            held: self.stands.load(Ordering::SeqCst),
            begun: self.begun.load(Ordering::SeqCst),
        }
    }
}

/// How often a start that a hold keeps back asks whether it still does.
const LOOK: Duration = Duration::from_millis(100);

/// Waits until nothing `holds`. Only what is about to start again waits here, so this asks and is
/// not told.
pub async fn unheld(holds: impl Fn() -> CheckHolds) {
    while holds().held {
        tokio::time::sleep(LOOK).await;
    }
}

#[cfg(test)]
#[path = "holds.test.rs"]
mod tests;
