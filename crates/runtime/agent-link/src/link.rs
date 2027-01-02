//! The agent link: the dial and the handshake of one guest, with the readiness wait that
//! retries a guest that has not answered yet.
//!
//! **An answer the guest gave disqualifies it; a guest that never answered is inconclusive,
//! never lost.** A connection the agent accepted and did not answer in time is retried on a
//! fresh connection with the same hello, so a restore's seed names the same restore on every
//! attempt, at the time of that attempt. The gap between attempts is one eighth of the time
//! already waited, between 1 ms and the link's longest. A refusal the guest itself marks
//! retryable is no answer yet, and neither is one connection that breaks the wire: two in a row
//! are. A wait tells why its last connection failed, and a dial that its end cut short tells
//! nothing: then the one before it speaks.

use std::borrow::Cow;
use std::time::Duration;

use agentrun_guest_client::{GuestSession, SessionConfig};
use agentrun_guest_wire::handshake::{ATTEMPT_TIMEOUT, MAX_RETRY_GAP, probe_retry_gap, retry_gap};
use agentrun_guest_wire::operations::RestoreSeed;
use agentrun_guest_wire::{ForwardPrelude, Hello, ReadyExpectation};
use tokio::net::UnixStream;
use tokio::time::Instant;

use crate::dial::VsockTarget;
use crate::early::EarlyForward;
use crate::error::{BrokenWireSnafu, Error, InconclusiveSnafu, NotAsSpecifiedSnafu};
use crate::forward::PortForward;

/// Why a guest was not ready, by the last connection to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Unready {
    /// The VMM has no vsock socket.
    NoSocket,
    /// The VMM did not open the agent's port: nobody listens there yet.
    VmmRefused,
    /// The guest took the connection and said nothing.
    Silent,
    /// The connection ended before the agent was ready.
    Closed,
    /// The agent refused, or answered as another guest than the one expected.
    Refused,
    /// The agent sent what the wire does not hold.
    Wire,
}

impl Unready {
    /// Every cause.
    pub const ALL: [Unready; 6] = [
        Unready::NoSocket,
        Unready::VmmRefused,
        Unready::Silent,
        Unready::Closed,
        Unready::Refused,
        Unready::Wire,
    ];

    /// Its name in metrics and logs.
    pub fn as_str(self) -> &'static str {
        match self {
            Unready::NoSocket => "no_socket",
            Unready::VmmRefused => "vmm_refused",
            Unready::Silent => "silent",
            Unready::Closed => "closed",
            Unready::Refused => "refused",
            Unready::Wire => "wire",
        }
    }
}

/// How soon a link tries a guest again that did not answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pace {
    /// A start, which waits for the guest's first moment: gaps from 1 ms, up to `longest_gap`.
    Start {
        /// The longest gap between two attempts.
        longest_gap: Duration,
    },
    /// A probe of a guest that runs already.
    Probe,
}

/// The bounds of a link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LinkConfig {
    /// One connect, and one exchange of the handshake, each.
    pub attempt_timeout: Duration,
    /// The pace of the attempts.
    pub pace: Pace,
    /// The session's own bounds.
    pub session: SessionConfig,
}

impl Default for LinkConfig {
    fn default() -> Self {
        LinkConfig {
            attempt_timeout: ATTEMPT_TIMEOUT,
            pace: Pace::Start {
                longest_gap: MAX_RETRY_GAP,
            },
            session: SessionConfig::default(),
        }
    }
}

/// A handshaken session and what it took.
#[derive(Debug)]
pub struct Connected {
    pub session: GuestSession,
    /// The dial of the attempt that answered.
    pub connect: Duration,
    /// Its handshake.
    pub exchange: Duration,
    /// How many attempts it took.
    pub attempts: u32,
    /// How many the guest took, this one included.
    pub accepted: u32,
}

/// The node's link to one guest's agent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentLink {
    target: VsockTarget,
    /// The port the guest's agent answers the node at.
    port: u32,
    config: LinkConfig,
    /// What the guest's `Ready` must show of it; the default requires nothing.
    expected: ReadyExpectation,
}

impl AgentLink {
    /// A link to the guest `target` reaches, whose agent answers the node at `port`: a port of the
    /// node's own where the agent is the guest's init, since the places there are no client's.
    pub fn new(target: VsockTarget, port: u32, config: LinkConfig) -> AgentLink {
        AgentLink {
            target,
            port,
            config,
            expected: ReadyExpectation::default(),
        }
    }

    /// The link holding the guest's `Ready` to `expected`: a guest that differs is refused.
    pub fn expecting(mut self, expected: ReadyExpectation) -> AgentLink {
        self.expected = expected;
        self
    }

    /// Where the guest is reached.
    pub fn target(&self) -> &VsockTarget {
        &self.target
    }

    /// One connect or exchange's bound.
    pub(crate) fn attempt_timeout(&self) -> Duration {
        self.config.attempt_timeout
    }

    /// The gap before the next attempt of a wait that has lasted `waited`.
    pub(crate) fn gap(&self, waited: Duration) -> Duration {
        match self.config.pace {
            Pace::Start { longest_gap } => retry_gap(waited, longest_gap),
            Pace::Probe => probe_retry_gap(waited),
        }
    }

    /// Dials the guest's `port` and runs the handshake, each within the attempt's bound and
    /// `deadline`. Answers the session and how long its dial took.
    pub(crate) async fn greet(
        &self,
        port: u32,
        hello: &Hello,
        deadline: Instant,
    ) -> Result<(GuestSession, Duration), Error> {
        let bound = |now: Instant| {
            self.config
                .attempt_timeout
                .min(deadline.saturating_duration_since(now))
        };
        let start = Instant::now();
        let stream = self.target.dial(port, bound(start)).await?;
        let dialed = Instant::now();
        let session =
            GuestSession::handshake(stream, hello, self.config.session, bound(dialed)).await?;
        Ok((session, dialed - start))
    }

