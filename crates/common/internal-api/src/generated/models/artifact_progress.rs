// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArtifactProgress {
    #[serde(rename = "state")]
    pub state: models::ArtifactProgressState,
    #[serde(rename = "manifest_digest", deserialize_with = "Option::deserialize")]
    pub manifest_digest: Option<String>,
    #[serde(rename = "ready_revision", deserialize_with = "Option::deserialize")]
    pub ready_revision: Option<u64>,
    #[serde(rename = "error", deserialize_with = "Option::deserialize")]
    pub error: Option<String>,
    /// Of a fork: when its coordinator recorded the seal, Unix milliseconds. Its children have their time from then on.
    #[serde(rename = "sealed_at", skip_serializing_if = "Option::is_none")]
    pub sealed_at: Option<i64>,
}

impl ArtifactProgress {
    pub fn new(
        state: models::ArtifactProgressState,
        manifest_digest: Option<String>,
        ready_revision: Option<u64>,
        error: Option<String>,
    ) -> ArtifactProgress {
        ArtifactProgress {
            state,
            manifest_digest,
            ready_revision,
            error,
            sealed_at: None,
        }
    }
}
