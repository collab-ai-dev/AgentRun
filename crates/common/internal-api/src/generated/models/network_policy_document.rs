// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// NetworkPolicyDocument : A finite immutable policy with no recursive references. Explicit denies override every grant. Canonical normalization sorts and deduplicates unordered fields before calculating the portable content digest. The serialized input and normalized representation must each fit 1 MiB.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NetworkPolicyDocument {
    #[serde(rename = "allow")]
    pub allow: models::NetworkPolicyAllow,
    #[serde(rename = "deny")]
    pub deny: Vec<models::NetworkPolicyRule>,
    #[serde(rename = "audit", skip_serializing_if = "Option::is_none")]
    pub audit: Option<models::NetworkPolicyAudit>,
}

impl NetworkPolicyDocument {
    /// A finite immutable policy with no recursive references. Explicit denies override every grant. Canonical normalization sorts and deduplicates unordered fields before calculating the portable content digest. The serialized input and normalized representation must each fit 1 MiB.
    pub fn new(
        allow: models::NetworkPolicyAllow,
        deny: Vec<models::NetworkPolicyRule>,
    ) -> NetworkPolicyDocument {
        NetworkPolicyDocument {
            allow,
            deny,
            audit: None,
        }
    }
}
