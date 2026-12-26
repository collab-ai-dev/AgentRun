//! The time a ticket or forwarded metadata is judged by.

use std::time::{SystemTime, UNIX_EPOCH};

/// Now, in Unix seconds. A clock that stands before 1970 answers the largest time there is: every
/// ticket is then expired and all metadata out of its window, where a small one would let every
/// expired ticket pass.
pub fn now_secs() -> i64 {
    secs(SystemTime::now())
}

fn secs(time: SystemTime) -> i64 {
    time.duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|since| i64::try_from(since.as_secs()).ok())
        .unwrap_or(i64::MAX)
}

#[cfg(test)]
#[path = "clock.test.rs"]
mod tests;
