//! A port forward: a stream to a guest TCP port through the agent's forwarder on vsock port
//! 1025. The node sends the prelude and reads the agent's answer a byte at a time, so the
//! stream it answers starts at the guest port's first byte.

use std::time::Duration;

use agentrun_guest_wire::forward::{DIAL_TIMEOUT, MAX_REPLY_BYTES};
use agentrun_guest_wire::transport::FORWARD_PORT;
use agentrun_guest_wire::{ForwardPrelude, ForwardReply};
use snafu::{OptionExt, ResultExt};
use tokio::io::AsyncWriteExt;
use tokio::net::UnixStream;
use tokio::time::Instant;

use crate::dial::{VsockTarget, read_line};
use crate::error::{ClosedSnafu, Error, ForwardRefusedSnafu, IoSnafu, TimedOutSnafu, WireSnafu};

/// One forward to a guest port.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PortForward {
    prelude: ForwardPrelude,
}

impl PortForward {
    /// A forward of `prelude`'s port.
    pub fn new(prelude: ForwardPrelude) -> PortForward {
        PortForward { prelude }
    }

    /// The prelude it sends.
    pub fn prelude(&self) -> ForwardPrelude {
        self.prelude
    }

    /// A bound that leaves the agent its two dials and the wait the prelude asks for, past one
    /// dial of the VMM's socket.
    pub fn default_timeout(&self, dial: Duration) -> Duration {
        let wait = Duration::from_millis(u64::from(self.prelude.wait_ms.unwrap_or(0)));
        dial + wait + 2 * DIAL_TIMEOUT
    }

    /// Opens the forward within `timeout`; answers the guest port's stream after the agent's
    /// `OK`, or the agent's refusal.
    pub async fn open(&self, target: &VsockTarget, timeout: Duration) -> Result<UnixStream, Error> {
        let deadline = Instant::now() + timeout;
        let mut stream = target.dial(FORWARD_PORT, timeout).await?;
        let exchange = async {
            stream
                .write_all(self.prelude.line().as_bytes())
                .await
                .context(IoSnafu)?;
            let line = read_line(&mut stream, MAX_REPLY_BYTES)
                .await
                .context(IoSnafu)?
                .context(ClosedSnafu {
                    reason: "the agent closed the forward before it answered",
                })?;
            ForwardReply::parse(&line).context(WireSnafu)
        };
        let reply = tokio::time::timeout_at(deadline, exchange)
            .await
            .ok()
            .context(TimedOutSnafu {
                what: "the forward's answer",
            })??;
        match reply {
            ForwardReply::Ok => Ok(stream),
            ForwardReply::Refused(refusal) => ForwardRefusedSnafu { refusal }.fail(),
        }
    }
}
