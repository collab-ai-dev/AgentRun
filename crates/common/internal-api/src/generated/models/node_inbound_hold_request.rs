// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeInboundHoldRequest {
    #[serde(rename = "migration_id")]
    pub migration_id: agentrun_identity::Uuid,
    #[serde(rename = "template_ref")]
    pub template_ref: String,
    #[serde(rename = "resources")]
    pub resources: models::ResourceRequest,
    #[serde(rename = "egress_mode")]
    pub egress_mode: models::EgressMode,
    #[serde(rename = "ceiling_secs")]
    pub ceiling_secs: u32,
    #[serde(rename = "mounts", skip_serializing_if = "Option::is_none")]
    pub mounts: Option<std::collections::HashMap<String, u32>>,
    #[serde(rename = "toolkit_images", skip_serializing_if = "Option::is_none")]
    pub toolkit_images: Option<Vec<models::PushedToolkit>>,
}

impl NodeInboundHoldRequest {
    pub fn new(
        migration_id: agentrun_identity::Uuid,
        template_ref: String,
        resources: models::ResourceRequest,
        egress_mode: models::EgressMode,
        ceiling_secs: u32,
    ) -> NodeInboundHoldRequest {
        NodeInboundHoldRequest {
            migration_id,
            template_ref,
            resources,
            egress_mode,
            ceiling_secs,
            mounts: None,
            toolkit_images: None,
        }
    }
}
