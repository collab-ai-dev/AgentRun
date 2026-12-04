// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeNoticeRequest {
    #[serde(rename = "kind")]
    pub kind: models::NodeNoticeKind,
    #[serde(rename = "subject")]
    pub subject: String,
    #[serde(rename = "node_id")]
    pub node_id: String,
    #[serde(rename = "instance_uid", deserialize_with = "Option::deserialize")]
    pub instance_uid: Option<agentrun_identity::Uuid>,
    #[serde(rename = "tenant_id")]
    pub tenant_id: String,
}

impl NodeNoticeRequest {
    pub fn new(
        kind: models::NodeNoticeKind,
        subject: String,
        node_id: String,
        instance_uid: Option<agentrun_identity::Uuid>,
        tenant_id: String,
    ) -> NodeNoticeRequest {
        NodeNoticeRequest {
            kind,
            subject,
            node_id,
            instance_uid,
            tenant_id,
        }
    }
}
