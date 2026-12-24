//! The placement engine's metric families.
//!
//! Two of them find most problems: the lowest number of live nodes (did this replica lose sight of
//! the cell?) and the largest backlog of results (is the engine behind its answers?). A gauge read
//! once in fifteen seconds misses both, so they keep the worst value since the last scrape.

use std::sync::atomic::{AtomicI64, Ordering};

use agentrun_metrics::{
    Collection, Counter, Descriptor, Gauge, Histogram, LabelSet, MetricFamily, MetricKind, Sample,
};
use agentrun_placement_wire::convert::{NodeReply, Repair};
use agentrun_scheduling::{
    ChargePhase, FailureClass, Pressure, RejectionCode, TicketTerminalReason,
};

use crate::error::PlacementError;

/// A step of a placement.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
pub enum Step {
    /// From the queue, or the return to it, to admission.
    Queued,
    /// From admission to the send, an offer wait included.
    Sent,
    /// From the send to the node's `creating` or `ready`.
    Accepted,
}

/// A part of an engine's turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
pub enum TurnPart {
    /// Applying results and node answers.
    Results,
    /// Handling commands.
    Commands,
    /// The round.
    Admission,
    /// Handing out what the turn decided.
    Other,
}

/// How an attempt went out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
pub enum Mechanism {
    /// A direct create.
    Direct,
    /// A create with a node's offer.
    Offer,
}

/// What a node answered an attempt's call.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
pub enum AttemptResult {
    /// It took the create, or was already done with it.
    Accepted,
    /// It had no room.
    Capacity,
    /// It was busy, draining or at its warm ceiling.
    Busy,
    /// The call named an older generation, incarnation or offer.
    Stale,
    /// It failed.
    Fault,
    /// It cannot run the create, or refused it for good.
    Refused,
    /// No answer, or one that could not be read.
    Unknown,
}

impl AttemptResult {
    /// The result a node's reply is counted as.
    pub fn of(reply: &NodeReply) -> Self {
        match reply {
            NodeReply::Ready(_) | NodeReply::Creating(_) => AttemptResult::Accepted,
            NodeReply::Indeterminate => AttemptResult::Unknown,
            NodeReply::NoWarm { .. } => AttemptResult::Stale,
            NodeReply::Failed { class, .. } => match class {
                FailureClass::HostFault => AttemptResult::Fault,
                FailureClass::Ambiguous => AttemptResult::Unknown,
                FailureClass::Refused | FailureClass::GuestFault | FailureClass::Invalid => {
                    AttemptResult::Refused
                }
            },
            NodeReply::Rejected(refusal) => match refusal.code() {
                RejectionCode::CapacityUnavailable => AttemptResult::Capacity,
                RejectionCode::NodeBusy
                | RejectionCode::NodeDraining
                | RejectionCode::WarmCeiling => AttemptResult::Busy,
                RejectionCode::StaleGeneration
                | RejectionCode::OfferInvalidOrExpired
                | RejectionCode::NodeIncarnationMismatch => AttemptResult::Stale,
                RejectionCode::NodeFault => AttemptResult::Fault,
                _ => AttemptResult::Refused,
            },
        }
    }
}

/// What a node's refusal said against itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
#[label(name = "what")]
pub enum WireRepair {
    /// Busy, with no wait.
    BusyWithoutWait,
    /// A wait beside another code than busy.
    WaitOfAnotherCode,
    /// Busy with, or failing over, a fixed trait of the node.
    FixedSubject,
}

impl WireRepair {
    pub(crate) fn of(repair: Repair) -> Self {
        match repair {
            Repair::BusyWithoutWait => WireRepair::BusyWithoutWait,
            Repair::WaitOfAnotherCode => WireRepair::WaitOfAnotherCode,
            Repair::FixedSubject => WireRepair::FixedSubject,
        }
    }
}

/// The labels of an attempt.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
pub struct AttemptLabels {
    /// How it went out.
    pub mechanism: Mechanism,
    /// What the node answered.
    pub result: AttemptResult,
}

