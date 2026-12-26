//! The families of a process that serves with this crate.

use agentrun_metrics::{Collection, Counter, Gauge, LabelSet};

/// Why the server ended a connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "reason")]
pub enum Cut {
    /// The head of a request took too long.
    Head,
    /// No request was open for long.
    Idle,
    /// No byte moved while a request was open.
    Stuck,
}

/// What the process's small listeners do.
#[derive(Collection, Debug)]
#[metrics(prefix = "agentrun_http_")]
pub struct ServerMetrics {
    /// Connections open.
    pub connections: Gauge,
    /// Times that a listener took no connection because all its places were taken.
    pub connection_waits_total: Counter,
    /// Connections that the server ended, by the bound they met.
    pub connections_cut_total: Counter<Cut, { Cut::CARDINALITY }>,
}

/// The process's families.
pub static METRICS: ServerMetrics = ServerMetrics::new();
