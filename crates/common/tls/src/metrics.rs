//! The metric families of the cell's transport.

use agentrun_metrics::{Collection, Counter, Gauge, LabelSet, Registry};

/// How a try to take changed files ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "result")]
pub enum RenewalResult {
    /// The new certificate or CA is in use.
    Renewed,
    /// The files hold what is in use.
    Unchanged,
    /// The files were refused; what was in use still is.
    Refused,
}

/// How a connection that a TLS listener accepted got to its end or through its handshake.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "result")]
pub enum HandshakeResult {
    /// It ran in full.
    Full,
    /// It took up a session of before.
    Resumed,
    /// It failed: no TLS, or a peer that this process does not take.
    Failed,
    /// The peer's first message did not come in time.
    HelloTimeout,
    /// The rest did not come in time, or no place for it was free in time.
    Timeout,
    /// The peer's address had too many of them: the connection was closed as it came.
    Crowded,
}

/// The families of a process that holds a transport identity.
#[derive(Collection, Debug)]
#[metrics(prefix = "agentrun_tls_")]
pub struct TlsMetrics {
    /// Handshakes of the process's listeners, by how they ended.
    pub handshakes_total: Counter<HandshakeResult, { HandshakeResult::CARDINALITY }>,
    /// Connections of the process's listeners whose handshake has not ended.
    pub waiting: Gauge,
    /// Connections of the process's clients that reached the most a connection may live and are
    /// given to no new request.
    pub retired_total: Counter,
    /// Tries to take the identity's files again, by how they ended.
    pub renewals_total: Counter<RenewalResult, { RenewalResult::CARDINALITY }>,
    /// The end of the certificate in use, in Unix seconds; the soonest one of a process with more
    /// than one identity, and 0 for none.
    pub certificate_not_after_timestamp_seconds: Gauge,
}

/// The process's families.
pub static METRICS: TlsMetrics = TlsMetrics::new();

/// Registers the families in the registry of a process.
pub fn register_metrics(registry: &Registry) {
    registry.register_collection(&METRICS);
}
