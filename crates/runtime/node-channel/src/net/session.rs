//! The network channel as its serving end keeps it: the order of a connection's first message,
//! versions, which messages apply as they are read and which wait in the connection's ordered
//! queue, and the descriptor each `Admit` and `ExportImage` carries. What a `State` leaves served
//! is the serving end's own to reconcile.
//!
//! Routes never wait behind egress: `Route`, `Unroute`, `Idle`, `Usage` and `Resumed` apply as they
//! are read; every other message goes into one ordered queue per connection, at most
//! [`MAX_ORDERED`] deep. A change the serving end does not know ends the connection, and the
//! control process states everything again when it reconnects.

use std::collections::VecDeque;

use prost::Message as _;
use snafu::ResultExt;

use crate::ContractVersion;
use crate::error::{DecodeSnafu, Error};
use crate::net::v1 as wire;

/// The most messages a connection's ordered queue holds.
pub const MAX_ORDERED: usize = 4_096;

/// The kind of a message to the serving end.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ToNetKind {
    /// `State`.
    State,
    /// `Route`.
    Route,
    /// `Unroute`.
    Unroute,
    /// `Resumed`.
    Resumed,
    /// `Admit`: carries the hub.
    Admit,
    /// `Retire`.
    Retire,
    /// `PolicyContent`.
    PolicyContent,
    /// `PolicyBinding`.
    PolicyBinding,
    /// `ForgetPolicyContent`.
    ForgetPolicyContent,
    /// `PolicyTransfer`.
    PolicyTransfer,
    /// `Usage`.
    Usage,
    /// `Inspect`.
    Inspect,
    /// `ExportImage`: carries the image.
    ExportImage,
    /// `ExportAdd`.
    ExportAdd,
    /// `Idle`.
    Idle,
}

impl ToNetKind {
    /// The kind of a message.
    pub fn of(message: &wire::to_net::Message) -> Self {
        use wire::to_net::Message as M;
        match message {
            M::State(_) => ToNetKind::State,
            M::Route(_) => ToNetKind::Route,
            M::Unroute(_) => ToNetKind::Unroute,
            M::Resumed(_) => ToNetKind::Resumed,
            M::Admit(_) => ToNetKind::Admit,
            M::Retire(_) => ToNetKind::Retire,
            M::PolicyContent(_) => ToNetKind::PolicyContent,
            M::PolicyBinding(_) => ToNetKind::PolicyBinding,
            M::ForgetPolicyContent(_) => ToNetKind::ForgetPolicyContent,
            M::PolicyTransfer(_) => ToNetKind::PolicyTransfer,
            M::Usage(_) => ToNetKind::Usage,
            M::Inspect(_) => ToNetKind::Inspect,
            M::ExportImage(_) => ToNetKind::ExportImage,
            M::ExportAdd(_) => ToNetKind::ExportAdd,
            M::Idle(_) => ToNetKind::Idle,
        }
    }

    /// Whether frames of this kind carry exactly one descriptor.
    pub const fn carries_descriptor(self) -> bool {
        matches!(self, ToNetKind::Admit | ToNetKind::ExportImage)
    }

    /// Whether the message applies as it is read, ahead of the ordered queue.
    pub const fn immediate(self) -> bool {
        matches!(
            self,
            ToNetKind::Route
                | ToNetKind::Unroute
                | ToNetKind::Idle
                | ToNetKind::Usage
                | ToNetKind::Resumed
        )
    }
}

/// Why a connection ends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SessionEnd {
    /// The peer speaks another major: answer `Refused` and serve nothing.
    OtherMajor {
        /// The peer's major.
        peer: u32,
    },
    /// A change this end does not know: end the connection; the peer states everything again.
    Unknown,
    /// The peer broke an order rule: answer `Refused` with the reason.
    Refused(String),
}

impl SessionEnd {
    /// The `Refused` message, where the end answers one.
    pub fn refusal(&self) -> Option<wire::FromNet> {
        let reason = match self {
            SessionEnd::OtherMajor { peer } => {
                format!(
                    "the network channel speaks major {}; the peer {peer}",
                    ContractVersion::NET.major
                )
            }
            SessionEnd::Unknown => return None,
            SessionEnd::Refused(reason) => reason.clone(),
        };
        Some(wire::FromNet {
            version: Some(ContractVersion::NET.into()),
            message: Some(wire::from_net::Message::Refused(wire::Refused { reason })),
        })
    }
}

