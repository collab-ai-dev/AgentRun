// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeNotice {
    #[serde(rename = "notice_id")]
    pub notice_id: u64,
    #[serde(rename = "notice")]
    pub notice: models::NodeNoticeRequest,
    #[serde(rename = "created_at")]
    pub created_at: i64,
}

impl NodeNotice {
    pub fn new(notice_id: u64, notice: models::NodeNoticeRequest, created_at: i64) -> NodeNotice {
        NodeNotice {
            notice_id,
            notice,
            created_at,
        }
    }
}
