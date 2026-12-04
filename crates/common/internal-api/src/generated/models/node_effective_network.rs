// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeEffectiveNetwork {
    #[serde(rename = "egress_mode")]
    pub egress_mode: models::EgressMode,
    #[serde(rename = "policy_digest")]
    pub policy_digest: String,
    #[serde(rename = "required_capabilities")]
    pub required_capabilities: Vec<models::NodeNetworkRequirement>,
    #[serde(rename = "adapter_profile_version")]
    pub adapter_profile_version: u32,
    #[serde(rename = "inspection")]
    pub inspection: models::NetworkInspectionProfile,
    #[serde(rename = "policy")]
    pub policy: models::NetworkPolicyBinding,
    #[serde(rename = "binding_revision")]
    pub binding_revision: u64,
    #[serde(rename = "dns", skip_serializing_if = "Option::is_none")]
    pub dns: Option<models::NetworkDns>,
}

impl NodeEffectiveNetwork {
    pub fn new(
        egress_mode: models::EgressMode,
        policy_digest: String,
        required_capabilities: Vec<models::NodeNetworkRequirement>,
        adapter_profile_version: u32,
        inspection: models::NetworkInspectionProfile,
        policy: models::NetworkPolicyBinding,
        binding_revision: u64,
    ) -> NodeEffectiveNetwork {
        NodeEffectiveNetwork {
            egress_mode,
            policy_digest,
            required_capabilities,
            adapter_profile_version,
            inspection,
            policy,
            binding_revision,
            dns: None,
        }
    }
}
