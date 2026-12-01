//! Repeated failures and repeated errors: logged once, then reminded with a count.

use std::fmt;
use std::time::{Duration, Instant};

use parking_lot::Mutex;

/// What a [`FailureTracker`] says of one failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailureNote {
    /// The first failure of an incident: log it.
    First,
    /// A period has passed since the last line: log a reminder with the count so far.
    Reminder {
        /// Failures in this incident so far, this one included.
        failures: u64,
        /// Time since the incident's first failure.
        lasted: Duration,
    },
    /// Logged recently: say nothing.
    Quiet,
}

/// The end of an incident.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Recovery {
    /// Failures in the incident.
    pub failures: u64,
    /// Time from the incident's first failure to the success that ended it.
    pub lasted: Duration,
}

#[derive(Clone, Copy, Debug)]
struct Incident {
    since: Instant,
    last_line: Instant,
    failures: u64,
}

/// A failure that repeats (a watch, a refresh, a connection) is logged at its first occurrence,
/// then once a period with the count, and when it recovers with the count of the incident.
pub struct FailureTracker {
    what: &'static str,
    period: Duration,
    incident: Mutex<Option<Incident>>,
}

impl FailureTracker {
    /// A tracker of `what`, reminding every `period`.
    pub const fn new(what: &'static str, period: Duration) -> Self {
        Self {
            what,
            period,
            incident: Mutex::new(None),
        }
    }

    /// Notes a failure at `now` and says what to log.
    pub fn note_failure(&self, now: Instant) -> FailureNote {
        let mut incident = self.incident.lock();
        match incident.as_mut() {
            None => {
                *incident = Some(Incident {
                    since: now,
                    last_line: now,
                    failures: 1,
                });
                FailureNote::First
            }
            Some(open) => {
                open.failures = open.failures.saturating_add(1);
                if now.saturating_duration_since(open.last_line) >= self.period {
                    open.last_line = now;
                    FailureNote::Reminder {
                        failures: open.failures,
                        lasted: now.saturating_duration_since(open.since),
                    }
                } else {
                    FailureNote::Quiet
                }
            }
        }
    }

    /// Notes a success at `now`: the incident it ends, if one was open.
    pub fn note_success(&self, now: Instant) -> Option<Recovery> {
        self.incident.lock().take().map(|incident| Recovery {
            failures: incident.failures,
            lasted: now.saturating_duration_since(incident.since),
        })
    }

    /// Whether an incident is open.
    pub fn failing(&self) -> bool {
        self.incident.lock().is_some()
    }

    /// Notes a failure now and logs what it says, with `error`.
    pub fn failure(&self, error: &dyn fmt::Display) {
        match self.note_failure(Instant::now()) {
            FailureNote::First => {
                tracing::warn!(what = self.what, error = %error, "failing");
            }
            FailureNote::Reminder { failures, lasted } => {
                tracing::warn!(
                    what = self.what,
                    error = %error,
                    failures,
                    lasted_secs = lasted.as_secs(),
                    "still failing"
                );
            }
            FailureNote::Quiet => {}
        }
    }

    /// Notes a success now and logs the incident it ends, if any.
    pub fn success(&self) {
        if let Some(recovery) = self.note_success(Instant::now()) {
            tracing::info!(
                what = self.what,
                failures = recovery.failures,
                lasted_secs = recovery.lasted.as_secs(),
                "recovered"
            );
        }
    }
}

impl fmt::Debug for FailureTracker {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FailureTracker")
            .field("what", &self.what)
            .field("period", &self.period)
            .field("failing", &self.failing())
            .finish()
    }
}

/// A repeated error logs once per interval, with the count of those it held back.
pub struct LogRate {
    interval: Duration,
    state: Mutex<RateState>,
}

#[derive(Clone, Copy, Debug)]
struct RateState {
    last: Option<Instant>,
    held_back: u64,
}

impl LogRate {
    /// One line per `interval`.
    pub const fn new(interval: Duration) -> Self {
        Self {
            interval,
            state: Mutex::new(RateState {
                last: None,
                held_back: 0,
            }),
        }
    }

    /// Whether an error at `now` is logged: `Some(n)` with the `n` errors held back since the
    /// last line, or `None` to hold this one back.
    pub fn admit(&self, now: Instant) -> Option<u64> {
        let mut state = self.state.lock();
        let due = state
            .last
            .is_none_or(|last| now.saturating_duration_since(last) >= self.interval);
        if due {
            state.last = Some(now);
            Some(std::mem::take(&mut state.held_back))
        } else {
            state.held_back = state.held_back.saturating_add(1);
            None
        }
    }
}

impl fmt::Debug for LogRate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LogRate")
            .field("interval", &self.interval)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
#[path = "failure.test.rs"]
mod tests;
