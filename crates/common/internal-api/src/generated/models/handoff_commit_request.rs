// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HandoffCommitRequest {
    #[serde(rename = "commit")]
    pub commit: models::ArchiveCommitRequest,
    #[serde(rename = "handoff")]
    pub handoff: models::HandoffPlan,
    #[serde(rename = "peers")]
    pub peers: models::PeerHeld,
    #[serde(rename = "source_ms", skip_serializing_if = "Option::is_none")]
    pub source_ms: Option<u64>,
}

impl HandoffCommitRequest {
    pub fn new(
        commit: models::ArchiveCommitRequest,
        handoff: models::HandoffPlan,
        peers: models::PeerHeld,
    ) -> HandoffCommitRequest {
        HandoffCommitRequest {
            commit,
            handoff,
            peers,
            source_ms: None,
        }
    }
}