impl From<(Mechanism, AttemptResult)> for AttemptLabels {
    fn from((mechanism, result): (Mechanism, AttemptResult)) -> Self {
        AttemptLabels { mechanism, result }
    }
}

/// How a wait ticket, or an offer, ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
pub enum WaitEnd {
    /// Its offer was redeemed.
    Redeemed,
    /// The node refused the ticket, or this replica declined the offer.
    Declined,
    /// Its time ended.
    Expired,
    /// This replica cancelled it.
    Cancelled,
    /// The node ended it.
    Terminated,
    /// The node's channel ended.
    NodeLost,
}

impl From<TicketTerminalReason> for WaitEnd {
    fn from(reason: TicketTerminalReason) -> Self {
        match reason {
            TicketTerminalReason::Cancelled => WaitEnd::Cancelled,
            TicketTerminalReason::TicketExpired => WaitEnd::Expired,
            TicketTerminalReason::GenerationSuperseded | TicketTerminalReason::NodeDraining => {
                WaitEnd::Terminated
            }
        }
    }
}

/// Why a create went back to the queue.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
pub enum Requeue {
    /// No node had room.
    NoRoom,
    /// Its tickets brought no offer in time.
    Reprobe,
    /// The nodes it asked refused.
    Refused,
    /// The host failed after it took the create.
    HostFault,
    /// Its node was lost, left or has no record of it.
    NodeLost,
    /// Every node it could use waits for a trial's end.
    Trial,
    /// The channel ended before it was sent, or under every ticket.
    ChannelEnded,
    /// The sandbox of stock an offer named was gone or did not serve.
    NoStock,
}

/// Why an operation went on without an attempt: how often two sandboxes are possible.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
pub enum PassedOver {
    /// Its node was silent and could not be reached.
    NodeLost,
    /// Its node left the membership.
    NodeLeft,
    /// Its node has no record of it.
    NoRecord,
    /// The create's deadline passed.
    Deadline,
}

/// Why a sandbox is a stray.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
pub enum StrayReason {
    /// Its node took the create after the operation went on, and still builds it.
    StillCreating,
    /// It was ready after the operation went on.
    LateReady,
    /// It was ready before its cancel arrived.
    CancelledReady,
    /// The replica holds no operation of it.
    UnknownOperation,
}

/// The phase of a local charge.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
pub enum Charge {
    /// Admitted; no node took it yet.
    Admitted,
    /// A node took it; no report shows it yet.
    Creating,
    /// Its outcome is unknown.
    Indeterminate,
}

impl From<ChargePhase> for Charge {
    fn from(phase: ChargePhase) -> Self {
        match phase {
            ChargePhase::Admitted => Charge::Admitted,
            ChargePhase::Creating => Charge::Creating,
            ChargePhase::Indeterminate => Charge::Indeterminate,
        }
    }
}

/// Where the operations the engine holds are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
pub enum OperationsIn {
    /// Waiting for admission.
    Queued,
    /// Admitted, and not ended.
    Sent,
    /// Ended, and kept for their facts.
    Ended,
}

/// The pressure of a request shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
pub enum ShapeState {
    /// Creates go direct, and stock may be built.
    Low,
    /// Creates go direct.
    Suspect,
    /// Creates wait on tickets.
    High,
}

impl From<Pressure> for ShapeState {
    fn from(pressure: Pressure) -> Self {
        match pressure {
            Pressure::Low => ShapeState::Low,
            Pressure::Suspect => ShapeState::Suspect,
            Pressure::High => ShapeState::High,
        }
    }
}

/// How a create's walk of the node list ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
pub enum WalkEnd {
    /// It found the nodes it looked for.
    Found,
    /// It read the list to its end.
    Exhausted,
    /// The list was ranked whole.
    Whole,
}

/// What an answer says of a node.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
pub enum Evidence {
    /// It failed.
    Fault,
    /// It was busy.
    Busy,
    /// It did what it was asked.
    Success,
}

/// Why a node was asked for a full report.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
pub enum Resync {
    /// The report builds on a state the replica does not hold.
    Gap,
    /// The state after the report has another digest.
    Digest,
    /// The report names an entry the replica does not know.
    UnknownEntry,
}

