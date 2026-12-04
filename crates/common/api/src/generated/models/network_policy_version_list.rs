// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct NetworkPolicyVersionList {
    #[serde(rename = "versions")]
    pub versions: Vec<models::NetworkPolicyVersion>,
    /// The cursor of the next page; null at the end.
    #[serde(rename = "next_cursor", deserialize_with = "Option::deserialize")]
    pub next_cursor: Option<String>,
}

impl NetworkPolicyVersionList {
    pub fn new(
        versions: Vec<models::NetworkPolicyVersion>,
        next_cursor: Option<String>,
    ) -> NetworkPolicyVersionList {
        NetworkPolicyVersionList {
            versions,
            next_cursor,
        }
    }
}
