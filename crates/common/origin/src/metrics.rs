//! The origin client's metrics. A process registers [`METRICS`] in its registry.

use agentrun_metrics::{Collection, Counter, Gauge, LabelSet};

use crate::refusal::Refusal;

/// How one origin request ended.
#[derive(Clone, Copy, Debug, LabelSet)]
pub enum RequestOutcome {
    /// An answer the caller reads (success or a status it handles).
    Answered,
    /// Every attempt failed.
    Failed,
    /// The origin refused the credential.
    Refused,
}

/// How a fetch of a credential ended.
#[derive(Clone, Copy, Debug, LabelSet)]
pub enum CredentialFetch {
    /// The source gave another credential than the one held.
    Fresh,
    /// The source gave the one held.
    Same,
    /// The source failed.
    Failed,
}

/// The origin client's families.
#[derive(Collection)]
#[metrics(prefix = "agentrun_origin_")]
pub struct OriginMetrics {
    /// Requests to a durable origin, by how they ended.
    pub requests_total: Counter<RequestOutcome, { RequestOutcome::CARDINALITY }>,
    /// Origins found down now: their readers wait and one tries them each second.
    pub down: Gauge,
    /// Times an origin was found down.
    pub outages_total: Counter,
    /// Requests that a signing origin refused (`401`, `403`), by what it refused.
    pub refusals_total: Counter<Refusal, { Refusal::CARDINALITY }>,
    /// Fetches of a credential from its file or command, by how they ended.
    pub credential_fetches_total: Counter<CredentialFetch, { CredentialFetch::CARDINALITY }>,
    /// Attempts of a request sent again after a transient failure.
    pub retries_total: Counter,
    /// Bodies given up because the origin fell silent in the middle of one, each with its
    /// connection.
    pub stalled_bodies_total: Counter,
    /// Bodies as silent as those, waited for all the same: too many had been given up of late.
    pub stalls_waited_total: Counter,
    /// Bytes stored on a durable origin.
    pub uploaded_bytes_total: Counter,
    /// Objects found already present, so not stored again.
    pub already_present_total: Counter,
    /// Copies the fenced delete deleted.
    pub deleted_copies_total: Counter,
    /// Delete batches a fence or a short lease stopped.
    pub delete_batches_stopped_total: Counter,
}

impl std::fmt::Debug for OriginMetrics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OriginMetrics")
            .field("retries_total", &self.retries_total.value())
            .field("uploaded_bytes_total", &self.uploaded_bytes_total.value())
            .finish_non_exhaustive()
    }
}

/// The process's origin client metrics.
pub static METRICS: OriginMetrics = OriginMetrics::new();
