// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CondemnationRecordRequest {
    #[serde(rename = "holder")]
    pub holder: String,
    #[serde(rename = "fence")]
    pub fence: u64,
    #[serde(rename = "mode")]
    pub mode: models::CondemnationMode,
    #[serde(rename = "listed_at")]
    pub listed_at: i64,
    #[serde(rename = "deleted_before")]
    pub deleted_before: i64,
    #[serde(rename = "candidates")]
    pub candidates: Vec<String>,
}

impl CondemnationRecordRequest {
    pub fn new(
        holder: String,
        fence: u64,
        mode: models::CondemnationMode,
        listed_at: i64,
        deleted_before: i64,
        candidates: Vec<String>,
    ) -> CondemnationRecordRequest {
        CondemnationRecordRequest {
            holder,
            fence,
            mode,
            listed_at,
            deleted_before,
            candidates,
        }
    }
}
