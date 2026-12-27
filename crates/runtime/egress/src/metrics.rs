//! An egress worker's families. The worker registers [`METRICS`] in its registry.

use agentrun_metrics::{Collection, Counter, Gauge, LabelSet};

/// How an audit record ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
pub enum AuditOutcome {
    /// Appended to the file.
    Written,
    /// Dropped: the queue was full or the write failed.
    Dropped,
}

/// What a flow was recognized as.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
pub enum FlowKind {
    Dns,
    Http,
    Tls,
    Opaque,
    Udp,
    Icmp,
    Forward,
}

/// How a flow's decision went.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
pub enum FlowDecision {
    Allowed,
    Denied,
    /// Refused at the sandbox's own number of flows.
    SandboxFlows,
    /// Refused past the sandbox's part, with the worker's common places taken.
    WorkerFlows,
    /// Refused at the sandbox's own number of UDP tuples.
    SandboxUdpTuples,
    /// Refused past the sandbox's part of the UDP tuples, with the common ones taken.
    WorkerUdpTuples,
    /// Refused with every source port to the destination taken.
    UdpPorts,
    /// A DNS query dropped past the ones of its sandbox that wait.
    SandboxDnsQueries,
    /// An echo request dropped past the sandbox's own number of pings.
    SandboxEchoes,
    /// A datagram dropped because its session's mailbox is full.
    Capacity,
}

/// A flow's kind and decision.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
pub struct FlowLabel {
    pub kind: FlowKind,
    pub decision: FlowDecision,
}

/// The worker's families.
#[derive(Collection)]
#[metrics(prefix = "agentrun_egress_")]
pub struct EgressMetrics {
    /// Audit records, by outcome.
    pub audit_records_total: Counter<AuditOutcome, { AuditOutcome::CARDINALITY }>,
    /// Flows judged, by kind and decision.
    pub flows_total: Counter<FlowLabel, { FlowLabel::CARDINALITY }>,
    /// Denials held back from the log by its bound; every denial is still counted.
    pub denial_log_held_total: Counter,
    /// Admissions served.
    pub admissions: Gauge,
    /// Flows open.
    pub flows_open: Gauge,
    /// UDP tuples, open or cooling.
    pub udp_tuples: Gauge,
    /// The host's UDP ports that the worker holds.
    pub udp_ports_leased: Gauge,
    /// The times a UDP session wanted a port more and the host had none left for its workers.
    pub udp_port_shortages_total: Counter,
}

impl std::fmt::Debug for EgressMetrics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EgressMetrics")
            .field("admissions", &self.admissions.value())
            .field("flows_open", &self.flows_open.value())
            .finish_non_exhaustive()
    }
}

/// The worker's metrics.
pub static METRICS: EgressMetrics = EgressMetrics::new();

/// Counts a flow's decision.
pub(crate) fn count(kind: FlowKind, decision: FlowDecision) {
    METRICS.flows_total.with(FlowLabel { kind, decision }).inc();
}
