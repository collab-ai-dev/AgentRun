//! What a `401` or a `403` is about. Stores answer the same two statuses for a credential that is
//! over, for an object that the credential may not read (or that does not exist, where the key may
//! not list), and for a clock that is wrong; only the first is repaired by a fresh credential.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

use agentrun_metrics::LabelSet;

use crate::parse_http_date;

/// How often a wrong clock is named in the log.
const CLOCK_EVERY: Duration = Duration::from_secs(60);

/// What the origin refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
pub enum Refusal {
    /// The credential: a fresh one may be taken.
    Credential,
    /// This object, to this credential: another one of the same source is refused too.
    Object,
    /// The request's date: this host's clock, or the origin's, is wrong.
    Clock,
    /// It does not say.
    Unknown,
}

impl Refusal {
    /// What an answer of `status` with the error `code` refuses; none where it is no refusal.
    pub fn of(status: u16, code: Option<&str>) -> Option<Refusal> {
        if !matches!(status, 401 | 403) {
            return None;
        }
        Some(match code {
            Some("RequestTimeTooSkewed" | "RequestInTheFuture") => Refusal::Clock,
            Some(
                "ExpiredToken"
                | "ExpiredTokenException"
                | "TokenRefreshRequired"
                | "InvalidAccessKeyId"
                | "InvalidToken"
                | "InvalidClientTokenId"
                | "SignatureDoesNotMatch",
            ) => Refusal::Credential,
            Some("AccessDenied" | "AllAccessDisabled" | "InvalidObjectState") => Refusal::Object,
            _ if status == 401 => Refusal::Credential,
            _ => Refusal::Unknown,
        })
    }
}

/// Names both clocks in the log, at most once a minute: `date` is the answer's `Date`.
pub(crate) fn name_the_clocks(date: Option<&str>) {
    static NAMED: AtomicU64 = AtomicU64::new(0);
    let now = SystemTime::now();
    let secs = |at: SystemTime| {
        at.duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |since| since.as_secs())
    };
    let named = NAMED.load(Ordering::Relaxed);
    let is_due = named == 0 || secs(now).abs_diff(named) >= CLOCK_EVERY.as_secs();
    let takes_it =
        || NAMED.compare_exchange(named, secs(now), Ordering::Relaxed, Ordering::Relaxed);
    if is_due && takes_it().is_ok() {
        let theirs = date.and_then(parse_http_date).map(secs);
        tracing::error!(
            host_unix_secs = secs(now),
            origin_unix_secs = theirs,
            "the origin refuses requests for their date: one of the two clocks is wrong"
        );
    }
}

#[cfg(test)]
#[path = "refusal.test.rs"]
mod tests;
