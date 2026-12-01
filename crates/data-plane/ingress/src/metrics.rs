//! The public ingress's metric families. The binary registers [`METRICS`] with its registry.

use agentrun_error::DataPlaneCode;
use agentrun_metrics::{Collection, Counter, Gauge, LabelSet};

/// A data-plane code the ingress answered itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "code")]
pub enum AnswerCode {
    InvalidIngressRequest,
    InvalidCapability,
    CapabilityExpired,
    UnsupportedCapabilityVersion,
    CapabilityScopeDenied,
    SdkPortNeedsSdkOrigin,
    NotFound,
    ExplicitResumeRequired,
    OwnerUnresolved,
    Unsupported,
    Gone,
    ConnectionLimit,
    OwnerUnavailable,
    RouteClosed,
}

impl From<DataPlaneCode> for AnswerCode {
    fn from(code: DataPlaneCode) -> Self {
        match code {
            DataPlaneCode::InvalidIngressRequest => AnswerCode::InvalidIngressRequest,
            DataPlaneCode::InvalidCapability => AnswerCode::InvalidCapability,
            DataPlaneCode::CapabilityExpired => AnswerCode::CapabilityExpired,
            DataPlaneCode::UnsupportedCapabilityVersion => AnswerCode::UnsupportedCapabilityVersion,
            DataPlaneCode::CapabilityScopeDenied => AnswerCode::CapabilityScopeDenied,
            DataPlaneCode::SdkPortNeedsSdkOrigin => AnswerCode::SdkPortNeedsSdkOrigin,
            DataPlaneCode::NotFound => AnswerCode::NotFound,
            DataPlaneCode::ExplicitResumeRequired => AnswerCode::ExplicitResumeRequired,
            DataPlaneCode::OwnerUnresolved => AnswerCode::OwnerUnresolved,
            DataPlaneCode::Unsupported => AnswerCode::Unsupported,
            DataPlaneCode::Gone => AnswerCode::Gone,
            DataPlaneCode::ConnectionLimit => AnswerCode::ConnectionLimit,
            DataPlaneCode::OwnerUnavailable => AnswerCode::OwnerUnavailable,
            DataPlaneCode::RouteClosed => AnswerCode::RouteClosed,
        }
    }
}

/// How one send to an owner ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "outcome")]
pub enum ForwardOutcome {
    /// The owner answered; the answer went to the client.
    Answered,
    /// The owner switched protocols; the streams are bridged.
    Upgraded,
    /// The owner answered a marked `not_here`.
    NotHere,
    /// No connection to the owner opened.
    Unreachable,
    /// The request went and no answer came.
    Failed,
    /// The owner's answer did not start within the handshake timeout.
    TimedOut,
}

/// Where an owner was found.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "source")]
pub enum LookupSource {
    /// The route cache.
    Cache,
    /// The node the sandbox ID's tag names.
    Tag,
    /// An API server.
    Api,
}

/// The public ingress's families.
#[derive(Collection)]
#[metrics(prefix = "agentrun_ingress_")]
pub struct IngressMetrics {
    /// Requests the ingress answered itself, by data-plane code.
    pub refusals_total: Counter<AnswerCode, { AnswerCode::CARDINALITY }>,
    /// Sends to owners, by how they ended.
    pub forwards_total: Counter<ForwardOutcome, { ForwardOutcome::CARDINALITY }>,
    /// Owner candidates, by where they were found.
    pub lookups_total: Counter<LookupSource, { LookupSource::CARDINALITY }>,
    /// Relays holding a connection permit.
    pub relays: Gauge,
    /// Bridged upgrades.
    pub tunnels: Gauge,
    /// Nodes in the node table.
    pub node_table_nodes: Gauge,
    /// Node table refreshes that failed.
    pub node_table_refresh_failures_total: Counter,
}

impl std::fmt::Debug for IngressMetrics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IngressMetrics")
            .field("relays", &self.relays.value())
            .field("tunnels", &self.tunnels.value())
            .finish_non_exhaustive()
    }
}

/// The process's ingress families.
pub static METRICS: IngressMetrics = IngressMetrics::new();
