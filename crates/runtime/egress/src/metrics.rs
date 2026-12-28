//! An egress worker's families. The worker registers [`METRICS`] in its registry.

use agentrun_metrics::{Collection, Counter, Gauge, Histogram, LabelSet};

/// How an audit record ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
pub enum AuditOutcome {
    /// Appended to the file.
    Written,
    /// Dropped: the queue was full.
    QueueFull,
    /// Lost: the file took nothing.
    WriteFailed,
}

/// How a TCP connect to a destination that was allowed went.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
pub enum ConnectOutcome {
    Connected,
    /// The destination answered with a reset.
    Refused,
    /// No answer within the bound of a connect.
    TimedOut,
    /// No way there, or an ICMP error on it.
    Unreachable,
    /// The host has no source port left to this destination.
    NoPort,
    Failed,
}

/// How the relay of a TCP flow ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
pub enum RelayOutcome {
    /// As its two ends wanted.
    Whole,
    /// One end reset its connection.
    Reset,
    /// One end took nothing more.
    Stalled,
    /// Its admission ended, or a live update denied it.
    Cut,
}

/// How a guest's DNS query was answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
pub enum DnsOutcome {
    /// With a server's answer.
    Answered,
    /// Refused: the name is not allowed, or is none.
    QueryRefused,
    /// Refused: an address or an alias of the answer is not allowed.
    AnswerRefused,
    /// Refused: the answer is not one to the query, or not one that all read alike.
    AnswerInvalid,
    /// Refused: no server answered in time.
    Unanswered,
    /// Refused: the node may ask none of the network's servers.
    NoServer,
}

/// Where the addresses of a name that a flow claimed came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
pub enum LookupOutcome {
    /// From the cache.
    Cached,
    /// From a lookup that another flow had begun.
    Joined,
    /// From a server.
    Resolved,
    /// From nowhere: no server gave an answer of use.
    Failed,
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
    /// To a server of the node's own, one of a live mount.
    Forward,
    /// To the worker's own server of toolkits and exports.
    Export,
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

/// What a guest asked the export server for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
pub enum Procedure {
    Getattr,
    Lookup,
    Access,
    Readlink,
    Read,
    Readdir,
    Readdirplus,
    /// A mount's calls, those about the file system as a whole, and those that are refused.
    Other,
}

/// From an answer out of the page cache to one that waits for a slow disk.
const EXPORT_EDGES: [f64; 12] = [
    0.000_005, 0.000_01, 0.000_025, 0.000_05, 0.000_1, 0.000_25, 0.001, 0.005, 0.025, 0.1, 0.5, 1.0,
];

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
    /// Connects to destinations that were allowed, by outcome.
    pub connects_total: Counter<ConnectOutcome, { ConnectOutcome::CARDINALITY }>,
    /// Relayed TCP flows that ended, by how.
    pub relays_total: Counter<RelayOutcome, { RelayOutcome::CARDINALITY }>,
    /// Guests' DNS queries, by outcome.
    pub dns_queries_total: Counter<DnsOutcome, { DnsOutcome::CARDINALITY }>,
    /// Lookups of names that HTTP and TLS flows claimed, by where the answer came from.
    pub lookups_total: Counter<LookupOutcome, { LookupOutcome::CARDINALITY }>,
    /// Datagrams that the kernel dropped because the queue of their socket was full.
    pub udp_receive_drops_total: Counter,
    /// Admissions that the worker refused.
    pub admissions_refused_total: Counter,
    /// Images of an admission's export table that the node did not hand over: the files of their
    /// entries cannot be read.
    pub export_images_lost_total: Counter,
    /// The time of each call to the export server, from the call whole to its reply ready, by
    /// what it asked.
    #[metric(buckets = EXPORT_EDGES)]
    pub export_call_seconds: Histogram<12, Procedure, { Procedure::CARDINALITY }>,
    /// The part of it that the call waited for a place to read.
    #[metric(buckets = EXPORT_EDGES)]
    pub export_wait_seconds: Histogram<12>,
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

/// Counts how a connect went.
pub(crate) fn count_connect<T>(result: &std::io::Result<T>) {
    use std::io::ErrorKind;
    let outcome = match result {
        Ok(_) => ConnectOutcome::Connected,
        Err(error) => match error.kind() {
            ErrorKind::ConnectionRefused => ConnectOutcome::Refused,
            ErrorKind::TimedOut => ConnectOutcome::TimedOut,
            ErrorKind::HostUnreachable | ErrorKind::NetworkUnreachable => {
                ConnectOutcome::Unreachable
            }
            ErrorKind::AddrNotAvailable => ConnectOutcome::NoPort,
            _ => ConnectOutcome::Failed,
        },
    };
    METRICS.connects_total.with(outcome).inc();
}
