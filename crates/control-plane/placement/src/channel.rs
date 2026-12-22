//! The placement channel as the scheduler speaks it, with no I/O: the hello and its answer,
//! the rising sequences, and what each frame of the node means.
//!
//! 1. The scheduler sends `Hello`: protocol version, scheduler instance ID, node ID,
//!    incarnation, a non-zero rising stream epoch and the state sections it reads.
//! 2. The node answers `hello_ack` with the same identity, its inventory and a full state report.
//! 3. Every later frame carries a rising `sequence` and one payload; the scheduler refuses a frame
//!    before the hello's answer, and a frame whose sequence does not rise.

use agentrun_fact_wire::node::v1 as facts;
use agentrun_identity::{OfferId, OperationId, SchedulerInstanceId, WaitTicketId};
use agentrun_placement_wire::PLACEMENT;
use agentrun_placement_wire::placement::v1 as wire;
use agentrun_scheduling::{NodeKey, RejectionPhase, TicketTerminalReason, UnixMs, WaitTicket};
use snafu::{ResultExt, ensure};

use crate::error::{
    FactsSnafu, FencedSnafu, IdentitySnafu, Result, VersionSnafu, WireSnafu, malformed,
};
use agentrun_fact_wire::{FactPayload, inflate};
use agentrun_placement_wire::convert::{self, NodeRejection, Offer};

/// The state sections a scheduler reads: those a round weighs, and the provider inventory the
/// replica's peer discovery indexes.
pub const SCHEDULER_SECTIONS: [facts::StateSection; 10] = [
    facts::StateSection::Totals,
    facts::StateSection::Tenants,
    facts::StateSection::Host,
    facts::StateSection::Counts,
    facts::StateSection::Holdings,
    facts::StateSection::Images,
    facts::StateSection::Warm,
    facts::StateSection::Disk,
    facts::StateSection::Mounts,
    facts::StateSection::RangeProvider,
];

/// What a node's frame means to the scheduler.
#[derive(Clone, Debug, PartialEq)]
pub enum Inbound {
    /// The node answered the hello with the same identity.
    HelloAck,
    /// A fact: the inventory, a state report.
    Fact(FactPayload),
    /// The node queued a ticket.
    TicketAck {
        /// The operation.
        operation: OperationId,
        /// The ticket.
        ticket: WaitTicketId,
        /// When the node took it.
        arrival: UnixMs,
        /// The deadline the node holds the ticket to.
        effective_deadline: UnixMs,
    },
    /// The node refused a ticket.
    TicketRejected {
        /// The operation.
        operation: OperationId,
        /// The ticket; none from a node that does not name it.
        ticket: Option<WaitTicketId>,
        /// The refusal, as read in the ticket admission phase.
        rejection: NodeRejection,
    },
    /// The node ended a ticket.
    TicketTerminated {
        /// The operation.
        operation: OperationId,
        /// The ticket.
        ticket: WaitTicketId,
        /// Why.
        reason: TicketTerminalReason,
    },
    /// A create the node committed for a ticket on its own.
    TicketCommitted {
        /// The operation.
        operation: OperationId,
        /// The reply.
        reply: Box<wire::CreateReply>,
    },
    /// A ready offer.
    Offer(Box<Offer>),
    /// The end of a create this replica sent: pushed to this replica only.
    CreateSettled {
        /// The operation.
        operation: OperationId,
        /// The reply.
        reply: Box<wire::CreateReply>,
    },
}

/// One placement channel's protocol state.
#[derive(Clone, Debug)]
pub struct ChannelSession {
    node: NodeKey,
    scheduler: SchedulerInstanceId,
    epoch: u64,
    next_sequence: u64,
    last_inbound: Option<u64>,
    acknowledged: bool,
}

fn operation(text: &str) -> Result<OperationId> {
    OperationId::parse(text).context(IdentitySnafu { what: "operation" })
}

fn ticket(text: &str) -> Result<WaitTicketId> {
    WaitTicketId::parse(text).context(IdentitySnafu {
        what: "wait ticket",
    })
}

impl ChannelSession {
    /// A channel to `node` for the replica `scheduler`, at stream epoch `epoch` (non-zero,
    /// rising per replica).
    pub fn new(node: NodeKey, scheduler: SchedulerInstanceId, epoch: u64) -> Result<Self> {
        if epoch == 0 {
            return malformed("placement channel", "a zero stream epoch");
        }
        Ok(ChannelSession {
            node,
            scheduler,
            epoch,
            next_sequence: 1,
            last_inbound: None,
            acknowledged: false,
        })
    }

    /// The node.
    pub fn node(&self) -> &NodeKey {
        &self.node
    }

    /// The stream epoch.
    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    /// Whether the node answered the hello.
    pub fn is_acknowledged(&self) -> bool {
        self.acknowledged
    }

    fn hello_message(&self) -> wire::Hello {
        wire::Hello {
            version: Some(PLACEMENT),
            scheduler_instance_id: self.scheduler.to_string(),
            node_id: self.node.node_id.to_string(),
            instance_uid: self.node.incarnation.to_string(),
            stream_epoch: self.epoch,
            sections: SCHEDULER_SECTIONS
                .iter()
                .map(|section| *section as i32)
                .collect(),
        }
    }

