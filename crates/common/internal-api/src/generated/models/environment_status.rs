// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnvironmentStatus {
    #[serde(rename = "epoch")]
    pub epoch: String,
    #[serde(rename = "revision")]
    pub revision: u64,
    #[serde(rename = "names")]
    pub names: Vec<String>,
    #[serde(rename = "agent_applied")]
    pub agent_applied: bool,
    #[serde(rename = "file_applied")]
    pub file_applied: bool,
    /// Whether the SDK daemon holds the revision; absent where the sandbox runs none or it is pending.
    #[serde(rename = "envd_applied", skip_serializing_if = "Option::is_none")]
    pub envd_applied: Option<bool>,
    /// Set while the SDK daemon starts or is replaced; it takes the whole map before its route opens.
    #[serde(rename = "envd_pending", skip_serializing_if = "Option::is_none")]
    pub envd_pending: Option<bool>,
    #[serde(rename = "operation_id", skip_serializing_if = "Option::is_none")]
    pub operation_id: Option<agentrun_identity::Uuid>,
    #[serde(rename = "failure", skip_serializing_if = "Option::is_none")]
    pub failure: Option<String>,
    #[serde(rename = "reader_gid", skip_serializing_if = "Option::is_none")]
    pub reader_gid: Option<u64>,
}

impl EnvironmentStatus {
    pub fn new(
        epoch: String,
        revision: u64,
        names: Vec<String>,
        agent_applied: bool,
        file_applied: bool,
    ) -> EnvironmentStatus {
        EnvironmentStatus {
            epoch,
            revision,
            names,
            agent_applied,
            file_applied,
            envd_applied: None,
            envd_pending: None,
            operation_id: None,
            failure: None,
            reader_gid: None,
        }
    }
}
