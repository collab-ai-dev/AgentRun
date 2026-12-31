//! The binding of a guest's agent that runs as a service of a system which booted itself. Such
//! an agent takes no work until the node told it, on the management port, which VM, sandbox and
//! network it serves: at a boot, and again after each restore, since a restored guest holds the
//! run of its capture.
//!
//! The node dials until the port answers, says a plain hello, and asks one thing. A refusal the
//! guest marks retryable is "not yet" (its network card is not there, its restore is not seen),
//! and the request is built and sent again on the same connection, soon at first and then every
//! 100 ms; any other refusal is an answer and ends the wait. Each request reads the node's clock as it is sent, because the guest sets
//! its own clock by it. A request may be sent twice: the guest compares it with the binding it
//! holds, and one it took already is answered the same.

use std::fmt;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use agentrun_guest_client::{Error as SessionError, GuestSession};
use agentrun_guest_wire::handshake::{MIN_RETRY_GAP, SERVICE_RETRY_GAP};
use agentrun_guest_wire::operations::{
    AgentRequest, AgentResponse, GuestNativeNetwork, ServiceBootstrap, ServiceResume,
};
use agentrun_guest_wire::transport::MANAGEMENT_PORT;
use agentrun_guest_wire::{Hello, IdempotencyKey};
use tokio::time::Instant;

use crate::error::{Error, NotAsSpecifiedSnafu, NotBoundSnafu};
use crate::link::AgentLink;

/// What a guest's service is bound to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServiceBinding {
    /// The VMM that runs the guest, which also names the request.
    pub instance_id: String,
    pub sandbox_id: String,
    /// The guest's network; none for a VM with no NIC, and for an adoption, which changes none.
    pub network: Option<GuestNativeNetwork>,
    pub start: ServiceStart,
}

/// How the guest came to run.
#[derive(Clone, PartialEq, Eq)]
pub enum ServiceStart {
    /// It booted, and its service holds no binding.
    Boot,
    /// It ran on while the node's process was replaced: its service answers only where it holds
    /// this very binding.
    Adopt,
    /// It was restored, and its service holds the run of its capture.
    Resume {
        tenancy: u64,
        generation: u64,
        /// The name of this restore, which the guest's `Ready` then says.
        restore_id: String,
        /// Randomness for the guest's kernel, drawn once for each restore.
        entropy: [u8; 32],
    },
}

impl fmt::Debug for ServiceStart {
    /// The entropy is left out: it is a secret of the guest.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ServiceStart::Boot => f.write_str("Boot"),
            ServiceStart::Adopt => f.write_str("Adopt"),
            ServiceStart::Resume {
                tenancy,
                generation,
                restore_id,
                ..
            } => f
                .debug_struct("Resume")
                .field("tenancy", tenancy)
                .field("generation", generation)
                .field("restore_id", restore_id)
                .finish_non_exhaustive(),
        }
    }
}

/// How a binding was spent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ServiceBound {
    /// The connections tried.
    pub connects: u32,
    /// Until the port answered.
    pub connect: Duration,
    /// The requests sent.
    pub sends: u32,
    /// From the first request to the answer.
    pub request: Duration,
}

impl ServiceBinding {
    /// The request as it is sent at `now`, in nanoseconds since the Unix epoch.
    fn request(&self, now: u64) -> AgentRequest {
        let bootstrap = |adopt, network| {
            AgentRequest::ServiceBootstrap(ServiceBootstrap {
                instance_id: self.instance_id.clone(),
                network,
                adopt,
                sandbox_id: self.sandbox_id.clone(),
                wall_clock_unix_nanos: now,
            })
        };
        match &self.start {
            ServiceStart::Boot => bootstrap(false, self.network.clone()),
            ServiceStart::Adopt => bootstrap(true, None),
            ServiceStart::Resume {
                tenancy,
                generation,
                restore_id,
                entropy,
            } => AgentRequest::ServiceResume(ServiceResume {
                instance_id: self.instance_id.clone(),
                sandbox_id: self.sandbox_id.clone(),
                tenancy: *tenancy,
                generation: *generation,
                restore_id: restore_id.clone(),
                wall_clock_unix_nanos: now,
                network: self.network.clone(),
                entropy: entropy.iter().map(|byte| format!("{byte:02x}")).collect(),
            }),
        }
    }

