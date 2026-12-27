//! Which SDK calls the E2B facade, and what it asks that nothing serves: the first signs of a client that this
//! deployment is not qualified with.

use std::fmt::Write as _;
use std::time::Duration;

use agentrun_metrics::LabelSet;
use axum::http::{HeaderMap, Method, header};
use parking_lot::Mutex;
use tokio::time::Instant;

use crate::metrics::REPLICA_METRICS;

/// The most lines about unserved calls in a [`MINUTE`], of the whole process: a line for each path would
/// need a table that callers can fill.
const LINES_PER_MINUTE: u32 = 10;
const MINUTE: Duration = Duration::from_secs(60);

/// The most segments of a path that a line shows, and the longest that it shows as it is.
const SEGMENTS_MAX: usize = 8;
const WORD_MAX: usize = 24;

/// The most bytes of a user agent that is looked at.
const AGENT_MAX: usize = 256;

/// The first release whose creates and connects go to paths of their own.
const V2_ROUTES: (u32, u32) = (2, 51);

/// The language of an SDK.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "lang")]
pub enum SdkLang {
    /// The Python SDK.
    Python,
    /// The JavaScript SDK.
    Js,
    /// No SDK that says so.
    Other,
}

/// The release of an SDK, as far as it makes a difference to the facade.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "release")]
pub enum SdkRelease {
    /// It creates and connects by the first paths.
    #[label(value = "before_2_51")]
    Before251,
    /// It creates and connects by the second paths, or may.
    #[label(value = "from_2_51")]
    From251,
    /// It does not say, or says what no release is called.
    Other,
}

/// The SDK of a call, as its user agent names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
pub struct Sdk {
    pub lang: SdkLang,
    pub release: SdkRelease,
}

impl Sdk {
    /// The SDK that `headers` name.
    pub fn of(headers: &HeaderMap) -> Self {
        const NONE: Sdk = Sdk {
            lang: SdkLang::Other,
            release: SdkRelease::Other,
        };
        let agent = headers
            .get(header::USER_AGENT)
            .filter(|agent| agent.len() <= AGENT_MAX)
            .and_then(|agent| agent.to_str().ok())
            .and_then(|agent| agent.split_ascii_whitespace().next())
            .and_then(|agent| agent.split_once('/'));
        let (lang, version) = match agent {
            Some(("e2b-python-sdk", version)) => (SdkLang::Python, version),
            Some(("e2b-js-sdk", version)) => (SdkLang::Js, version),
            _ => return NONE,
        };
        let mut numbers = version.split('.').map(|n| n.parse::<u32>().ok());
        let release = match (numbers.next().flatten(), numbers.next().flatten()) {
            (Some(major), Some(minor)) if (major, minor) < V2_ROUTES => SdkRelease::Before251,
            (Some(_), Some(_)) => SdkRelease::From251,
            _ => SdkRelease::Other,
        };
        Sdk { lang, release }
    }
}

/// The lines about unserved calls in the minute under way.
#[derive(Debug)]
struct Lines {
    began: Option<Instant>,
    written: u32,
    held_back: u64,
}

impl Lines {
    /// Takes a line: how many were held back before it; none where it is held back too.
    fn take(&mut self, now: Instant) -> Option<u64> {
        if self
            .began
            .is_none_or(|began| now.duration_since(began) >= MINUTE)
        {
            self.began = Some(now);
            self.written = 0;
        }
        if self.written >= LINES_PER_MINUTE {
            self.held_back += 1;
            return None;
        }
        self.written += 1;
        Some(std::mem::take(&mut self.held_back))
    }
}

static LINES: Mutex<Lines> = Mutex::new(Lines {
    began: None,
    written: 0,
    held_back: 0,
});

/// Counts a call of the facade by its SDK.
pub fn counts(headers: &HeaderMap) -> Sdk {
    let sdk = Sdk::of(headers);
    REPLICA_METRICS.e2b_sdk_requests_total.with(sdk).inc();
    sdk
}

/// Tells of a call that no route of the facade serves: `path` without what names a resource of its caller.
pub fn is_unserved(sdk: Sdk, method: &Method, path: &str) {
    let Some(held_back) = LINES.lock().take(Instant::now()) else {
        return;
    };
    tracing::info!(
        method = %method.as_str().chars().take(WORD_MAX).collect::<String>(),
        path = pattern(path),
        ?sdk,
        held_back = (held_back > 0).then_some(held_back),
        "a call through the E2B facade that this deployment does not serve"
    );
}

/// `path` with everything replaced that may name a resource: what is left are words, and the versions.
fn pattern(path: &str) -> String {
    let mut shown = String::new();
    let mut segments = path.split('/').filter(|segment| !segment.is_empty());
    for segment in segments.by_ref().take(SEGMENTS_MAX) {
        let is_word = segment.len() <= WORD_MAX
            && segment
                .bytes()
                .all(|c| c.is_ascii_alphabetic() || c == b'-');
        let is_version = segment.len() == 2
            && segment.starts_with('v')
            && segment.ends_with(|c: char| c.is_ascii_digit());
        let kept = if is_word || is_version { segment } else { "{}" };
        let _ = write!(shown, "/{kept}");
    }
    if segments.next().is_some() {
        shown.push_str("/...");
    }
    shown
}

#[cfg(test)]
#[path = "sdk_calls.test.rs"]
mod tests;
