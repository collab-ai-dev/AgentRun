//! How the sentries of this node's sandboxes ended.
//!
//! A sentry that ends takes every process of its sandbox with it, the SDK daemon too, whose exit
//! says how: the node watches that exit in every sandbox that runs the daemon, whether or not its
//! create asked for diagnostics. Each end is counted by its kind and logged. A panic is logged with
//! its place in the sentry's code, never with its message, and one at the place of another
//! sandbox's within the hour is counted apart: that is a defect that tenants meet, and no longer
//! one sandbox's bad luck.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use agentrun_guest_wire::operations::{ExecResult, SentryEndKind};
use agentrun_identity::SandboxId;
use parking_lot::Mutex;

use crate::metrics::{METRICS, SentryEndLabel};

/// How long a panic is compared with later ones.
const COMPARED_FOR: Duration = Duration::from_secs(3600);
/// The panics kept, the newest.
const KEPT: usize = 256;

static PANICS: Panics = Panics::new();

#[derive(Debug)]
struct Panic {
    at: Instant,
    place: String,
    sandbox: SandboxId,
}

/// The panics of the last hour.
#[derive(Debug)]
struct Panics(Mutex<VecDeque<Panic>>);

impl Panics {
    const fn new() -> Panics {
        Panics(Mutex::new(VecDeque::new()))
    }

    /// A sentry of `sandbox` panicked at `place`; whether another sandbox's did within the hour.
    fn add(&self, place: &str, sandbox: SandboxId, at: Instant) -> bool {
        let mut panics = self.0.lock();
        panics.retain(|panic| at.saturating_duration_since(panic.at) < COMPARED_FOR);
        let is_again =
            (panics.iter()).any(|panic| panic.place == place && panic.sandbox != sandbox);
        if panics.len() == KEPT {
            panics.pop_front();
        }
        panics.push_back(Panic {
            at,
            place: place.to_owned(),
            sandbox,
        });
        is_again
    }
}

/// The SDK daemon of `sandbox` ended as `result`: where the end of its sentry was the cause, that
/// is counted and logged.
pub(crate) fn note(sandbox: SandboxId, result: &ExecResult) {
    let Some(end) = &result.sentry_end else {
        return;
    };
    METRICS.sentry_ends_total.with(label(end.kind)).inc();
    let Some(place) = &end.panicked_at else {
        tracing::error!(%sandbox, kind = %end.kind, "a sandbox's sentry ended and took its processes with it");
        return;
    };
    let is_again = PANICS.add(place, sandbox, Instant::now());
    if is_again {
        METRICS.sentry_panics_again_total.inc();
    }
    // The guest says it: written so that it cannot break the line.
    tracing::error!(%sandbox, kind = %end.kind, place = ?place, again = is_again, "a sandbox's sentry panicked and took its processes with it");
}

fn label(kind: SentryEndKind) -> SentryEndLabel {
    match kind {
        SentryEndKind::Panic => SentryEndLabel::Panic,
        SentryEndKind::RefusedCall => SentryEndLabel::RefusedCall,
        SentryEndKind::Fault => SentryEndLabel::Fault,
        SentryEndKind::Killed => SentryEndLabel::Killed,
        SentryEndKind::Stopped => SentryEndLabel::Stopped,
        SentryEndKind::Exit => SentryEndLabel::Exit,
    }
}

#[cfg(test)]
#[path = "sentry_ends.test.rs"]
mod tests;
