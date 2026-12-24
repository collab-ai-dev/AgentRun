//! What the interleaving schedules: every message, timer, tick and fault of a run.

use agentrun_cp_admin::CallResult;
use agentrun_cp_admin::facts::{Dialled, Probe};
use agentrun_fact_wire::FactPayload;
use agentrun_identity::{InstanceId, OfferId, OperationId, SandboxId, TenantId, WaitTicketId};
use agentrun_internal_api::models::{
    NodesHeard, TemplateTargetAck, WarmCreated, WarmResolution, WarmStockKilled, WarmStockList,
};
use agentrun_placement_wire::placement::v1 as wire;
use agentrun_scheduling::{NodeKey, TicketTerminalReason, WaitTicket, WarmKeyText};
use serde::{Deserialize, Serialize};

use crate::admin::{AdminLoop, StreamFrame};
use crate::exec::Slot;
use crate::net::LostTake;
use crate::node::{NodeFailure, NodeTimer};

/// A message a replica sends a node over its placement channel, one-way.
#[derive(Debug)]
pub enum ChannelMsg {
    /// A wait ticket.
    Ticket(Box<WaitTicket>),
    /// The cancel of a ticket.
    CancelTicket(OperationId, WaitTicketId),
    /// The decline of an offer.
    Decline(OperationId, OfferId),
}

/// What a node pushes to a replica over its placement channel.
#[derive(Debug)]
pub enum NodePush {
    /// A create answered `creating` settled.
    Settled(Box<wire::CreateReply>),
    /// Room offered for a ticket.
    Offer(Box<wire::ReadyOffer>),
    /// A ticket queued.
    TicketQueued(OperationId, WaitTicketId),
    /// A ticket refused.
    TicketRejected(OperationId, Box<wire::Rejection>),
    /// A ticket ended.
    TicketTerminated(OperationId, WaitTicketId, TicketTerminalReason),
}

/// A reply to a call.
#[derive(Debug)]
pub enum CallReply {
    /// A create's answer.
    Create(Box<wire::CreateReply>),
    /// A query's answer.
    Query(Option<Box<wire::CreateReply>>),
    /// A cancel's answer.
    Cancel(agentrun_cp_placement::client::CancelAnswer),
    /// A take's answer.
    Take(Option<SandboxId>),
    /// What an operation left at the node; none where the node knows nothing of it.
    Disposition(Option<SandboxId>),
    /// A kill was done.
    Killed,
}

/// The answer an admin worker's call gets.
#[derive(Debug)]
pub enum AdminAnswer {
    /// A probe's.
    Probe(Slot<Probe>, Probe),
    /// A dial's.
    Dial(Slot<Dialled>, Dialled),
    /// What each API server said of when it heard some nodes.
    Heard(
        Slot<Vec<CallResult<NodesHeard>>>,
        Vec<CallResult<NodesHeard>>,
    ),
    /// A template push's.
    Push(
        Slot<CallResult<TemplateTargetAck>>,
        CallResult<TemplateTargetAck>,
    ),
    /// A resolution's.
    Resolve(Slot<CallResult<WarmResolution>>, CallResult<WarmResolution>),
    /// A listing's.
    List(Slot<CallResult<WarmStockList>>, CallResult<WarmStockList>),
    /// A kill's.
    Kill(
        Slot<CallResult<WarmStockKilled>>,
        CallResult<WarmStockKilled>,
    ),
    /// A warm create's (its call's timeout: the API server's answer fills the slot first when
    /// it comes in time).
    Created(Slot<CallResult<WarmCreated>>, CallResult<WarmCreated>),
}

/// A fault that starts or ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fault {
    /// A node goes silent.
    Silent,
    /// A node crashes.
    Crash,
    /// A node drains.
    Drain,
    /// A node leaves for good.
    Leave,
    /// A node runs, answers its facts, and serves no create.
    NodeFails(NodeFailure),
    /// A replica crashes.
    ReplicaCrash,
    /// What nodes state of themselves does not reach a replica; its channels stay open.
    ReplicaMisses,
    /// An admin worker crashes.
    AdminCrash,
    /// An admin worker hears nothing on any fact stream: the network, or its certificate.
    AdminDeaf,
    /// The store is out.
    StoreOutage,
    /// The derived state is out.
    DerivedOutage,
    /// The derived state is out and comes back empty.
    DerivedLoss,
}

