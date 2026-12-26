// Generated from specs/openapi/e2b.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SandboxNetworkConfig {
    /// Addresses, CIDRs and domain patterns. A domain needs a deny of `0.0.0.0/0`.
    #[serde(rename = "allowOut", skip_serializing_if = "Option::is_none")]
    pub allow_out: Option<Vec<String>>,
    /// Addresses and CIDRs; a domain is refused.
    #[serde(rename = "denyOut", skip_serializing_if = "Option::is_none")]
    pub deny_out: Option<Vec<String>>,
    /// Accepted and ignored.
    #[serde(rename = "allowPublicTraffic", skip_serializing_if = "Option::is_none")]
    pub allow_public_traffic: Option<bool>,
    /// Not served; refused.
    #[serde(rename = "maskRequestHost", skip_serializing_if = "Option::is_none")]
    pub mask_request_host: Option<String>,
    /// Not served; refused unless it is empty.
    #[serde(rename = "rules", skip_serializing_if = "Option::is_none")]
    pub rules: Option<serde_json::Value>,
}

impl SandboxNetworkConfig {
    pub fn new() -> SandboxNetworkConfig {
        SandboxNetworkConfig {
            allow_out: None,
            deny_out: None,
            allow_public_traffic: None,
            mask_request_host: None,
            rules: None,
        }
    }
}
