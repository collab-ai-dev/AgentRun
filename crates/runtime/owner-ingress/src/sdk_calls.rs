//! What became of each call to the SDK daemon's port, and how long the way to the daemon took.
//!
//! A call is told of once, at the head of its answer or where it is refused; a command runs as long as it
//! runs, so no body is timed. What a refusal means is the step it met: each step names it before it begins.

use agentrun_error::DataPlaneCode;
use agentrun_guest_wire::boot::SDK_PORT;
use agentrun_metrics::LabelSet;
use http::Response;
use tokio::time::Instant;

use crate::metrics::METRICS;
use crate::refusal::{Answer, Refusal};
use crate::request::Target;

/// The upper bounds of the buckets of a call's time, in seconds.
pub const SDK_EDGES: [f64; 14] = [
    0.000_5, 0.001, 0.002_5, 0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 10.0, 60.0,
];

/// How a call to the SDK daemon's port ended here.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "outcome")]
pub enum SdkOutcome {
    /// The daemon answered it, with whatever status.
    Answered,
    /// Its ticket was missing, wrong or over.
    RefusedTicket,
    /// The sandbox is not at this node, or the node does not know yet: the public ingress asks another.
    NotHere,
    /// The call is none that the route admits, its sandbox takes none as it is, or a bound is reached.
    RefusedCall,
    /// The daemon was starting, for longer than a call waits.
    Closed,
    /// The paused sandbox did not wake, or may not.
    WakeFailed,
    /// The guest's agent or the daemon's port took no connection.
    DialFailed,
    /// The daemon had the call, or may have had it, and gave no whole answer's head.
    GuestFailed,
    /// Its client left before the answer.
    ClientLeft,
}

/// Whose part of a call's time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "part")]
pub enum SdkPart {
    /// From the call's head to its first byte on the way into the guest.
    Owner,
    /// From there to the head of the answer.
    Daemon,
}

/// Whether the call woke its sandbox: a resume takes many times what a call does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "woke")]
pub enum Woke {
    /// It did.
    Yes,
    /// The sandbox ran.
    No,
}

/// The labels of a call's time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
pub struct SdkTime {
    pub part: SdkPart,
    pub woke: Woke,
}

/// A call under way. Dropped before it is told of, its client left.
#[derive(Debug)]
pub(crate) struct SdkCall {
    /// Whether it is one to the daemon's port: any other is not told of.
    is_sdk: bool,
    began: Instant,
    /// What a refusal of the step under way means.
    step: SdkOutcome,
    woke: Woke,
    sent: Option<Instant>,
}

impl SdkCall {
    pub(crate) fn begin(target: &Target) -> Self {
        SdkCall {
            is_sdk: matches!(target, Target::Internal { port, .. } if *port == SDK_PORT),
            began: Instant::now(),
            step: SdkOutcome::RefusedTicket,
            woke: Woke::No,
            sent: None,
        }
    }

    /// Begins a step whose refusal means `failed`.
    pub(crate) fn step(&mut self, failed: SdkOutcome) {
        self.step = failed;
    }

    /// The call wakes its sandbox.
    pub(crate) fn wakes(&mut self) {
        self.woke = Woke::Yes;
    }

    /// Its first byte goes into the guest now.
    pub(crate) fn sent(&mut self) {
        self.sent = Some(Instant::now());
    }

    /// Tells how it ended.
    pub(crate) fn ended<B>(mut self, answered: &Result<Response<B>, Refusal>) {
        if !std::mem::take(&mut self.is_sdk) {
            return;
        }
        let outcome = self.outcome(answered);
        METRICS.sdk_calls_total.with(outcome).inc();
        let Some(sent) = self.sent.filter(|_| outcome == SdkOutcome::Answered) else {
            return;
        };
        let woke = self.woke;
        for (part, took) in [
            (SdkPart::Owner, sent.duration_since(self.began)),
            (SdkPart::Daemon, sent.elapsed()),
        ] {
            METRICS
                .sdk_call_seconds
                .with(SdkTime { part, woke })
                .observe_duration(took);
        }
    }
}

impl SdkCall {
    fn outcome<B>(&self, answered: &Result<Response<B>, Refusal>) -> SdkOutcome {
        match answered {
            Ok(_) => SdkOutcome::Answered,
            Err(refusal) => match refusal.answer() {
                Answer::NotHere => SdkOutcome::NotHere,
                Answer::Code(DataPlaneCode::RouteClosed) => SdkOutcome::Closed,
                Answer::Code(_) => self.step,
            },
        }
    }
}

impl Drop for SdkCall {
    fn drop(&mut self) {
        if self.is_sdk {
            METRICS.sdk_calls_total.with(SdkOutcome::ClientLeft).inc();
        }
    }
}

#[cfg(test)]
#[path = "sdk_calls.test.rs"]
mod tests;
