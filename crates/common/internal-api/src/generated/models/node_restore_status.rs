// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeRestoreStatus {
    #[serde(rename = "state")]
    pub state: models::NodeRestoreState,
    #[serde(rename = "ready", deserialize_with = "Option::deserialize")]
    pub ready: Option<models::NodeResumeReady>,
}

impl NodeRestoreStatus {
    pub fn new(
        state: models::NodeRestoreState,
        ready: Option<models::NodeResumeReady>,
    ) -> NodeRestoreStatus {
        NodeRestoreStatus { state, ready }
    }
}
