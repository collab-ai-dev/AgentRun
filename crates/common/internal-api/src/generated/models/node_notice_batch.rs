// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeNoticeBatch {
    #[serde(rename = "notices")]
    pub notices: Vec<models::NodeNoticeRequest>,
}

impl NodeNoticeBatch {
    pub fn new(notices: Vec<models::NodeNoticeRequest>) -> NodeNoticeBatch {
        NodeNoticeBatch { notices }
    }
}
