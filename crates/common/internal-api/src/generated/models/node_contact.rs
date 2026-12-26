// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeContact {
    #[serde(rename = "instance")]
    pub instance: models::NodeInstanceKey,
    #[serde(rename = "observed_at")]
    pub observed_at: i64,
}

impl NodeContact {
    pub fn new(instance: models::NodeInstanceKey, observed_at: i64) -> NodeContact {
        NodeContact {
            instance,
            observed_at,
        }
    }
}
