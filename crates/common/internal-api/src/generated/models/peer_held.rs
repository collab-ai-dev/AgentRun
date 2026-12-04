// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PeerHeld {
    #[serde(rename = "root")]
    pub root: String,
    #[serde(rename = "holders")]
    pub holders: Vec<models::NodeInstanceKey>,
}

impl PeerHeld {
    pub fn new(root: String, holders: Vec<models::NodeInstanceKey>) -> PeerHeld {
        PeerHeld { root, holders }
    }
}
