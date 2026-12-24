// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NetworkInput {
    #[serde(rename = "egress_mode")]
    pub egress_mode: models::EgressMode,
    /// 1 is the only version there is, and a request that names another is refused. An answer may name another, which an earlier release took.
    #[serde(rename = "adapter_profile_version")]
    pub adapter_profile_version: u32,
    #[serde(rename = "inspection")]
    pub inspection: models::NetworkInspectionProfile,
    #[serde(rename = "policy")]
    pub policy: models::NetworkPolicySelection,
    #[serde(rename = "dns", skip_serializing_if = "Option::is_none")]
    pub dns: Option<models::NetworkDns>,
}

impl NetworkInput {
    pub fn new(
        egress_mode: models::EgressMode,
        adapter_profile_version: u32,
        inspection: models::NetworkInspectionProfile,
        policy: models::NetworkPolicySelection,
    ) -> NetworkInput {
        NetworkInput {
            egress_mode,
            adapter_profile_version,
            inspection,
            policy,
            dns: None,
        }
    }
}
