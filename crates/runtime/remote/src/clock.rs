//! Time as the remote channel states it: wall-clock Unix milliseconds, since the two processes
//! share no monotonic clock.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tokio::time::Instant;

/// The furthest ahead a reader takes a caller's deadline.
pub const MAX_DEADLINE_AHEAD: Duration = Duration::from_secs(24 * 3600);

/// The time now, in milliseconds since the epoch.
pub fn unix_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// The time now, in seconds since the epoch.
pub fn unix_secs() -> u64 {
    unix_millis() / 1000
}

/// A caller's deadline on this process's clock: `None` where it already passed; one further
/// than [`MAX_DEADLINE_AHEAD`] is clamped to it.
pub fn deadline_at(unix_millis_deadline: u64, now_unix_millis: u64) -> Option<Instant> {
    let left = unix_millis_deadline.checked_sub(now_unix_millis)?;
    if left == 0 {
        return None;
    }
    let left = Duration::from_millis(left).min(MAX_DEADLINE_AHEAD);
    Some(Instant::now() + left)
}

/// [`deadline_at`] against the clock now.
pub fn deadline(unix_millis_deadline: u64) -> Option<Instant> {
    deadline_at(unix_millis_deadline, unix_millis())
}

#[cfg(test)]
#[path = "clock.test.rs"]
mod tests;
