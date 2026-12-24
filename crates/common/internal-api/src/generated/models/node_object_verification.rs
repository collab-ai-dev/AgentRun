// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeObjectVerification {
    #[serde(rename = "origin")]
    pub origin: String,
    #[serde(rename = "objects")]
    pub objects: Vec<models::NodeObjectCopy>,
    /// When the reads are given up, in Unix milliseconds.
    #[serde(rename = "deadline_at")]
    pub deadline_at: i64,
}

impl NodeObjectVerification {
    pub fn new(
        origin: String,
        objects: Vec<models::NodeObjectCopy>,
        deadline_at: i64,
    ) -> NodeObjectVerification {
        NodeObjectVerification {
            origin,
            objects,
            deadline_at,
        }
    }
}
