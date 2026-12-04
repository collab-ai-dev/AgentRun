// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// NetworkPolicyRule : Fields are conjunctive; entries within a destination list are alternatives. At least one nonempty domains or cidrs list is required. Ports restrict TCP or UDP only. A domain matches authenticated proxy evidence, never a guest-supplied name without destination-address verification. Opaque TLS exposes SNI only; a rule does not constrain encrypted HTTP authorities.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NetworkPolicyRule {
    #[serde(rename = "domains", skip_serializing_if = "Option::is_none")]
    pub domains: Option<Vec<String>>,
    #[serde(rename = "cidrs", skip_serializing_if = "Option::is_none")]
    pub cidrs: Option<Vec<String>>,
    #[serde(rename = "transport")]
    pub transport: models::NetworkPolicyTransport,
    #[serde(rename = "ports", skip_serializing_if = "Option::is_none")]
    pub ports: Option<Vec<models::NetworkPolicyPortRange>>,
}

impl NetworkPolicyRule {
    /// Fields are conjunctive; entries within a destination list are alternatives. At least one nonempty domains or cidrs list is required. Ports restrict TCP or UDP only. A domain matches authenticated proxy evidence, never a guest-supplied name without destination-address verification. Opaque TLS exposes SNI only; a rule does not constrain encrypted HTTP authorities.
    pub fn new(transport: models::NetworkPolicyTransport) -> NetworkPolicyRule {
        NetworkPolicyRule {
            domains: None,
            cidrs: None,
            transport,
            ports: None,
        }
    }
}