/// What a received message asks of the serving end.
#[derive(Debug)]
pub enum Delivery {
    /// Answer the inspection with an inventory, then close the connection.
    Inspect,
    /// The connection states everything as of now: replace the route table with the state's
    /// routes, retire each served admission it does not permit, and answer `Retired` for each
    /// one it is retiring, served here or not.
    State(wire::State),
    /// Apply now, ahead of the queue.
    Immediate(Box<wire::to_net::Message>),
    /// Queued in order; [`ServerSession::next_ordered`] gives it back.
    Queued,
    /// The connection ends.
    End(SessionEnd),
}

/// A queued message with the descriptor its frame carried.
#[derive(Debug)]
pub struct Ordered<D> {
    /// The message.
    pub message: wire::to_net::Message,
    /// The descriptor, for a descriptor-carrying kind.
    pub descriptor: Option<D>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    First,
    Managing,
    Inspecting,
    Ended,
}

/// One connection's discipline at the serving end.
#[derive(Debug)]
pub struct ServerSession<D> {
    phase: Phase,
    queue: VecDeque<Ordered<D>>,
}

impl<D> Default for ServerSession<D> {
    fn default() -> Self {
        ServerSession::new()
    }
}

impl<D> ServerSession<D> {
    /// A new connection's session.
    pub fn new() -> Self {
        ServerSession {
            phase: Phase::First,
            queue: VecDeque::new(),
        }
    }

    /// Whether the connection has ended.
    pub fn ended(&self) -> bool {
        self.phase == Phase::Ended
    }

    /// Messages waiting in the ordered queue.
    pub fn queued(&self) -> usize {
        self.queue.len()
    }

    /// The next queued message, in order.
    pub fn next_ordered(&mut self) -> Option<Ordered<D>> {
        self.queue.pop_front()
    }

    /// Receives one frame's message. `descriptor` takes the next received descriptor; it is
    /// called once for each frame of a descriptor-carrying kind.
    pub fn receive(
        &mut self,
        frame: &[u8],
        descriptor: impl FnOnce() -> Option<D>,
    ) -> Result<Delivery, Error> {
        if self.phase == Phase::Ended {
            return Ok(Delivery::End(SessionEnd::Refused(
                "the connection ended".into(),
            )));
        }
        let message = wire::ToNet::decode(frame).context(DecodeSnafu)?;
        let end = |session: &mut Self, end: SessionEnd| {
            session.phase = Phase::Ended;
            Ok(Delivery::End(end))
        };
        match message.version.map(ContractVersion::from) {
            Some(version) if version.major == ContractVersion::NET.major => {}
            Some(version) => {
                return end(
                    self,
                    SessionEnd::OtherMajor {
                        peer: version.major,
                    },
                );
            }
            None => {
                return end(
                    self,
                    SessionEnd::Refused("a message carries no version".into()),
                );
            }
        }
        let Some(body) = message.message else {
            return end(self, SessionEnd::Unknown);
        };
        let kind = ToNetKind::of(&body);
        let descriptor = if kind.carries_descriptor() {
            match descriptor() {
                Some(fd) => Some(fd),
                None => {
                    return end(
                        self,
                        SessionEnd::Refused("a descriptor-carrying frame came without one".into()),
                    );
                }
            }
        } else {
            None
        };
        match (self.phase, kind) {
            (Phase::First, ToNetKind::Inspect) => {
                self.phase = Phase::Inspecting;
                return Ok(Delivery::Inspect);
            }
            (Phase::First, ToNetKind::State) => self.phase = Phase::Managing,
            (Phase::First, _) => {
                return end(
                    self,
                    SessionEnd::Refused("a management connection begins with its state".into()),
                );
            }
            (Phase::Inspecting, _) => {
                return end(
                    self,
                    SessionEnd::Refused("an inspection takes one message".into()),
                );
            }
            (Phase::Managing, ToNetKind::Inspect) => {
                return end(
                    self,
                    SessionEnd::Refused("an inspection is valid only first".into()),
                );
            }
            (Phase::Managing, _) | (Phase::Ended, _) => {}
        }
        if let wire::to_net::Message::State(state) = body {
            return Ok(Delivery::State(state));
        }
        if kind.immediate() {
            return Ok(Delivery::Immediate(Box::new(body)));
        }
        if self.queue.len() >= MAX_ORDERED {
            return end(
                self,
                SessionEnd::Refused("the connection's ordered queue is full".into()),
            );
        }
        self.queue.push_back(Ordered {
            message: body,
            descriptor,
        });
        Ok(Delivery::Queued)
    }
}

#[cfg(test)]
#[path = "session.test.rs"]
mod tests;