    /// Whether `response` binds the service to this very run.
    fn answered_by(&self, response: &AgentResponse) -> bool {
        match (&self.start, response) {
            (ServiceStart::Boot | ServiceStart::Adopt, AgentResponse::ServiceBootstrapped(to)) => {
                (&to.instance_id, &to.sandbox_id) == (&self.instance_id, &self.sandbox_id)
            }
            (
                ServiceStart::Resume {
                    tenancy,
                    generation,
                    restore_id,
                    ..
                },
                AgentResponse::ServiceResumed(to),
            ) => {
                (&to.instance_id, &to.sandbox_id) == (&self.instance_id, &self.sandbox_id)
                    && (to.tenancy, to.generation) == (*tenancy, *generation)
                    && to.restore_id == *restore_id
            }
            _ => false,
        }
    }

    /// The longest wait for one answer. A bootstrap that got none is sent again on a new
    /// connection, after a time in which a guest applies its network, which takes it seconds. A
    /// resume is waited for as long as its start has: a guest that is another sandbox's copy first
    /// takes the desktop access away that it was copied with.
    fn answer_bound(&self, attempt: Duration) -> Option<Duration> {
        match self.start {
            ServiceStart::Boot | ServiceStart::Adopt => Some(attempt * 3),
            ServiceStart::Resume { .. } => None,
        }
    }
}

/// The node's clock, in nanoseconds since the Unix epoch.
fn unix_nanos() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|since| u64::try_from(since.as_nanos()).ok())
        .unwrap_or(0)
}

impl AgentLink {
    /// Binds the guest's service to `binding`, on the management port, before `deadline`.
    pub async fn bind_service(
        &self,
        binding: &ServiceBinding,
        deadline: Instant,
    ) -> Result<ServiceBound, Error> {
        let start = Instant::now();
        let mut bound = ServiceBound::default();
        let mut first_send = None;
        let mut last = "the guest did not open its management port".to_owned();
        loop {
            bound.connects += 1;
            match self.greet(MANAGEMENT_PORT, &Hello::fresh(), deadline).await {
                Ok((session, _)) => {
                    if first_send.is_none() {
                        let now = Instant::now();
                        bound.connect = now - start;
                        first_send = Some(now);
                    }
                    let asked = self
                        .ask_binding(&session, binding, deadline, &mut bound.sends, &mut last)
                        .await;
                    session.close();
                    if asked? {
                        bound.request = first_send.map_or(Duration::ZERO, |at| at.elapsed());
                        return Ok(bound);
                    }
                }
                Err(error) if error.disqualifies() => return Err(error),
                Err(error) => {
                    tracing::trace!(connects = bound.connects, %error, "the management port has not answered yet");
                    if first_send.is_some() {
                        last = error.to_string();
                    }
                }
            }
            let now = Instant::now();
            if now >= deadline {
                return NotBoundSnafu {
                    sends: bound.sends,
                    last,
                }
                .fail();
            }
            tokio::time::sleep_until((now + self.gap(now - start)).min(deadline)).await;
        }
    }

    /// Asks for `binding` on `session` until the guest answers; false where the connection or an
    /// answer's bound ended first, with the reason in `last`.
    async fn ask_binding(
        &self,
        session: &GuestSession,
        binding: &ServiceBinding,
        deadline: Instant,
        sends: &mut u32,
        last: &mut String,
    ) -> Result<bool, Error> {
        let key = format!("bootstrap:{}", binding.instance_id);
        let Ok(key) = IdempotencyKey::try_from(key) else {
            return NotAsSpecifiedSnafu {
                reason: "its VMM's name is no key",
            }
            .fail();
        };
        let mut gap = MIN_RETRY_GAP;
        while Instant::now() < deadline {
            *sends += 1;
            let until = match binding.answer_bound(self.attempt_timeout()) {
                Some(bound) => deadline.min(Instant::now() + bound),
                None => deadline,
            };
            let request = binding.request(unix_nanos());
            let error = match session.request(key.clone(), request, until).await {
                Ok(answer) if binding.answered_by(&answer.response) => return Ok(true),
                Ok(answer) => {
                    return NotAsSpecifiedSnafu {
                        reason: format!(
                            "its service answered {} for another binding than it was asked for",
                            answer.response.operation()
                        ),
                    }
                    .fail();
                }
                Err(error) => error,
            };
            let refused = matches!(error, SessionError::Refused { .. });
            let error = Error::from(error);
            if error.disqualifies() {
                return Err(error);
            }
            *last = error.to_string();
            if !refused {
                return Ok(false);
            }
            tracing::debug!(sends = *sends, %error, "the guest's service is not ready to be bound");
            tokio::time::sleep_until(deadline.min(Instant::now() + gap)).await;
            gap = (gap * 2).min(SERVICE_RETRY_GAP);
        }
        Ok(false)
    }
}
