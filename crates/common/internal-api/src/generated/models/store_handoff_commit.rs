// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoreHandoffCommit {
    #[serde(rename = "caller")]
    pub caller: models::NodeInstanceKey,
    #[serde(rename = "request")]
    pub request: models::HandoffCommitRequest,
}

impl StoreHandoffCommit {
    pub fn new(
        caller: models::NodeInstanceKey,
        request: models::HandoffCommitRequest,
    ) -> StoreHandoffCommit {
        StoreHandoffCommit { caller, request }
    }
}
