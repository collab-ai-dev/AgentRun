// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MigrationRequest {
    #[serde(rename = "sandbox_id")]
    pub sandbox_id: String,
    #[serde(rename = "target_node_id", deserialize_with = "Option::deserialize")]
    pub target_node_id: Option<String>,
    #[serde(rename = "source_node_id", deserialize_with = "Option::deserialize")]
    pub source_node_id: Option<String>,
    #[serde(rename = "on_timeout", skip_serializing_if = "Option::is_none")]
    pub on_timeout: Option<models::HandoffOnTimeout>,
}

impl MigrationRequest {
    pub fn new(
        sandbox_id: String,
        target_node_id: Option<String>,
        source_node_id: Option<String>,
    ) -> MigrationRequest {
        MigrationRequest {
            sandbox_id,
            target_node_id,
            source_node_id,
            on_timeout: None,
        }
    }
}