    fn frame(&mut self, payload: wire::scheduler_frame::Payload) -> wire::SchedulerFrame {
        let sequence = self.next_sequence;
        self.next_sequence += 1;
        wire::SchedulerFrame {
            sequence,
            payload: Some(payload),
        }
    }

    /// The opening frame.
    pub fn hello(&mut self) -> wire::SchedulerFrame {
        let hello = self.hello_message();
        self.frame(wire::scheduler_frame::Payload::Hello(hello))
    }

    /// A ticket for the node.
    pub fn enqueue_ticket(&mut self, ticket: &WaitTicket) -> Result<wire::SchedulerFrame> {
        ensure!(
            ticket.parts().node == self.node,
            FencedSnafu {
                what: "ticket for another node"
            }
        );
        let ticket = convert::wire_ticket(ticket).context(WireSnafu)?;
        Ok(self.frame(wire::scheduler_frame::Payload::EnqueueTicket(ticket)))
    }

    /// Cancels a ticket.
    pub fn cancel_ticket(
        &mut self,
        operation: OperationId,
        ticket: WaitTicketId,
    ) -> wire::SchedulerFrame {
        self.frame(wire::scheduler_frame::Payload::CancelTicket(
            wire::CancelTicket {
                operation_id: operation.to_string(),
                ticket_id: ticket.to_string(),
            },
        ))
    }

    /// Declines an offer, one-way: the offer's TTL covers a lost decline.
    pub fn decline_offer(
        &mut self,
        operation: OperationId,
        offer: OfferId,
    ) -> wire::SchedulerFrame {
        self.frame(wire::scheduler_frame::Payload::DeclineOffer(
            wire::OfferDisposition {
                operation_id: operation.to_string(),
                offer_id: offer.to_string(),
            },
        ))
    }

    /// Asks the node for a full state report.
    pub fn resync(&mut self) -> wire::SchedulerFrame {
        self.frame(wire::scheduler_frame::Payload::Resync(
            facts::StateResync {},
        ))
    }

    /// Reads one frame of the node.
    pub fn receive(&mut self, frame: &wire::NodeFrame) -> Result<Inbound> {
        if self.last_inbound.is_some_and(|last| frame.sequence <= last) {
            return malformed("node frame", "a sequence that does not rise");
        }
        self.last_inbound = Some(frame.sequence);
        use wire::node_frame::Payload;
        let Some(payload) = &frame.payload else {
            return malformed("node frame", "no payload");
        };
        if !self.acknowledged {
            let Payload::HelloAck(ack) = payload else {
                return malformed("node frame", "a frame before the hello's answer");
            };
            PLACEMENT
                .admit(ack.version.as_ref())
                .context(VersionSnafu)?;
            let mine = self.hello_message();
            ensure!(
                ack.scheduler_instance_id == mine.scheduler_instance_id
                    && ack.node_id == mine.node_id
                    && ack.instance_uid == mine.instance_uid
                    && ack.stream_epoch == mine.stream_epoch,
                FencedSnafu {
                    what: "hello answer"
                }
            );
            self.acknowledged = true;
            return Ok(Inbound::HelloAck);
        }
        Ok(match payload {
            Payload::HelloAck(_) => return malformed("node frame", "a second hello answer"),
            Payload::Inventory(inventory) => {
                Inbound::Fact(FactPayload::inventory(inventory.clone()))
            }
            Payload::State(report) => Inbound::Fact(FactPayload::state(report.clone())),
            Payload::CompressedFact(compressed) => match inflate(compressed).context(FactsSnafu)? {
                FactPayload::Roster(_) => {
                    return malformed("node frame", "a roster on the placement channel");
                }
                fact => Inbound::Fact(fact),
            },
            Payload::TicketAck(ack) => Inbound::TicketAck {
                operation: operation(&ack.operation_id)?,
                ticket: ticket(&ack.ticket_id)?,
                arrival: UnixMs(ack.arrival_unix_ms),
                effective_deadline: UnixMs(ack.effective_deadline_unix_ms),
            },
            Payload::TicketRejected(rejection) => Inbound::TicketRejected {
                operation: operation(&rejection.operation_id)?,
                ticket: (!rejection.ticket_id.is_empty())
                    .then(|| ticket(&rejection.ticket_id))
                    .transpose()?,
                rejection: convert::rejection(rejection, RejectionPhase::TicketAdmission),
            },
            Payload::TicketTerminated(terminated) => Inbound::TicketTerminated {
                operation: operation(&terminated.operation_id)?,
                ticket: ticket(&terminated.ticket_id)?,
                reason: convert::ticket_terminal_reason(terminated.reason).context(WireSnafu)?,
            },
            Payload::TicketCommitted(reply) => Inbound::TicketCommitted {
                operation: convert::reply_operation(reply).context(WireSnafu)?,
                reply: Box::new(reply.clone()),
            },
            Payload::ReadyOffer(offer) => {
                let offer = convert::offer(offer).context(WireSnafu)?;
                ensure!(
                    offer.node == self.node,
                    FencedSnafu {
                        what: "offer of another node or incarnation"
                    }
                );
                Inbound::Offer(Box::new(offer))
            }
            Payload::CreateSettled(reply) => Inbound::CreateSettled {
                operation: convert::reply_operation(reply).context(WireSnafu)?,
                reply: Box::new(reply.clone()),
            },
        })
    }
}

#[cfg(test)]
#[path = "channel.test.rs"]
mod tests;