/// One scheduled happening.
#[derive(Debug)]
pub enum Event {
    /// The workload's next create arrives.
    Arrive,
    /// A create of one tenant arrives, as the run's batches say.
    ArriveOf(usize),
    /// A caller stops waiting for its create.
    ClientLeave(OperationId),
    /// A tenant deletes its sandbox.
    ClientDelete(OperationId),
    /// The API server stops waiting for a create at its timeout.
    ClientTimeout(OperationId),
    /// A replica's round interval elapsed.
    ReplicaTick {
        /// The replica.
        replica: usize,
        /// Its process's start.
        generation: u64,
    },
    /// A replica turns for what arrived.
    ReplicaTurn {
        /// The replica.
        replica: usize,
        /// Its process's start.
        generation: u64,
    },
    /// A replica's engine let its state go, and what nodes stated meanwhile applies.
    FactsDue {
        /// The replica.
        replica: usize,
        /// Its process's start.
        generation: u64,
    },
    /// A replica's supervisor reads the membership.
    Supervise {
        /// The replica.
        replica: usize,
        /// Its process's start.
        generation: u64,
    },
    /// A dial of a placement channel completes.
    ChannelOpened {
        /// The replica.
        replica: usize,
        /// Its process's start.
        generation: u64,
        /// The node.
        node: usize,
        /// The incarnation dialled.
        incarnation: InstanceId,
        /// The channel's epoch.
        epoch: u64,
    },
    /// A node's channel ended under a replica (its host went down).
    ChannelEnded {
        /// The replica.
        replica: usize,
        /// Its process's start.
        generation: u64,
        /// The node.
        key: NodeKey,
        /// The channel's epoch.
        epoch: u64,
    },
    /// A fact arrives at a replica.
    Fact {
        /// The replica.
        replica: usize,
        /// Its process's start.
        generation: u64,
        /// The node.
        key: NodeKey,
        /// The channel's epoch.
        epoch: u64,
        /// The fact.
        payload: Box<FactPayload>,
    },
    /// A replica asks a node for a full report.
    Resync {
        /// The node.
        node: usize,
        /// The incarnation.
        incarnation: InstanceId,
        /// The replica.
        replica: usize,
        /// The channel's epoch.
        epoch: u64,
    },
    /// A node reports what changed.
    Report {
        /// The node.
        node: usize,
        /// The incarnation.
        incarnation: InstanceId,
    },
    /// A node's beat.
    Beat {
        /// The node.
        node: usize,
        /// The incarnation.
        incarnation: InstanceId,
    },
    /// A node's timer fires.
    NodeTimer {
        /// The node.
        node: usize,
        /// The incarnation that set it.
        incarnation: InstanceId,
        /// The timer.
        timer: NodeTimer,
    },
    /// A call arrives at its node.
    Deliver(u64),
    /// A call's reply arrives at its caller.
    Reply(u64, CallReply),
    /// A call's deadline passes.
    CallTimeout(u64),
    /// A channel message arrives at its node.
    Channel {
        /// The node.
        node: usize,
        /// The incarnation it was sent to.
        incarnation: InstanceId,
        /// The message.
        msg: ChannelMsg,
    },
    /// A node's push arrives at a replica.
    Push {
        /// The replica.
        replica: usize,
        /// Its process's start.
        generation: u64,
        /// The node.
        key: NodeKey,
        /// The channel's epoch.
        epoch: u64,
        /// The push.
        push: NodePush,
    },
    /// An offer collection's tickets brought nothing within the reprobe time.
    Reprobe {
        /// The replica.
        replica: usize,
        /// Its process's start.
        generation: u64,
        /// The operation.
        operation: OperationId,
        /// The dispatch.
        dispatch: u64,
    },
    /// A loop of an admin worker ticks.
    AdminTick {
        /// The admin worker.
        admin: usize,
        /// Its process's start.
        generation: u64,
        /// The loop.
        which: AdminLoop,
    },
    /// An admin worker's call is answered.
    AdminAnswer {
        /// The admin worker.
        admin: usize,
        /// Its process's start.
        generation: u64,
        /// The answer.
        answer: Box<AdminAnswer>,
    },
    /// A frame of a node's fact stream arrives at an admin worker.
    AdminFrame {
        /// The admin worker.
        admin: usize,
        /// Its process's start.
        generation: u64,
        /// The node.
        node: usize,
        /// The incarnation that sent it.
        incarnation: InstanceId,
        /// The frame.
        frame: Box<StreamFrame>,
    },
    /// A warm stock create of the warm controller reaches the API server.
    WarmCreate {
        /// The tenant.
        tenant: TenantId,
        /// The key.
        key: WarmKeyText,
        /// The operation.
        operation: OperationId,
        /// Where its answer goes.
        slot: Slot<CallResult<WarmCreated>>,
        /// The admin worker that asked, and its start.
        admin: (usize, u64),
    },
    /// A kill of a sandbox that its node did not hear is tried again.
    KillAgain(SandboxId),
    /// A take that was not answered is looked for at its node.
    LookForTake(LostTake, NodeKey),
    /// A silent node's connections reach their keepalive.
    Keepalive {
        /// The node.
        node: usize,
        /// When its silence began.
        since: agentrun_scheduling::UnixMs,
    },
    /// A fault starts.
    FaultStart(Fault),
    /// A scripted fault starts.
    FaultScripted(crate::workload::Scripted),
    /// A fault ends.
    FaultEnd {
        /// The fault.
        fault: Fault,
        /// The node, replica or admin worker it hit.
        target: usize,
    },
    /// The load ends: no new create and no new fault; every fault heals.
    Settle,
    /// Shares are sampled for the fairness report.
    Sample,
    /// The invariants are checked (when not after every step).
    Check,
}

