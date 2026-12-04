//! The network process's own families. The process registers [`METRICS`] in its registry.

use agentrun_metrics::{Collection, Counter, Gauge, LabelSet};

/// Why a session was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
pub enum RefusalLabel {
    /// The route's lifecycle state takes no session.
    State,
    /// The control process holds the guest's data plane.
    Held,
    /// A connection bound.
    Limit,
    /// The ticket, the forwarded metadata or the request.
    Request,
    /// The node does not hold the sandbox, or has heard no full state.
    Route,
    /// The guest, its agent or a wake.
    Guest,
}

/// How a wait for a route on its way to running ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
pub enum WaitOutcome {
    /// The route moved on within the bound.
    Moved,
    /// The bound passed first.
    TimedOut,
}

/// How a wake of a paused sandbox ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
pub enum WakeLabel {
    /// The control process resumed it.
    Resumed,
    /// The control process refused the resume.
    Refused,
    /// No answer within the bound, or no control connection.
    Unanswered,
}

/// The direction of relayed bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
pub enum Direction {
    /// From the client to the guest.
    Up,
    /// From the guest to the client.
    Down,
}

/// The network process's families.
#[derive(Collection)]
#[metrics(prefix = "agentrun_net_")]
pub struct IngressMetrics {
    /// Sessions refused, by reason.
    pub session_refusals_total: Counter<RefusalLabel, { RefusalLabel::CARDINALITY }>,
    /// Requests that met a route on its way to running, by how the wait ended.
    pub session_route_waits_total: Counter<WaitOutcome, { WaitOutcome::CARDINALITY }>,
    /// Sessions open.
    pub sessions_open: Gauge,
    /// Wakes of paused sandboxes asked of the control process, by outcome.
    pub wakes_total: Counter<WakeLabel, { WakeLabel::CARDINALITY }>,
    /// Bytes relayed between clients and guests, by direction.
    pub relay_bytes_total: Counter<Direction, { Direction::CARDINALITY }>,
    /// Drained closes of SDK routes acknowledged.
    pub sdk_closes_total: Counter,
    /// Network channel connections the process refused or ended for a broken rule.
    pub channel_refusals_total: Counter,
}

impl std::fmt::Debug for IngressMetrics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IngressMetrics")
            .field("sessions_open", &self.sessions_open.value())
            .finish_non_exhaustive()
    }
}

/// The network process's metrics.
pub static METRICS: IngressMetrics = IngressMetrics::new();
