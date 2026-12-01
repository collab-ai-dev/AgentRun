// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeContactRecord {
    #[serde(rename = "instance")]
    pub instance: models::NodeInstanceKey,
    #[serde(rename = "cell_id")]
    pub cell_id: String,
    #[serde(rename = "fence")]
    pub fence: u64,
    #[serde(rename = "observed_at")]
    pub observed_at: i64,
}

impl NodeContactRecord {
    pub fn new(
        instance: models::NodeInstanceKey,
        cell_id: String,
        fence: u64,
        observed_at: i64,
    ) -> NodeContactRecord {
        NodeContactRecord {
            instance,
            cell_id,
            fence,
            observed_at,
        }
    }
}
