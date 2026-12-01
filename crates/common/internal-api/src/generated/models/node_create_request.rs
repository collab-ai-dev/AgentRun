// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeCreateRequest {
    #[serde(rename = "request_id")]
    pub request_id: agentrun_identity::Uuid,
    #[serde(rename = "expected_instance")]
    pub expected_instance: models::NodeInstanceKey,
    #[serde(rename = "resources")]
    pub resources: models::ResourceRequest,
    #[serde(rename = "workload")]
    pub workload: models::NodeWorkload,
    #[serde(rename = "not_after", skip_serializing_if = "Option::is_none")]
    pub not_after: Option<u64>,
}

impl NodeCreateRequest {
    pub fn new(
        request_id: agentrun_identity::Uuid,
        expected_instance: models::NodeInstanceKey,
        resources: models::ResourceRequest,
        workload: models::NodeWorkload,
    ) -> NodeCreateRequest {
        NodeCreateRequest {
            request_id,
            expected_instance,
            resources,
            workload,
            not_after: None,
        }
    }
}
