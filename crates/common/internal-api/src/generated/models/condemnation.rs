// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Condemnation {
    #[serde(rename = "origin_id")]
    pub origin_id: String,
    #[serde(rename = "condemnation_id")]
    pub condemnation_id: u64,
    #[serde(rename = "fence")]
    pub fence: u64,
    #[serde(rename = "holder")]
    pub holder: String,
    #[serde(rename = "mode")]
    pub mode: models::CondemnationMode,
    #[serde(rename = "state")]
    pub state: models::CondemnationState,
    #[serde(rename = "listed_at")]
    pub listed_at: i64,
    #[serde(rename = "candidates")]
    pub candidates: Vec<String>,
    #[serde(rename = "doomed")]
    pub doomed: Vec<String>,
    #[serde(rename = "acknowledged")]
    pub acknowledged: Vec<models::NodeInstanceKey>,
    #[serde(rename = "artifacts")]
    pub artifacts: Vec<String>,
    #[serde(rename = "deleted")]
    pub deleted: bool,
    #[serde(rename = "created_at")]
    pub created_at: i64,
    #[serde(rename = "decided_at", deserialize_with = "Option::deserialize")]
    pub decided_at: Option<i64>,
    #[serde(rename = "purged_at", deserialize_with = "Option::deserialize")]
    pub purged_at: Option<i64>,
}

impl Condemnation {
    pub fn new(
        origin_id: String,
        condemnation_id: u64,
        fence: u64,
        holder: String,
        mode: models::CondemnationMode,
        state: models::CondemnationState,
        listed_at: i64,
        candidates: Vec<String>,
        doomed: Vec<String>,
        acknowledged: Vec<models::NodeInstanceKey>,
        artifacts: Vec<String>,
        deleted: bool,
        created_at: i64,
        decided_at: Option<i64>,
        purged_at: Option<i64>,
    ) -> Condemnation {
        Condemnation {
            origin_id,
            condemnation_id,
            fence,
            holder,
            mode,
            state,
            listed_at,
            candidates,
            doomed,
            acknowledged,
            artifacts,
            deleted,
            created_at,
            decided_at,
            purged_at,
        }
    }
}
