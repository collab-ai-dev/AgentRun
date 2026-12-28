// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct Toolkit {
    #[serde(rename = "toolkit_id")]
    pub toolkit_id: String,
    #[serde(rename = "state")]
    pub state: models::ToolkitState,
    #[serde(rename = "digest", skip_serializing_if = "Option::is_none")]
    pub digest: Option<String>,
    #[serde(rename = "size_bytes", skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
    /// Whether nodes hold the image ahead of starts.
    #[serde(rename = "pushed")]
    pub pushed: bool,
    /// Why the build failed, as its operation says; of a failed toolkit only.
    #[serde(rename = "error", skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(rename = "description", skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(rename = "created_at_ms")]
    pub created_at_ms: u64,
}

impl Toolkit {
    pub fn new(
        toolkit_id: String,
        state: models::ToolkitState,
        pushed: bool,
        created_at_ms: u64,
    ) -> Toolkit {
        Toolkit {
            toolkit_id,
            state,
            digest: None,
            size_bytes: None,
            pushed,
            error: None,
            description: None,
            created_at_ms,
        }
    }
}
