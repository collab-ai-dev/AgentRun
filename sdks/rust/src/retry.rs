//! When a failed attempt is tried again, and after how long.
//!
//! Only a retryable answer is retried, after the wait it advises (`retry_after_ms` in its body,
//! else `Retry-After`), or after a backoff where it advises none. A failure before the request
//! left the client is retried for every call; a failure after it left is retried only for a call
//! whose repeat cannot do a second thing (a read, a keyed mutation, a content-idempotent `PUT`, a
//! ticket issue). A create carries no key: it is never repeated once it may have been sent.

use std::time::Duration;

use agentrun_error::ErrorBody;
use http::HeaderMap;

/// How a call is retried.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RetryPolicy {
    /// Attempts in all, the first included; at least 1.
    pub max_attempts: u32,
    /// The backoff before the first retry where the answer advises no wait.
    pub initial_backoff: Duration,
    /// The longest backoff.
    pub max_backoff: Duration,
    /// The longest advised wait the client honors; an answer that advises a longer one is
    /// returned to the caller instead.
    pub max_retry_after: Duration,
}

impl RetryPolicy {
    /// No retry: every failure is returned at once.
    pub const NONE: RetryPolicy = RetryPolicy {
        max_attempts: 1,
        initial_backoff: Duration::ZERO,
        max_backoff: Duration::ZERO,
        max_retry_after: Duration::ZERO,
    };

    /// The backoff before retry number `retry` (from 1), before jitter: doubling from the
    /// initial backoff up to the maximum.
    pub fn backoff(&self, retry: u32) -> Duration {
        let shift = retry.saturating_sub(1).min(20);
        self.initial_backoff
            .saturating_mul(1u32 << shift)
            .min(self.max_backoff)
    }
}

impl Default for RetryPolicy {
    fn default() -> Self {
        RetryPolicy {
            max_attempts: 4,
            initial_backoff: Duration::from_millis(200),
            max_backoff: Duration::from_secs(5),
            max_retry_after: Duration::from_secs(60),
        }
    }
}

/// Whether a repeat of a call that may have reached the server is safe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Replay {
    /// A repeat does nothing a second time: a read, a keyed mutation, a content-idempotent
    /// `PUT`, a ticket issue.
    Safe,
    /// A repeat may do the thing again (a create): retried only when the request surely did not
    /// reach a handler, or when the server answered that it may be retried.
    Unsent,
}

/// How an attempt failed.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Failure<'a> {
    /// The server answered an error status.
    Answer {
        status: u16,
        body: Option<&'a ErrorBody>,
        retry_after: Option<Duration>,
    },
    /// No connection was made: the request never left the client.
    Connect,
    /// The request may have left the client: a reset, a timeout, a body cut short.
    Sent,
}

/// What to do after a failed attempt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
    /// Try again after this wait.
    Retry(Duration),
    /// Return the failure.
    Stop,
}

/// The wait an error answer advises: its body's `retry_after_ms`, else its `Retry-After`
/// header in whole seconds.
pub(crate) fn advised_wait(body: Option<&ErrorBody>, headers: &HeaderMap) -> Option<Duration> {
    if let Some(ms) = body.and_then(|body| body.retry_after_ms) {
        return Some(Duration::from_millis(ms));
    }
    headers
        .get(http::header::RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .and_then(|text| text.trim().parse::<u64>().ok())
        .map(Duration::from_secs)
}

/// The jittered wait for retry number `retry`: a random point in the upper half of the backoff.
fn jittered(policy: &RetryPolicy, retry: u32, random: u64) -> Duration {
    let full = policy.backoff(retry);
    let half = full / 2;
    let span = u64::try_from((full - half).as_micros()).unwrap_or(u64::MAX);
    let extra = if span == 0 { 0 } else { random % (span + 1) };
    half + Duration::from_micros(extra)
}

/// Judges failed attempt number `attempt` (from 1): retry after a wait, or stop. `random` is a
/// uniformly random value for the backoff's jitter.
pub(crate) fn judge(
    policy: &RetryPolicy,
    replay: Replay,
    attempt: u32,
    failure: Failure<'_>,
    random: u64,
) -> Verdict {
    if attempt >= policy.max_attempts {
        return Verdict::Stop;
    }
    match failure {
        Failure::Answer {
            status,
            body,
            retry_after,
        } => {
            let retryable = match body {
                Some(body) => body.retryable,
                // An answer without an error body comes from something in front of the server;
                // only its unavailability is passing, and only a safe call is repeated.
                None => status == 429 || (matches!(status, 502..=504) && replay == Replay::Safe),
            };
            if !retryable {
                return Verdict::Stop;
            }
            match retry_after {
                Some(wait) if wait > policy.max_retry_after => Verdict::Stop,
                Some(wait) => Verdict::Retry(wait),
                None => Verdict::Retry(jittered(policy, attempt, random)),
            }
        }
        Failure::Connect => Verdict::Retry(jittered(policy, attempt, random)),
        Failure::Sent => match replay {
            Replay::Safe => Verdict::Retry(jittered(policy, attempt, random)),
            Replay::Unsent => Verdict::Stop,
        },
    }
}

#[cfg(test)]
#[path = "retry.test.rs"]
mod tests;
