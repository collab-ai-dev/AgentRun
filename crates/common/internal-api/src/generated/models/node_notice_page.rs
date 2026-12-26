// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeNoticePage {
    #[serde(rename = "notices")]
    pub notices: Vec<models::NodeNotice>,
    /// The `after` of the page that follows; null where this page is the last.
    #[serde(rename = "next", deserialize_with = "Option::deserialize")]
    pub next: Option<u64>,
}

impl NodeNoticePage {
    pub fn new(notices: Vec<models::NodeNotice>, next: Option<u64>) -> NodeNoticePage {
        NodeNoticePage { notices, next }
    }
}
