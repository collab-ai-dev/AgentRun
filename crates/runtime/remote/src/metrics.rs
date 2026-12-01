//! The remote process's own families, named `agentrun_remote_<name>`.

use agentrun_metrics::{Collection, Counter, Gauge};

/// The remote process's families.
#[derive(Collection)]
#[metrics(prefix = "agentrun_remote_")]
pub struct RemoteMetrics {
    /// Backings served.
    pub backings: Gauge,
    /// The process's start, in seconds since the epoch: a change means a restart.
    pub start_time_seconds: Gauge,
    /// How long the process's shared state last left its probe unanswered, in seconds.
    pub unanswered_seconds: Gauge,
    /// Held-manifest entries the process could not read and did not hold.
    pub held_manifests_refused_total: Counter,
    /// Channel connections refused before their request was read.
    pub channel_refusals_total: Counter,
    /// Requests answered `Unsupported`.
    pub channel_unsupported_total: Counter,
    /// Peer connections dialed.
    pub peer_dials_total: Counter,
    /// Microseconds spent dialing peers.
    pub peer_dial_micros_total: Counter,
    /// Reads that reused a kept peer connection.
    pub peer_connection_reuses_total: Counter,
    /// Seeds of holders taken.
    pub peer_seeds_total: Counter,
    /// Peer reads served.
    pub peer_serve_requests: Counter,
    /// Bytes served to peers.
    pub peer_serve_bytes: Counter,
    /// Peer reads answered busy.
    pub peer_serve_busy: Counter,
    /// Background peer reads answered busy.
    pub peer_serve_busy_background: Counter,
    /// Peer reads refused by authorization.
    pub peer_serve_unauthorized: Counter,
    /// Peer reads of what this node does not hold.
    pub peer_serve_not_held: Counter,
    /// Peer reads of what this node holds and could not read.
    pub peer_serve_read_failures: Counter,
    /// Objects a fill brought in whole.
    pub fill_objects_total: Counter,
    /// Bytes a fill brought in.
    pub fill_bytes_total: Counter,
    /// Objects a fill failed.
    pub fill_failures_total: Counter,
    /// Flattens that ended flattened.
    pub flattens_total: Counter,
}

impl std::fmt::Debug for RemoteMetrics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RemoteMetrics")
            .field("backings", &self.backings.value())
            .finish_non_exhaustive()
    }
}

/// The process's families.
pub static METRICS: RemoteMetrics = RemoteMetrics::new();
