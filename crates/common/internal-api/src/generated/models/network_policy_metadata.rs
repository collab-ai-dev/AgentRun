// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NetworkPolicyMetadata {
    #[serde(rename = "tenant_id")]
    pub tenant_id: String,
    #[serde(rename = "reference")]
    pub reference: models::NetworkPolicyReference,
    #[serde(rename = "content_digest")]
    pub content_digest: String,
    #[serde(rename = "state")]
    pub state: models::NetworkPolicyVersionState,
    #[serde(rename = "revision")]
    pub revision: u64,
    #[serde(rename = "catalog_epoch")]
    pub catalog_epoch: agentrun_identity::Uuid,
}

impl NetworkPolicyMetadata {
    pub fn new(
        tenant_id: String,
        reference: models::NetworkPolicyReference,
        content_digest: String,
        state: models::NetworkPolicyVersionState,
        revision: u64,
        catalog_epoch: agentrun_identity::Uuid,
    ) -> NetworkPolicyMetadata {
        NetworkPolicyMetadata {
            tenant_id,
            reference,
            content_digest,
            state,
            revision,
            catalog_epoch,
        }
    }
}
