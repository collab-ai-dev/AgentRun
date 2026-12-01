// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeRollbackRequest {
    #[serde(rename = "mutation")]
    pub mutation: models::NodeMutationRequest,
    #[serde(rename = "execution_id")]
    pub execution_id: agentrun_identity::Uuid,
    #[serde(rename = "remote_memory")]
    pub remote_memory: Vec<models::RemoteMemoryBackend>,
    #[serde(rename = "rootfs")]
    pub rootfs: Vec<models::RootfsRealization>,
    #[serde(rename = "source")]
    pub source: models::AuthorizedArtifactDescriptor,
}

impl NodeRollbackRequest {
    pub fn new(
        mutation: models::NodeMutationRequest,
        execution_id: agentrun_identity::Uuid,
        remote_memory: Vec<models::RemoteMemoryBackend>,
        rootfs: Vec<models::RootfsRealization>,
        source: models::AuthorizedArtifactDescriptor,
    ) -> NodeRollbackRequest {
        NodeRollbackRequest {
            mutation,
            execution_id,
            remote_memory,
            rootfs,
            source,
        }
    }
}
