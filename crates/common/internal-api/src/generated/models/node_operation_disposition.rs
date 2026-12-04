// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeOperationDisposition {
    #[serde(rename = "operation_id")]
    pub operation_id: agentrun_identity::Uuid,
    #[serde(rename = "disposition")]
    pub disposition: models::Disposition,
    #[serde(rename = "phase")]
    pub phase: models::NodeOperationPhase,
    #[serde(rename = "execution_id", deserialize_with = "Option::deserialize")]
    pub execution_id: Option<agentrun_identity::Uuid>,
    #[serde(rename = "sandbox", deserialize_with = "Option::deserialize")]
    pub sandbox: Option<models::NodeSandboxRecord>,
    #[serde(rename = "pause_sealed", deserialize_with = "Option::deserialize")]
    pub pause_sealed: Option<models::NodePauseSealed>,
    #[serde(
        rename = "fork_source_sealed",
        deserialize_with = "Option::deserialize"
    )]
    pub fork_source_sealed: Option<models::NodeForkSourceSealed>,
    #[serde(
        rename = "checkpoint_failure",
        deserialize_with = "Option::deserialize"
    )]
    pub checkpoint_failure: Option<models::NodeCheckpointFailure>,
    #[serde(rename = "error", deserialize_with = "Option::deserialize")]
    pub error: Option<models::InternalError>,
    #[serde(rename = "updated_at")]
    pub updated_at: i64,
    #[serde(
        rename = "template_published",
        deserialize_with = "Option::deserialize"
    )]
    pub template_published: Option<models::NodeTemplatePublished>,
}

impl NodeOperationDisposition {
    pub fn new(
        operation_id: agentrun_identity::Uuid,
        disposition: models::Disposition,
        phase: models::NodeOperationPhase,
        execution_id: Option<agentrun_identity::Uuid>,
        sandbox: Option<models::NodeSandboxRecord>,
        pause_sealed: Option<models::NodePauseSealed>,
        fork_source_sealed: Option<models::NodeForkSourceSealed>,
        checkpoint_failure: Option<models::NodeCheckpointFailure>,
        error: Option<models::InternalError>,
        updated_at: i64,
        template_published: Option<models::NodeTemplatePublished>,
    ) -> NodeOperationDisposition {
        NodeOperationDisposition {
            operation_id,
            disposition,
            phase,
            execution_id,
            sandbox,
            pause_sealed,
            fork_source_sealed,
            checkpoint_failure,
            error,
            updated_at,
            template_published,
        }
    }
}
