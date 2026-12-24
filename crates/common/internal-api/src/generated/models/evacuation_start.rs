// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EvacuationStart {
    #[serde(rename = "node_id")]
    pub node_id: String,
    #[serde(rename = "instance_uid")]
    pub instance_uid: agentrun_identity::Uuid,
    #[serde(rename = "deadline_at")]
    pub deadline_at: i64,
    #[serde(rename = "on_timeout", skip_serializing_if = "Option::is_none")]
    pub on_timeout: Option<models::HandoffOnTimeout>,
}

impl EvacuationStart {
    pub fn new(
        node_id: String,
        instance_uid: agentrun_identity::Uuid,
        deadline_at: i64,
    ) -> EvacuationStart {
        EvacuationStart {
            node_id,
            instance_uid,
            deadline_at,
            on_timeout: None,
        }
    }
}
