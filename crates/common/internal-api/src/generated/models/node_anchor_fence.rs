// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeAnchorFence {
    #[serde(rename = "instance")]
    pub instance: models::NodeInstanceKey,
    #[serde(rename = "probe")]
    pub probe: models::NodeProbe,
    #[serde(rename = "last_contact_at")]
    pub last_contact_at: i64,
    #[serde(rename = "cell_id")]
    pub cell_id: String,
    #[serde(rename = "reap_fence")]
    pub reap_fence: u64,
}

impl NodeAnchorFence {
    pub fn new(
        instance: models::NodeInstanceKey,
        probe: models::NodeProbe,
        last_contact_at: i64,
        cell_id: String,
        reap_fence: u64,
    ) -> NodeAnchorFence {
        NodeAnchorFence {
            instance,
            probe,
            last_contact_at,
            cell_id,
            reap_fence,
        }
    }
}
