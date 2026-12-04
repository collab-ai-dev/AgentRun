// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// NetworkPolicyBinding : Exact immutable inputs and their roles. The mandatory epoch is the tenant authority epoch and cannot decrease within a live run. Content identity alone grants no authority. A missing grant group is neutral; an explicitly empty group allows nothing.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NetworkPolicyBinding {
    #[serde(rename = "mandatory_epoch")]
    pub mandatory_epoch: u64,
    #[serde(rename = "ceiling", skip_serializing_if = "Option::is_none")]
    pub ceiling: Option<models::NetworkPolicyPin>,
    #[serde(rename = "restrictions")]
    pub restrictions: Vec<models::NetworkPolicyPin>,
    #[serde(rename = "grants", skip_serializing_if = "Option::is_none")]
    pub grants: Option<Vec<models::NetworkPolicyPin>>,
    #[serde(rename = "inline_digest", skip_serializing_if = "Option::is_none")]
    pub inline_digest: Option<String>,
}

impl NetworkPolicyBinding {
    /// Exact immutable inputs and their roles. The mandatory epoch is the tenant authority epoch and cannot decrease within a live run. Content identity alone grants no authority. A missing grant group is neutral; an explicitly empty group allows nothing.
    pub fn new(
        mandatory_epoch: u64,
        restrictions: Vec<models::NetworkPolicyPin>,
    ) -> NetworkPolicyBinding {
        NetworkPolicyBinding {
            mandatory_epoch,
            ceiling: None,
            restrictions,
            grants: None,
            inline_digest: None,
        }
    }
}
