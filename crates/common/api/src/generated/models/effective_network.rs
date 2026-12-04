// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// EffectiveNetwork : The network in force: the effective egress mode, adapter profile, inspection, policy digest and selection, DNS servers and binding revision.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct EffectiveNetwork {
    #[serde(rename = "egress_mode")]
    pub egress_mode: models::EgressMode,
    #[serde(rename = "adapter_profile_version")]
    pub adapter_profile_version: u32,
    #[serde(rename = "inspection")]
    pub inspection: models::NetworkInspectionProfile,
    #[serde(rename = "policy_digest")]
    pub policy_digest: String,
    #[serde(rename = "policy")]
    pub policy: models::NetworkPolicySelection,
    #[serde(rename = "dns", skip_serializing_if = "Option::is_none")]
    pub dns: Option<models::NetworkDns>,
    #[serde(rename = "binding_revision")]
    pub binding_revision: u64,
}

impl EffectiveNetwork {
    /// The network in force: the effective egress mode, adapter profile, inspection, policy digest and selection, DNS servers and binding revision.
    pub fn new(
        egress_mode: models::EgressMode,
        adapter_profile_version: u32,
        inspection: models::NetworkInspectionProfile,
        policy_digest: String,
        policy: models::NetworkPolicySelection,
        binding_revision: u64,
    ) -> EffectiveNetwork {
        EffectiveNetwork {
            egress_mode,
            adapter_profile_version,
            inspection,
            policy_digest,
            policy,
            dns: None,
            binding_revision,
        }
    }
}
