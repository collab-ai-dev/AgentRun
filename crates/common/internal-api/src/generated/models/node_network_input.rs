// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// NodeNetworkInput : Authorized portable inputs. The node derives the effective digest after applying its platform restrictions. Inline content is a create attachment; stored bindings retain only its immutable digest.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeNetworkInput {
    #[serde(rename = "egress_mode")]
    pub egress_mode: models::EgressMode,
    #[serde(rename = "required_capabilities")]
    pub required_capabilities: Vec<models::NodeNetworkRequirement>,
    #[serde(rename = "adapter_profile_version")]
    pub adapter_profile_version: u32,
    #[serde(rename = "inspection")]
    pub inspection: models::NetworkInspectionProfile,
    #[serde(rename = "policy")]
    pub policy: models::NetworkPolicyBinding,
    #[serde(rename = "inline", skip_serializing_if = "Option::is_none")]
    pub inline: Option<models::NetworkPolicyDocument>,
    #[serde(rename = "dns", skip_serializing_if = "Option::is_none")]
    pub dns: Option<models::NetworkDns>,
}

impl NodeNetworkInput {
    /// Authorized portable inputs. The node derives the effective digest after applying its platform restrictions. Inline content is a create attachment; stored bindings retain only its immutable digest.
    pub fn new(
        egress_mode: models::EgressMode,
        required_capabilities: Vec<models::NodeNetworkRequirement>,
        adapter_profile_version: u32,
        inspection: models::NetworkInspectionProfile,
        policy: models::NetworkPolicyBinding,
    ) -> NodeNetworkInput {
        NodeNetworkInput {
            egress_mode,
            required_capabilities,
            adapter_profile_version,
            inspection,
            policy,
            inline: None,
            dns: None,
        }
    }
}
