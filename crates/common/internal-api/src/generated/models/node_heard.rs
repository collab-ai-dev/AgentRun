// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeHeard {
    #[serde(rename = "instance")]
    pub instance: models::NodeInstanceKey,
    /// Since the last frame of this incarnation on its placement channel, also where the channel ended since; null where this server never had one.
    #[serde(rename = "silent_ms", deserialize_with = "Option::deserialize")]
    pub silent_ms: Option<u64>,
}

impl NodeHeard {
    pub fn new(instance: models::NodeInstanceKey, silent_ms: Option<u64>) -> NodeHeard {
        NodeHeard {
            instance,
            silent_ms,
        }
    }
}