/// Why a node's placement channel ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
#[label(name = "reason")]
pub enum ChannelEnd {
    /// The node, or this replica, was done with it.
    Closed,
    /// The connection broke.
    Transport,
    /// A frame broke the contract.
    Refused,
    /// No full report came within three beats of a gap in the state.
    NoFullReport,
}

impl ChannelEnd {
    pub(crate) fn of(error: &PlacementError) -> Self {
        use agentrun_fact_wire::Error as FactError;
        match error {
            PlacementError::Facts {
                source: FactError::NoFullReport { .. },
                ..
            } => ChannelEnd::NoFullReport,
            _ => ChannelEnd::Refused,
        }
    }
}

/// How a take of warm stock ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
pub enum Take {
    /// It got a sandbox.
    Taken,
    /// No node this replica sees holds stock of the key.
    NoneHeld,
    /// The node had none left, or refused.
    Refused,
    /// The node did not answer.
    Unanswered,
    /// It was reserved and never sent.
    Refunded,
}

/// The least or the greatest value since the last scrape; a scrape starts it again at the value
/// recorded last.
#[derive(Debug)]
struct Extreme {
    last: AtomicI64,
    /// The extreme since the scrape.
    kept: AtomicI64,
}

impl Extreme {
    const fn new() -> Self {
        Extreme {
            last: AtomicI64::new(0),
            kept: AtomicI64::new(0),
        }
    }

    fn scrape(&self) -> i64 {
        self.kept
            .swap(self.last.load(Ordering::Relaxed), Ordering::Relaxed)
    }
}