    /// One attempt: dials the agent's port and runs the handshake, each within the attempt's
    /// bound and `deadline`.
    pub async fn connect(&self, hello: &Hello, deadline: Instant) -> Result<Connected, Error> {
        let start = Instant::now();
        let (session, connect) = self.greet(self.port, hello, deadline).await?;
        // An answer: a guest that differs from its specification is no guest to retry.
        if let Some(reason) = session.ready().refusal(&self.expected) {
            session.close();
            return NotAsSpecifiedSnafu { reason }.fail();
        }
        Ok(Connected {
            session,
            connect,
            exchange: start.elapsed().saturating_sub(connect),
            attempts: 1,
            accepted: 1,
        })
    }

    /// Waits until the agent answers the handshake, retrying on fresh connections with the same
    /// hello until `deadline`; the clock that a restore's seed names goes on with the wait. An answer that disqualifies the guest (another wire major, a
    /// refusal, a seed not taken, a `Ready` that differs from its specification) ends the wait at
    /// once, and so do two connections in a row that break the wire; a guest that never answered
    /// is [`Error::Inconclusive`].
    pub async fn wait_ready(&self, hello: &Hello, deadline: Instant) -> Result<Connected, Error> {
        let start = Instant::now();
        let mut attempts = 0;
        let mut accepted = 0;
        let mut broken = false;
        let mut before = None;
        loop {
            attempts += 1;
            let begun = Instant::now();
            let hello = told_after(hello, begun - start);
            let last = match self.connect(&hello, deadline).await {
                Ok(mut connected) => {
                    connected.attempts = attempts;
                    connected.accepted = accepted + 1;
                    return Ok(connected);
                }
                Err(error) if error.disqualifies() => return Err(error),
                Err(error) => {
                    tracing::trace!(attempts, %error, "the agent has not answered yet");
                    error
                }
            };
            accepted += u32::from(matches!(last, Error::Session { .. }));
            if std::mem::replace(&mut broken, last.breaks_the_wire()) && broken {
                return BrokenWireSnafu { last: said(&last) }.fail();
            }
            let now = Instant::now();
            let last = telling(last, before, deadline.saturating_duration_since(begun));
            if now >= deadline {
                return InconclusiveSnafu {
                    waited: now - start,
                    attempts,
                    accepted,
                    cause: last.unready(),
                    last: said(&last),
                }
                .fail();
            }
            before = Some(last);
            tokio::time::sleep_until((now + self.gap(now - start)).min(deadline)).await;
        }
    }

    /// Reconnects after a restore: every connection of the snapshot is gone, so the node
    /// handshakes again with the restore's seed, which the agent takes before it answers and
    /// `Ready` must name.
    pub async fn reconnect_after_restore(
        &self,
        seed: RestoreSeed,
        reclaim_min_age_ms: Option<u64>,
        deadline: Instant,
    ) -> Result<Connected, Error> {
        self.wait_ready(&Hello::restore(seed, reclaim_min_age_ms), deadline)
            .await
    }

    /// Opens a forward to the guest's TCP port; answers the stream once the agent said `OK`.
    pub async fn forward(&self, prelude: ForwardPrelude) -> Result<UnixStream, Error> {
        let forward = PortForward::new(prelude);
        let timeout = forward.default_timeout(self.config.attempt_timeout);
        forward.open(&self.target, timeout).await
    }

    /// Opens a forward to the guest's TCP port for one request, whose first bytes go out with
    /// the dial. What became of the dial is known once the stream is read.
    pub async fn forward_early(
        &self,
        prelude: ForwardPrelude,
    ) -> Result<EarlyForward<UnixStream>, Error> {
        self.target
            .forward_early(prelude, self.config.attempt_timeout)
            .await
    }
}

/// `hello` as it is said `waited` after it was made: a guest that is restored sets its clock to
/// what the hello that it answers names, however long it took to answer one.
fn told_after(hello: &Hello, waited: Duration) -> Cow<'_, Hello> {
    let Some(seed) = &hello.restore else {
        return Cow::Borrowed(hello);
    };
    let waited = u64::try_from(waited.as_nanos()).unwrap_or(u64::MAX);
    let seed = RestoreSeed {
        wall_clock_unix_nanos: seed.wall_clock_unix_nanos.saturating_add(waited),
        ..seed.clone()
    };
    Cow::Owned(Hello {
        restore: Some(seed),
        ..hello.clone()
    })
}

/// What `error` says with its causes, in one line.
fn said(error: &Error) -> String {
    let mut said = error.to_string();
    let mut source = std::error::Error::source(error);
    while let Some(cause) = source {
        let cause_said = cause.to_string();
        // A wrapper that only passes its cause on says the same.
        if !said.ends_with(&cause_said) {
            said.push_str(": ");
            said.push_str(&cause_said);
        }
        source = cause.source();
    }
    said
}

/// The time below which a dial that ran out of it tells nothing of the guest.
const TELLING_DIAL: Duration = Duration::from_millis(20);

/// Which failure tells why the guest is not ready: `last`, unless it is a dial that ran out of
/// the `left` time of the wait and had next to none, and one was made before it.
fn telling(last: Error, before: Option<Error>, left: Duration) -> Error {
    match before {
        Some(before) if left < TELLING_DIAL && matches!(last, Error::TimedOut { .. }) => before,
        _ => last,
    }
}

#[cfg(test)]
#[path = "link.test.rs"]
mod tests;
