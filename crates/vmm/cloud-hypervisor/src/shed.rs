//! The shed of a booted guest's free pages. Cloud Hypervisor has no free page hinting: the
//! guest's free page reporting gives its free blocks back on its own, a few seconds after its
//! reclaim freed them, so the shed waits until the VMM's anonymous memory holds.
//!
//! It holds once a reading stays within [`SHED_BAND`] of the first reading of a window for
//! [`SHED_HOLD`] (two reporting delays of 2 s and one second more), read every [`SHED_POLL`]. A
//! reading out of the band starts a new window. Past the shed's deadline it answers
//! `not_applied`: the wait changes nothing of the guest.

use std::io;
use std::time::{Duration, Instant};

use agentrun_error::Disposition;
use agentrun_vmm_driver::DriverError;

/// How often the anonymous memory is read.
pub const SHED_POLL: Duration = Duration::from_millis(50);

/// How far the anonymous memory may move and still hold, in bytes.
pub const SHED_BAND: u64 = 2 << 20;

/// How long the anonymous memory holds before the shed ends.
pub const SHED_HOLD: Duration = Duration::from_secs(5);

/// The driver's operation name.
const OPERATION: &str = "shed";

/// When a reading holds: within `band` bytes for `hold`, read every `poll`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HoldRule {
    pub band: u64,
    pub hold: Duration,
    pub poll: Duration,
}

impl HoldRule {
    /// The shed's rule.
    pub const SHED: HoldRule = HoldRule {
        band: SHED_BAND,
        hold: SHED_HOLD,
        poll: SHED_POLL,
    };
}

/// A watch of a reading under a [`HoldRule`].
#[derive(Clone, Copy, Debug)]
pub struct HoldWatch {
    rule: HoldRule,
    /// The first reading of the current window, and when it was read.
    window: Option<(u64, Instant)>,
}

impl HoldWatch {
    /// A watch with no reading yet.
    pub fn new(rule: HoldRule) -> Self {
        HoldWatch { rule, window: None }
    }

    /// Takes a reading made at `now`; answers whether the reading held for the rule's time.
    pub fn observe(&mut self, bytes: u64, now: Instant) -> bool {
        match self.window {
            Some((first, since)) if bytes.abs_diff(first) <= self.rule.band => {
                now.saturating_duration_since(since) >= self.rule.hold
            }
            _ => {
                self.window = Some((bytes, now));
                false
            }
        }
    }
}

/// Reads `sample` every `rule.poll` until it holds, or until `deadline`; answers the reading
/// that held. A reading that fails, or a deadline that passes, answers `not_applied`.
pub fn wait_until_held(
    mut sample: impl FnMut() -> io::Result<u64>,
    rule: HoldRule,
    deadline: Instant,
) -> Result<u64, DriverError> {
    let mut watch = HoldWatch::new(rule);
    loop {
        let bytes =
            sample().map_err(|error| DriverError::io(OPERATION, Disposition::NotApplied, error))?;
        let now = Instant::now();
        if watch.observe(bytes, now) {
            return Ok(bytes);
        }
        if now >= deadline {
            return Err(DriverError::failed(
                OPERATION,
                Disposition::NotApplied,
                format!(
                    "the VMM's anonymous memory did not hold within {} MiB for {} ms by the deadline",
                    rule.band >> 20,
                    rule.hold.as_millis()
                ),
            ));
        }
        std::thread::sleep(rule.poll.min(deadline.saturating_duration_since(now)));
    }
}

#[cfg(test)]
#[path = "shed.test.rs"]
mod tests;
