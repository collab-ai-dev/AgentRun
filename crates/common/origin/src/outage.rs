//! Whether the origin answers at all, as every request of its client saw it.
//!
//! Each read of an origin that is down retries for itself, so a node with a thousand cold readers
//! would send the origin a thousand requests at each step of their backoff, and most of all in the
//! moment it comes back. This state is what they share. It counts requests that failed "not now"
//! with no answer between them; [`FAILURES`] of them over [`FOR_AT_LEAST`] mean the origin is down.
//! Any answer that is no such failure, a `403` or a `404` too, shows that it works.
//!
//! While it is down a reader asks for its [`Outage::turn`] before it takes a place for its request:
//! one reader in [`TRY_EVERY`] goes and tries the origin with the request it has anyway, the others
//! wait, and the first answer lets all of them go, spread over [`SPREAD`]. The state only delays:
//! it fails no request, and each waits no longer than its own deadline.

use std::time::Duration;

use parking_lot::Mutex;
use tokio::sync::Notify;
use tokio::time::Instant;

use crate::metrics::METRICS;

/// The failures in a row that may mean the origin is down.
pub const FAILURES: u32 = 20;
/// The time from the first of them: many readers count twenty failures in any hiccup.
pub const FOR_AT_LEAST: Duration = Duration::from_secs(1);
/// How often one reader tries an origin that is down.
pub const TRY_EVERY: Duration = Duration::from_secs(1);
/// The time over which the readers go that waited for the origin.
pub const SPREAD: Duration = Duration::from_millis(200);

#[derive(Debug, Default)]
struct State {
    failures: u32,
    first: Option<Instant>,
    /// When the origin was found down, and when the next reader may try it.
    down: Option<(Instant, Instant)>,
    /// The readers that waited: each goes in its own part of the spread.
    waited: u32,
}

/// The state of one origin.
#[derive(Debug, Default)]
pub struct Outage {
    state: Mutex<State>,
    ended: Notify,
}

impl Outage {
    /// Whether the origin is down.
    pub fn is_down(&self) -> bool {
        self.state.lock().down.is_some()
    }

    /// The origin answered: what it said does not matter here.
    pub fn answered(&self) {
        let mut state = self.state.lock();
        state.failures = 0;
        state.first = None;
        let Some((since, _)) = state.down.take() else {
            return;
        };
        let waited = std::mem::take(&mut state.waited);
        drop(state);
        METRICS.down.dec();
        tracing::info!(after = ?since.elapsed(), waited, "the origin answers again");
        self.ended.notify_waiters();
    }

    /// A request failed "not now".
    pub fn failed(&self) {
        let now = Instant::now();
        let mut state = self.state.lock();
        state.failures = state.failures.saturating_add(1);
        let first = *state.first.get_or_insert(now);
        let is_down =
            state.failures >= FAILURES && now.saturating_duration_since(first) >= FOR_AT_LEAST;
        if is_down && state.down.is_none() {
            state.down = Some((now, now + TRY_EVERY));
            let failures = state.failures;
            drop(state);
            METRICS.down.inc();
            METRICS.outages_total.inc();
            tracing::warn!(
                failures,
                "the origin is down: its readers wait and one tries it each second"
            );
        }
    }

    /// Waits until the caller may ask the origin: not at all while it works; while it is down,
    /// until it is this caller's turn to try it, or until it answered another.
    pub async fn turn(&self) {
        loop {
            let ended = self.ended.notified();
            tokio::pin!(ended);
            ended.as_mut().enable();
            let (until, place) = {
                let mut state = self.state.lock();
                let Some((_, next)) = &mut state.down else {
                    return;
                };
                let now = Instant::now();
                if now >= *next {
                    *next = now + TRY_EVERY;
                    return;
                }
                let until = *next;
                state.waited = state.waited.saturating_add(1);
                (until, state.waited)
            };
            tokio::select! {
                () = tokio::time::sleep_until(until) => {}
                () = &mut ended => {
                    // Sixteen steps: enough to keep the first moment from getting all of them.
                    tokio::time::sleep(SPREAD * (place % 16) / 16).await;
                    return;
                }
            }
        }
    }
}

/// A request that is under way: one its caller drops at its deadline failed too, though nobody was
/// left to say so.
pub(crate) struct Asked<'a> {
    outage: &'a Outage,
    deadline: Instant,
    settled: bool,
}

impl<'a> Asked<'a> {
    pub(crate) fn new(outage: &'a Outage, deadline: Instant) -> Self {
        Asked {
            outage,
            deadline,
            settled: false,
        }
    }

    pub(crate) fn settle(mut self, answered: bool) {
        self.settled = true;
        if answered {
            self.outage.answered();
        } else {
            self.outage.failed();
        }
    }

    /// The request was never sent.
    pub(crate) fn unsent(mut self) {
        self.settled = true;
    }
}

impl Drop for Asked<'_> {
    fn drop(&mut self) {
        // The request that another one overtook is dropped sooner, and says nothing.
        let late = Instant::now() + Duration::from_millis(5) >= self.deadline;
        if !self.settled && late {
            self.outage.failed();
        }
    }
}

#[cfg(test)]
#[path = "outage.test.rs"]
mod tests;
