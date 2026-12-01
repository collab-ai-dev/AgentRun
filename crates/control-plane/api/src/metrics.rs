//! The API server's metric families. The binary registers [`API_METRICS`] with its registry.

use agentrun_metrics::{Collection, Counter, LabelSet};

/// A rate-limited route group.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "group")]
pub enum GroupLabel {
    List,
    Read,
    Create,
    Delete,
    Ticket,
    Mutate,
    PausePerSandbox,
}

/// Whether a limiter refuses or only counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "mode")]
pub enum ModeLabel {
    Enforced,
    Shadow,
}

/// What a check decided.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "decision")]
pub enum DecisionLabel {
    Allowed,
    Limited,
}

/// The labels of a checked request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
pub struct RateLabels {
    pub group: GroupLabel,
    pub mode: ModeLabel,
    pub decision: DecisionLabel,
}

/// How owner resolution ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "step")]
pub enum ResolutionStep {
    /// The local view's hint, proved by its node.
    LocalView,
    /// The shared directory's hint, proved by its node.
    Directory,
    /// The node the tag names.
    TagNode,
    /// The anchor.
    Anchor,
    /// Refused before any lookup, or not resolved.
    Unresolved,
}

/// The API server's families.
#[derive(Collection)]
#[metrics(prefix = "agentrun_api_")]
pub struct ApiMetrics {
    /// Each request a tenant rate limit checked, by group, mode and decision.
    pub rate_limit_requests_total: Counter<RateLabels, { RateLabels::CARDINALITY }>,
    /// Owner resolutions, by the step that answered.
    pub owner_resolutions_total: Counter<ResolutionStep, { ResolutionStep::CARDINALITY }>,
}

/// The process's API server families.
pub static API_METRICS: ApiMetrics = ApiMetrics::new();

/// The API server's closed set of edge events.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "event")]
pub enum ApiEvent {
    /// A request carried an ID that is not a UUID.
    InvalidRequestId,
    /// A reload was refused whole.
    ReloadRefused,
    /// The replica booted from its boot snapshot.
    BootFromSnapshot,
}

impl agentrun_telemetry::EdgeEvent for ApiEvent {
    const INVALID_REQUEST_ID: Self = ApiEvent::InvalidRequestId;
}

/// `agentrun_events_total{event}` of the API server.
pub static API_EVENTS: agentrun_telemetry::EventSeries<ApiEvent, { ApiEvent::CARDINALITY }> =
    agentrun_telemetry::EventSeries::new(agentrun_telemetry::EVENTS_TOTAL);

/// The request series of the API server's listener.
pub static API_REQUESTS: agentrun_telemetry::RequestSeries =
    agentrun_telemetry::RequestSeries::new();

impl std::fmt::Debug for ApiMetrics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ApiMetrics").finish_non_exhaustive()
    }
}
