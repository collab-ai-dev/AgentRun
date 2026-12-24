//! The wait of one dispatch on its tickets, with no I/O: which offer it redeems, which it
//! declines, and when it ends. The worker feeds it what the channels bring and carries out what it
//! answers.
//!
//! Every event is matched by the ticket it names. The node ends each ticket this replica cancels,
//! so the end of an earlier generation's ticket can arrive while the next generation waits at the
//! same node: it is not this wait's.

use agentrun_identity::WaitTicketId;
use agentrun_placement_wire::convert::{NodeRejection, Offer};
use agentrun_placement_wire::placement::v1 as wire;
use agentrun_scheduling::{AdmissionGeneration, NodeKey, TicketTerminalReason, UnixMs, WaitTicket};

use crate::board::Trial;
use crate::client::CallOutcome;
use crate::engine::TicketsOutcome;
use crate::metrics::{PLACEMENT_METRICS, WaitEnd};

/// What a channel brings a wait.
#[derive(Clone, Debug)]
pub enum WaitEvent {
    /// A node offers its room, received at `at` by this replica's clock.
    Offer {
        /// The offer.
        offer: Box<Offer>,
        /// When it was received.
        at: UnixMs,
    },
    /// A node queued a ticket.
    Queued {
        /// The ticket.
        ticket: WaitTicketId,
    },
    /// A node refused a ticket.
    Rejected {
        /// The node.
        node: NodeKey,
        /// The ticket; none from a node that does not name it.
        ticket: Option<WaitTicketId>,
        /// The refusal.
        rejection: NodeRejection,
    },
    /// A node ended a ticket.
    Terminated {
        /// The ticket.
        ticket: WaitTicketId,
        /// Why.
        reason: TicketTerminalReason,
    },
    /// A node committed the operation's create on its own.
    Committed {
        /// The node.
        node: NodeKey,
        /// Its reply.
        reply: Box<wire::CreateReply>,
    },
    /// The channel of a node ended.
    ChannelEnded {
        /// The node.
        node: NodeKey,
    },
}

