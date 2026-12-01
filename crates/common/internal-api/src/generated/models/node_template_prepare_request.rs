// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeTemplatePrepareRequest {
    #[serde(rename = "mutation")]
    pub mutation: models::NodeMutationRequest,
    #[serde(rename = "sandbox_id")]
    pub sandbox_id: String,
    #[serde(rename = "workload")]
    pub workload: models::NodeWorkload,
    #[serde(rename = "resources")]
    pub resources: models::ResourceRequest,
    #[serde(rename = "artifact_id")]
    pub artifact_id: String,
    #[serde(rename = "class", deserialize_with = "Option::deserialize")]
    pub class: Option<models::NodeClass>,
    #[serde(rename = "memory_compression", skip_serializing_if = "Option::is_none")]
    pub memory_compression: Option<models::MemoryCompression>,
    /// Whether the node fills the chains the build's guests read into its hydration store while they run, where its configuration fills running guests' chains. False fills nothing for this build, its recording restore included, and fills no image before the build. A build whose guest maps its images directly then maps the devices that serve them, and is refused where the VMM cannot.
    #[serde(rename = "hydrate", skip_serializing_if = "Option::is_none")]
    pub hydrate: Option<bool>,
}

impl NodeTemplatePrepareRequest {
    pub fn new(
        mutation: models::NodeMutationRequest,
        sandbox_id: String,
        workload: models::NodeWorkload,
        resources: models::ResourceRequest,
        artifact_id: String,
        class: Option<models::NodeClass>,
    ) -> NodeTemplatePrepareRequest {
        NodeTemplatePrepareRequest {
            mutation,
            sandbox_id,
            workload,
            resources,
            artifact_id,
            class,
            memory_compression: None,
            hydrate: None,
        }
    }
}