impl Event {
    /// The event's label, for the trace.
    pub fn label(&self) -> &'static str {
        match self {
            Event::Arrive | Event::ArriveOf(_) => "arrive",
            Event::ClientLeave(_) => "client-leave",
            Event::ClientDelete(_) => "client-delete",
            Event::ClientTimeout(_) => "client-timeout",
            Event::ReplicaTick { .. } => "replica-tick",
            Event::ReplicaTurn { .. } => "replica-turn",
            Event::Supervise { .. } => "supervise",
            Event::ChannelOpened { .. } => "channel-opened",
            Event::ChannelEnded { .. } => "channel-ended",
            Event::Fact { .. } => "fact",
            Event::FactsDue { .. } => "facts-due",
            Event::Resync { .. } => "resync",
            Event::Report { .. } => "report",
            Event::Beat { .. } => "beat",
            Event::NodeTimer { .. } => "node-timer",
            Event::Deliver(_) => "deliver",
            Event::Reply(..) => "reply",
            Event::CallTimeout(_) => "call-timeout",
            Event::Channel { .. } => "channel",
            Event::Push { .. } => "push",
            Event::Reprobe { .. } => "reprobe",
            Event::AdminTick { .. } => "admin-tick",
            Event::AdminAnswer { .. } => "admin-answer",
            Event::AdminFrame { .. } => "admin-frame",
            Event::WarmCreate { .. } => "warm-create",
            Event::KillAgain(_) => "kill-again",
            Event::LookForTake(..) => "look-for-take",
            Event::Keepalive { .. } => "keepalive",
            Event::FaultStart(_) => "fault-start",
            Event::FaultScripted(_) => "fault-scripted",
            Event::FaultEnd { .. } => "fault-end",
            Event::Settle => "settle",
            Event::Sample => "sample",
            Event::Check => "check",
        }
    }
}

#[cfg(test)]
#[path = "event.test.rs"]
mod tests;
