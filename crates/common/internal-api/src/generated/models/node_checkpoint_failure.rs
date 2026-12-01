// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeCheckpointFailure {
    #[serde(rename = "snapshot")]
    pub snapshot: models::NodeCheckpointSnapshotState,
    #[serde(rename = "artifact_id", deserialize_with = "Option::deserialize")]
    pub artifact_id: Option<String>,
    #[serde(rename = "parent")]
    pub parent: models::NodeCheckpointParentState,
    #[serde(rename = "execution_id", deserialize_with = "Option::deserialize")]
    pub execution_id: Option<agentrun_identity::Uuid>,
    #[serde(rename = "error")]
    pub error: models::InternalError,
}

impl NodeCheckpointFailure {
    pub fn new(
        snapshot: models::NodeCheckpointSnapshotState,
        artifact_id: Option<String>,
        parent: models::NodeCheckpointParentState,
        execution_id: Option<agentrun_identity::Uuid>,
        error: models::InternalError,
    ) -> NodeCheckpointFailure {
        NodeCheckpointFailure {
            snapshot,
            artifact_id,
            parent,
            execution_id,
            error,
        }
    }
}