/// What a wait does after an event.
#[derive(Debug)]
pub enum WaitStep {
    /// It goes on.
    Wait,
    /// It redeems the offer, and hears nothing more until the redeem ended.
    Redeem(Box<Offer>),
    /// It has no use for the offer, tells the node, and goes on, or ends where `end` says how: no
    /// other ticket is out.
    Decline {
        /// The offer.
        offer: Box<Offer>,
        /// How the wait ended.
        end: Option<Box<TicketsOutcome>>,
    },
    /// It ended.
    End(Box<TicketsOutcome>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Standing {
    /// The node may offer for it.
    Out,
    /// Its node's channel ended. The node may still hold it, and offer once a dial brought the
    /// channel back, but nothing says that it will.
    Lost,
    /// It ended.
    Gone,
}

#[derive(Clone, Debug)]
struct Held {
    ticket: WaitTicketId,
    node: NodeKey,
    generation: AdmissionGeneration,
    /// It names the key of idle stock its operation takes.
    takes_stock: bool,
    standing: Standing,
    /// The trial of its node, until the node answers the ticket.
    trial: Option<Trial>,
}

/// The wait on one dispatch's tickets.
#[derive(Clone, Debug)]
pub struct OfferWait {
    tickets: Vec<Held>,
    refusals: Vec<(NodeKey, NodeRejection)>,
}

impl OfferWait {
    /// A wait on `tickets`, all of them out, of which `trials` are trials of tripped nodes.
    pub fn new(tickets: &[WaitTicket], trials: &[Trial]) -> Self {
        OfferWait {
            tickets: tickets
                .iter()
                .map(|ticket| Held {
                    ticket: ticket.parts().ticket_id,
                    node: ticket.parts().node.clone(),
                    generation: ticket.parts().generation,
                    takes_stock: ticket.parts().warm_key.is_some(),
                    standing: Standing::Out,
                    trial: trials
                        .iter()
                        .find(|trial| trial.node == ticket.parts().node)
                        .cloned(),
                })
                .collect(),
            refusals: Vec::new(),
        }
    }

    /// The nodes whose ticket has not ended.
    pub fn waits_at(&self) -> impl Iterator<Item = &NodeKey> {
        self.tickets
            .iter()
            .filter(|held| held.standing != Standing::Gone)
            .map(|held| &held.node)
    }

    /// The ticket for `node` could not be sent.
    pub fn unsent(&mut self, node: &NodeKey) {
        self.end_tickets(|held| held.node == *node, WaitEnd::NodeLost);
    }

    fn end_tickets(&mut self, which: impl Fn(&Held) -> bool, end: WaitEnd) {
        for held in &mut self.tickets {
            if held.standing != Standing::Gone && which(held) {
                held.standing = Standing::Gone;
                PLACEMENT_METRICS.tickets_total.with(end).inc();
            }
        }
    }

    /// The trial `event` ends, once: its node answered the ticket, whatever it said. A ticket asks a
    /// node nothing but whether it answers, so its trial does not wait for the room it waits for.
    pub fn trial_ended(&mut self, event: &WaitEvent) -> Option<Trial> {
        let answers = |held: &Held| match event {
            WaitEvent::Queued { ticket } | WaitEvent::Terminated { ticket, .. } => {
                held.ticket == *ticket
            }
            WaitEvent::Rejected { node, ticket, .. } => {
                held.node == *node && ticket.is_none_or(|ticket| held.ticket == ticket)
            }
            WaitEvent::Offer { offer, .. } => {
                held.node == offer.node && held.generation == offer.generation
            }
            WaitEvent::Committed { node, .. } => held.node == *node,
            // What is held against a node goes with its channel, and its trial with that.
            WaitEvent::ChannelEnded { .. } => false,
        };
        self.tickets
            .iter_mut()
            .find(|held| answers(held))
            .and_then(|held| held.trial.take())
    }

    /// Goes on while a node with a live channel holds a ticket; else ends.
    fn go_on(&mut self) -> WaitStep {
        if self
            .tickets
            .iter()
            .any(|held| held.standing == Standing::Out)
        {
            WaitStep::Wait
        } else {
            WaitStep::End(Box::new(TicketsOutcome::Dropped {
                refusals: std::mem::take(&mut self.refusals),
            }))
        }
    }

    /// The step after `event`, at `now`.
    pub fn on(&mut self, event: WaitEvent, now: UnixMs) -> WaitStep {
        match event {
            WaitEvent::Queued { .. } => WaitStep::Wait,
            WaitEvent::Offer { offer, at } => {
                let offers = &PLACEMENT_METRICS.offers_total;
                let mine = |held: &Held| {
                    held.standing != Standing::Gone
                        && held.node == offer.node
                        && held.generation == offer.generation
                };
                let Some(ticket) = self.tickets.iter().find(|held| mine(held)) else {
                    offers.with(WaitEnd::Declined).inc();
                    return WaitStep::Decline { offer, end: None };
                };
                if offer.warm_sandbox.is_some() && !ticket.takes_stock {
                    // The offer used the ticket up, and the sandbox would stay held for its time.
                    offers.with(WaitEnd::Declined).inc();
                    self.end_tickets(mine, WaitEnd::Declined);
                    let end = match self.go_on() {
                        WaitStep::End(outcome) => Some(outcome),
                        _ => None,
                    };
                    return WaitStep::Decline { offer, end };
                }
                if now.since(at) >= offer.remaining_ttl_ms {
                    // It ended at its node: a redeem would only be refused.
                    offers.with(WaitEnd::Expired).inc();
                    return WaitStep::Wait;
                }
                offers.with(WaitEnd::Redeemed).inc();
                self.end_tickets(mine, WaitEnd::Redeemed);
                WaitStep::Redeem(offer)
            }
            WaitEvent::Rejected {
                node,
                ticket,
                rejection,
            } => {
                let mine = |held: &Held| {
                    held.node == node && ticket.is_none_or(|ticket| held.ticket == ticket)
                };
                if !self
                    .tickets
                    .iter()
                    .any(|held| held.standing != Standing::Gone && mine(held))
                {
                    return WaitStep::Wait;
                }
                self.end_tickets(mine, WaitEnd::Declined);
                self.refusals.push((node, rejection));
                self.go_on()
            }
            // The ticket has a newer holder, whose wait it is.
            WaitEvent::Terminated {
                reason: TicketTerminalReason::GenerationSuperseded,
                ..
            } => WaitStep::Wait,
            WaitEvent::Terminated { ticket, reason } => {
                self.end_tickets(|held| held.ticket == ticket, reason.into());
                self.go_on()
            }
            WaitEvent::Committed { node, reply } => {
                self.end_tickets(|held| held.node == node, WaitEnd::Redeemed);
                WaitStep::End(Box::new(TicketsOutcome::Committed {
                    node,
                    reply: *reply,
                    refusals: std::mem::take(&mut self.refusals),
                }))
            }
            WaitEvent::ChannelEnded { node } => {
                for held in &mut self.tickets {
                    if held.node == node && held.standing == Standing::Out {
                        held.standing = Standing::Lost;
                    }
                }
                self.go_on()
            }
        }
    }

    /// What a wait that brought no offer in time ends with.
    pub fn reprobe(&mut self) -> TicketsOutcome {
        TicketsOutcome::Reprobe {
            refusals: std::mem::take(&mut self.refusals),
        }
    }

    /// What a wait whose offer was redeemed ends with.
    pub fn redeemed(&mut self, offer: Box<Offer>, outcome: CallOutcome) -> TicketsOutcome {
        TicketsOutcome::Redeemed {
            offer,
            outcome,
            refusals: std::mem::take(&mut self.refusals),
        }
    }

    /// The tickets its nodes may still hold, to cancel: one-way, since each ends by its own time
    /// too.
    pub fn close(mut self) -> Vec<(NodeKey, WaitTicketId)> {
        let left = self
            .tickets
            .iter()
            .filter(|held| held.standing != Standing::Gone)
            .map(|held| (held.node.clone(), held.ticket))
            .collect();
        self.end_tickets(|held| held.standing == Standing::Lost, WaitEnd::NodeLost);
        self.end_tickets(|_| true, WaitEnd::Cancelled);
        left
    }
}

#[cfg(test)]
#[path = "wait.test.rs"]
mod tests;