macro_rules! extreme_family {
    ($(#[$doc:meta])* $name:ident, $keep:ident) => {
        $(#[$doc])*
        #[derive(Debug)]
        pub struct $name {
            descriptor: Descriptor,
            value: Extreme,
        }

        impl $name {
            /// A family at zero.
            pub const fn new(descriptor: Descriptor) -> Self {
                $name { descriptor, value: Extreme::new() }
            }

            /// Records the value now.
            pub fn record(&self, value: i64) {
                self.value.last.store(value, Ordering::Relaxed);
                self.value.kept.$keep(value, Ordering::Relaxed);
            }
        }

        impl MetricFamily for $name {
            fn descriptor(&self) -> &Descriptor {
                &self.descriptor
            }

            fn kind(&self) -> MetricKind {
                MetricKind::Gauge
            }

            fn label_names(&self) -> &'static [&'static str] {
                &[]
            }

            fn label_value(&self, _series: usize, _label: usize) -> &'static str {
                ""
            }

            fn visit(&self, visitor: &mut dyn FnMut(usize, Sample<'_>)) {
                visitor(0, Sample::Gauge(self.value.scrape()));
            }
        }
    };
}

extreme_family!(
    /// A gauge of the lowest value since the last scrape.
    Lowest,
    fetch_min
);
extreme_family!(
    /// A gauge of the largest value since the last scrape.
    Largest,
    fetch_max
);

const STEP_EDGES: [f64; 16] = [
    0.000_05, 0.000_1, 0.000_25, 0.000_5, 0.001, 0.002_5, 0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5,
    1.0, 5.0, 30.0,
];

const TURN_EDGES: [f64; 10] = [
    0.000_01, 0.000_05, 0.000_1, 0.000_5, 0.001, 0.005, 0.01, 0.05, 0.1, 1.0,
];

/// The placement engine's families.
#[derive(Collection, Debug)]
#[metrics(prefix = "agentrun_placement_")]
pub struct PlacementMetrics {
    /// The fewest nodes the replica saw live since the last scrape.
    pub live_nodes_lowest: Lowest,
    /// The most results and answers that waited for the engine since the last scrape.
    pub result_backlog_largest: Largest,
    /// The longest a node report waited to be applied since the last scrape.
    pub fact_slot_oldest_milliseconds: Largest,
    /// The time each step of a placement took; none includes the node's start.
    #[metric(buckets = STEP_EDGES)]
    pub step_seconds: Histogram<16, Step, { Step::CARDINALITY }>,
    /// The time each part of an engine's turn took.
    #[metric(buckets = TURN_EDGES)]
    pub turn_seconds: Histogram<10, TurnPart, { TurnPart::CARDINALITY }>,
    /// Admission rounds.
    pub rounds_total: Counter,
    /// Grants the rounds made.
    pub grants_total: Counter,
    /// Creates the engine could not queue or dispatch.
    pub dispatch_errors_total: Counter,
    /// Times the fairness made its sums again from the charges it holds.
    pub fairness_rebuilds_total: Counter,
    /// Nodes a create's walk looked at.
    pub nodes_assessed_total: Counter,
    /// Walks of the node list, by how they ended.
    pub walks_total: Counter<WalkEnd, { WalkEnd::CARDINALITY }>,
    /// Attempts sent to nodes, by what the node answered.
    pub attempts_total: Counter<AttemptLabels, { AttemptLabels::CARDINALITY }>,
    /// Wait tickets, by how they ended.
    pub tickets_total: Counter<WaitEnd, { WaitEnd::CARDINALITY }>,
    /// Offers, by how they ended.
    pub offers_total: Counter<WaitEnd, { WaitEnd::CARDINALITY }>,
    /// Creates that went back to the queue, by why.
    pub requeues_total: Counter<Requeue, { Requeue::CARDINALITY }>,
    /// Builds of stock no node was asked for: room for them was scarce or not known to be there.
    pub stock_builds_declined_total: Counter,
    /// Attempts an operation went on without, by why.
    pub attempts_passed_over_total: Counter<PassedOver, { PassedOver::CARDINALITY }>,
    /// Sandboxes nobody asked for any more, by why.
    pub strays_total: Counter<StrayReason, { StrayReason::CARDINALITY }>,
    /// Placed sandboxes whose caller was gone before it had its answer: each is a stray.
    pub undelivered_total: Counter,
    /// Answers of nodes that named a sandbox they were not asked for.
    pub foreign_answers_total: Counter,
    /// Creates a node refused because their deadline had passed while this replica's clock left them
    /// more than clocks may differ by: a node's clock runs ahead.
    pub clock_skew_refusals_total: Counter,
    /// Ticket waits asked anew because their queue of events was full.
    pub wait_events_lost_total: Counter,
    /// Refusals that contradicted themselves, by what was read without; zero for nodes of this
    /// build.
    pub wire_repaired_total: Counter<WireRepair, { WireRepair::CARDINALITY }>,
    /// The local charges held; zero in a cell at rest.
    pub charges: Gauge<Charge, { Charge::CARDINALITY }>,
    /// The operations held.
    pub operations: Gauge<OperationsIn, { OperationsIn::CARDINALITY }>,
    /// The request shapes tracked, by their pressure.
    pub pressure_shapes: Gauge<ShapeState, { ShapeState::CARDINALITY }>,
    /// Answers weighed on the fault board, by what they say of the node.
    pub node_evidence_total: Counter<Evidence, { Evidence::CARDINALITY }>,
    /// Nodes no create is sent to but a trial.
    pub tripped_nodes: Gauge,
    /// Nodes ranked behind the healthy ones.
    pub degraded_nodes: Gauge,
    /// Subjects held against a node.
    pub fault_subjects: Gauge,
    /// Full reports asked for, by why.
    pub state_resyncs_total: Counter<Resync, { Resync::CARDINALITY }>,
    /// Dials that opened no placement channel.
    pub dials_failed_total: Counter,
    /// Placement channels that ended, by why.
    pub channels_ended_total: Counter<ChannelEnd, { ChannelEnd::CARDINALITY }>,
    /// Takes of warm stock, by how they ended.
    pub takes_total: Counter<Take, { Take::CARDINALITY }>,
}

/// The process's placement families; a process registers them with its registry.
pub static PLACEMENT_METRICS: PlacementMetrics = PlacementMetrics::new();

#[cfg(test)]
#[path = "metrics.test.rs"]
mod tests;
