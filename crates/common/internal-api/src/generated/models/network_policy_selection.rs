// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// NetworkPolicySelection : At most 16 total named references, each pinned to an exact version. Restriction policies and inline content intersect. An explicit grant group forms one additional union, intersected with every restriction. All explicit denies win. There are no recursive or floating references.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NetworkPolicySelection {
    #[serde(rename = "restrictions")]
    pub restrictions: Vec<models::NetworkPolicyReference>,
    #[serde(rename = "grants", skip_serializing_if = "Option::is_none")]
    pub grants: Option<Vec<models::NetworkPolicyReference>>,
    #[serde(rename = "inline", skip_serializing_if = "Option::is_none")]
    pub inline: Option<models::NetworkPolicyDocument>,
}

impl NetworkPolicySelection {
    /// At most 16 total named references, each pinned to an exact version. Restriction policies and inline content intersect. An explicit grant group forms one additional union, intersected with every restriction. All explicit denies win. There are no recursive or floating references.
    pub fn new(restrictions: Vec<models::NetworkPolicyReference>) -> NetworkPolicySelection {
        NetworkPolicySelection {
            restrictions,
            grants: None,
            inline: None,
        }
    }
}
