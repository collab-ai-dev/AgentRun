// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NetworkPolicyPin {
    #[serde(rename = "reference")]
    pub reference: models::NetworkPolicyReference,
    #[serde(rename = "content_digest")]
    pub content_digest: String,
}

impl NetworkPolicyPin {
    pub fn new(
        reference: models::NetworkPolicyReference,
        content_digest: String,
    ) -> NetworkPolicyPin {
        NetworkPolicyPin {
            reference,
            content_digest,
        }
    }
}
