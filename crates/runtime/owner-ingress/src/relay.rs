//! The relay of a session's bytes between a client and its guest, both ways, preserving
//! half-close.
//!
//! An agent stream ends when either peer is silent for the agent bound (both ends send a
//! keepalive after 15 s of quiet, so the bound judges liveness, never whether a command prints).
//! A port stream ends after its idle bound with no byte either way. Either ends at once when
//! its run ends, the process stops serving it, or too many streams stand still with it. The loop
//! does no logging work.

use std::io;
use std::sync::Arc;
use std::time::Duration;

use agentrun_identity::SandboxId;
use agentrun_relay::{CopyEnd, Direction, Silence, StallTable, copy_both};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio_util::sync::CancellationToken;

use crate::metrics::{self, METRICS};

/// What keeps a relayed stream alive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Liveness {
    /// An agent stream: ends when either peer sends nothing for this long.
    Agent(Duration),
    /// A port stream: ends after this long with no byte either way.
    Idle(Duration),
}

/// What may end a relay from outside.
#[derive(Clone, Debug)]
pub struct Ends {
    /// The run the session is bound to.
    pub run: CancellationToken,
    /// The process stops serving it.
    pub stop: CancellationToken,
    /// Where a stream of a shared connection is watched for a guest that takes nothing.
    pub stalls: Option<(Arc<StallTable>, SandboxId)>,
}

/// Why a relay ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RelayEnd {
    /// Both directions reached their end.
    Closed,
    /// A peer of an agent stream was silent past the bound.
    Silent,
    /// No byte either way past the idle bound.
    Idle,
    /// The run the session was bound to ended.
    RunEnded,
    /// The process stopped serving the session.
    Stopped,
    /// The guest took nothing for long, and so did those of too many other streams.
    Stalled,
    /// A read or a write failed.
    Failed(io::ErrorKind),
}

/// What a relay moved and why it ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RelayOutcome {
    /// Bytes from the client to the guest.
    pub up: u64,
    /// Bytes from the guest to the client.
    pub down: u64,
    /// Why it ended.
    pub end: RelayEnd,
}

/// Relays `client` and `guest` until both directions end, a peer is silent or idle past
/// `liveness`, or one of `ends` comes.
pub async fn relay<C, G>(client: C, guest: G, liveness: Liveness, ends: Ends) -> RelayOutcome
where
    C: AsyncRead + AsyncWrite + Unpin,
    G: AsyncRead + AsyncWrite + Unpin,
{
    let silence = match liveness {
        Liveness::Agent(bound) => Silence::EitherEnd(bound),
        Liveness::Idle(bound) => Silence::Both(bound),
    };
    // Tokens of this relay alone: a wait on the run's or the process's own would take, at each
    // step of each stream, a lock that all of them share.
    let (own, stop) = (ends.run.child_token(), ends.stop.child_token());
    let stall = ends
        .stalls
        .map(|(table, sandbox)| (Direction::Up, table.watch(sandbox, own.clone())));
    let run = ends.run;
    let stopped = async {
        tokio::select! {
            biased;
            () = own.cancelled() => {
                // The process's stop ends every run's sessions.
                if stop.is_cancelled() {
                    RelayEnd::Stopped
                } else if run.is_cancelled() {
                    RelayEnd::RunEnded
                } else {
                    RelayEnd::Stalled
                }
            }
            () = stop.cancelled() => RelayEnd::Stopped,
        }
    };
    let copied = copy_both(client, guest, silence, stall, stopped).await;
    METRICS
        .relay_bytes_total
        .with(metrics::Direction::Up)
        .add(copied.up);
    METRICS
        .relay_bytes_total
        .with(metrics::Direction::Down)
        .add(copied.down);
    RelayOutcome {
        up: copied.up,
        down: copied.down,
        end: match copied.end {
            CopyEnd::Closed => RelayEnd::Closed,
            CopyEnd::Silent => match liveness {
                Liveness::Agent(_) => RelayEnd::Silent,
                Liveness::Idle(_) => RelayEnd::Idle,
            },
            CopyEnd::Stopped(end) => end,
            CopyEnd::Failed(error) => RelayEnd::Failed(error.kind()),
        },
    }
}

#[cfg(test)]
#[path = "relay.test.rs"]
mod tests;
