// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// NetworkPolicyVersion : One exact version of a tenant's network policy.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct NetworkPolicyVersion {
    #[serde(rename = "policy_id")]
    pub policy_id: String,
    #[serde(rename = "version")]
    pub version: String,
    #[serde(rename = "digest")]
    pub digest: String,
    #[serde(rename = "state")]
    pub state: models::NetworkPolicyVersionState,
    #[serde(rename = "document")]
    pub document: models::NetworkPolicyDocument,
    #[serde(rename = "created_at_ms")]
    pub created_at_ms: u64,
    /// When the version was revoked; revocation is irreversible.
    #[serde(rename = "revoked_at_ms", deserialize_with = "Option::deserialize")]
    pub revoked_at_ms: Option<u64>,
}

impl NetworkPolicyVersion {
    /// One exact version of a tenant's network policy.
    pub fn new(
        policy_id: String,
        version: String,
        digest: String,
        state: models::NetworkPolicyVersionState,
        document: models::NetworkPolicyDocument,
        created_at_ms: u64,
        revoked_at_ms: Option<u64>,
    ) -> NetworkPolicyVersion {
        NetworkPolicyVersion {
            policy_id,
            version,
            digest,
            state,
            document,
            created_at_ms,
            revoked_at_ms,
        }
    }
}
