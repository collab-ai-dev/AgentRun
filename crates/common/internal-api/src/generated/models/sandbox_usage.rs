// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// SandboxUsage : One reading of a running sandbox's counters, which its node takes when it is asked and keeps nowhere. Every counter counts from the start of the run that execution_id names, and starts again from zero with the next run: a resume, a restore or a move. A rate is the difference of two readings of one run over the difference of their sampled_at_ms.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SandboxUsage {
    #[serde(rename = "sandbox_id")]
    pub sandbox_id: String,
    #[serde(rename = "execution_id")]
    pub execution_id: agentrun_identity::Uuid,
    #[serde(rename = "sampled_at_ms")]
    pub sampled_at_ms: u64,
    #[serde(rename = "host")]
    pub host: models::SandboxHostUsage,
    #[serde(rename = "network", skip_serializing_if = "Option::is_none")]
    pub network: Option<models::SandboxNetworkUsage>,
    #[serde(rename = "guest", skip_serializing_if = "Option::is_none")]
    pub guest: Option<models::SandboxGuestUsage>,
    #[serde(rename = "envd", skip_serializing_if = "Option::is_none")]
    pub envd: Option<models::SandboxEnvdUsage>,
    /// Set while the node's periodic check finds the guest's agent not answering: since when, by the node's clock. The node reports it and ends nothing.
    #[serde(
        rename = "agent_unresponsive_since_ms",
        skip_serializing_if = "Option::is_none"
    )]
    pub agent_unresponsive_since_ms: Option<u64>,
}

impl SandboxUsage {
    /// One reading of a running sandbox's counters, which its node takes when it is asked and keeps nowhere. Every counter counts from the start of the run that execution_id names, and starts again from zero with the next run: a resume, a restore or a move. A rate is the difference of two readings of one run over the difference of their sampled_at_ms.
    pub fn new(
        sandbox_id: String,
        execution_id: agentrun_identity::Uuid,
        sampled_at_ms: u64,
        host: models::SandboxHostUsage,
    ) -> SandboxUsage {
        SandboxUsage {
            sandbox_id,
            execution_id,
            sampled_at_ms,
            host,
            network: None,
            guest: None,
            envd: None,
            agent_unresponsive_since_ms: None,
        }
    }
}
