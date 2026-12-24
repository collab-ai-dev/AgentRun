// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NetworkPolicySyncResponse {
    #[serde(rename = "cursor")]
    pub cursor: models::NetworkPolicyCursor,
    #[serde(rename = "has_more")]
    pub has_more: bool,
    /// A bounded baseline starts: the cursor named another scope or epoch, or preceded the retained changes.
    #[serde(rename = "reset")]
    pub reset: bool,
    #[serde(rename = "changes")]
    pub changes: Vec<models::NetworkPolicyMetadata>,
    /// Every required version, even one older than the cursor or newer than the round's fixed watermark.
    #[serde(rename = "required")]
    pub required: Vec<models::NetworkPolicyRecord>,
    /// Every version asked for that `required` does not have. The cursor moves all the same: what it passes is in the answer.
    #[serde(rename = "missing")]
    pub missing: Vec<models::NetworkPolicyMissing>,
}

impl NetworkPolicySyncResponse {
    pub fn new(
        cursor: models::NetworkPolicyCursor,
        has_more: bool,
        reset: bool,
        changes: Vec<models::NetworkPolicyMetadata>,
        required: Vec<models::NetworkPolicyRecord>,
        missing: Vec<models::NetworkPolicyMissing>,
    ) -> NetworkPolicySyncResponse {
        NetworkPolicySyncResponse {
            cursor,
            has_more,
            reset,
            changes,
            required,
            missing,
        }
    }
}
