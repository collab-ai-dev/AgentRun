//! The dial of a guest as a request pays for it: one bound for the connection and for what the
//! guest's forwarder says together, counted once by what became of it.

use std::future::Future;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;

use agentrun_guest_wire::ForwardRefusal;
use agentrun_identity::SandboxId;
use tokio::time::{Instant, timeout_at};

use crate::guest::{DialCause, DialFailure};
use crate::metrics::{DialKind, DialOutcome, ForwardOutcome, GuestDialed, METRICS};
use crate::refusal::{Refusal, RefusalReason};

/// The second in which a failed dial was last told in the log.
static TOLD: AtomicI64 = AtomicI64::new(0);

/// One dial under way.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Dialing {
    kind: DialKind,
    sandbox: SandboxId,
    started: Instant,
    /// When the dial and the forwarder's answer end, however far they are.
    pub(crate) deadline: Instant,
}

impl Dialing {
    /// A dial of `sandbox`'s guest, which has `bound` for all of it.
    pub(crate) fn begin(kind: DialKind, sandbox: SandboxId, bound: Duration) -> Self {
        let started = Instant::now();
        Dialing {
            kind,
            sandbox,
            started,
            deadline: started + bound,
        }
    }

    /// What `dial` answers within the bound.
    pub(crate) async fn within<S>(
        &self,
        dial: impl Future<Output = Result<S, DialFailure>>,
    ) -> Result<S, Refusal> {
        let answer = timeout_at(self.deadline, dial).await;
        answer
            .unwrap_or_else(|_| {
                let said = "the VMM did not answer in time";
                Err(DialFailure::new(DialCause::TimedOut, said))
            })
            .map_err(|failure| self.unreached(&failure))
    }

    fn dialed(&self, outcome: DialOutcome) {
        let labels = GuestDialed {
            kind: self.kind,
            outcome,
        };
        METRICS.guest_dials_total.with(labels).inc();
    }

    fn took(&self) {
        METRICS
            .guest_dial_seconds
            .with(self.kind)
            .observe_duration(self.started.elapsed());
    }

    /// The guest's agent, or its forwarder, has the connection.
    pub(crate) fn reached(&self) {
        self.dialed(DialOutcome::Ok);
        if self.kind == DialKind::Agent {
            self.took();
        }
    }

    /// The guest was not reached: the refusal of the request.
    pub(crate) fn unreached(&self, failure: &DialFailure) -> Refusal {
        self.dialed(match failure.cause {
            DialCause::NoSocket => DialOutcome::NoSocket,
            DialCause::Refused => DialOutcome::Refused,
            DialCause::Closed => DialOutcome::Closed,
            DialCause::TimedOut => DialOutcome::Timeout,
        });
        let now = crate::clock::unix_secs();
        let (sandbox, kind, cause) = (self.sandbox, self.kind, failure.cause);
        if TOLD.swap(now, Ordering::Relaxed) == now {
            tracing::debug!(%sandbox, ?kind, ?cause, error = %failure, "a dial of a guest failed");
        } else {
            tracing::info!(%sandbox, ?kind, ?cause, error = %failure, "a dial of a guest failed");
        }
        Refusal::unavailable(RefusalReason::Guest, "the guest's agent cannot be reached")
    }

    fn forward(&self, outcome: ForwardOutcome) {
        METRICS.guest_forwards_total.with(outcome).inc();
    }

    /// The guest's port took the connection.
    pub(crate) fn opened(&self) {
        self.forward(ForwardOutcome::Ok);
        self.took();
    }

    /// The forwarder said nothing that tells what became of the port.
    pub(crate) fn unanswered(&self) {
        self.forward(ForwardOutcome::NoAnswer);
    }

    /// The forwarder refused: the guest's port got nothing.
    pub(crate) fn refused(&self, refusal: ForwardRefusal) -> Refusal {
        self.forward(match refusal {
            ForwardRefusal::GuestPortRefused => ForwardOutcome::Refused,
            ForwardRefusal::GuestPortTimeout => ForwardOutcome::Timeout,
            ForwardRefusal::GuestPortUnreachable => ForwardOutcome::Unreachable,
            ForwardRefusal::GuestPortUnavailable => ForwardOutcome::Unavailable,
            ForwardRefusal::ForwardExhausted => ForwardOutcome::Exhausted,
            ForwardRefusal::InvalidPrelude => ForwardOutcome::Invalid,
        });
        Refusal::forward(refusal)
    }
}
