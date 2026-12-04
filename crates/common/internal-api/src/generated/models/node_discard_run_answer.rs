// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeDiscardRunAnswer {
    #[serde(rename = "outcome")]
    pub outcome: models::NodeDiscardRunOutcome,
}

impl NodeDiscardRunAnswer {
    pub fn new(outcome: models::NodeDiscardRunOutcome) -> NodeDiscardRunAnswer {
        NodeDiscardRunAnswer { outcome }
    }
}
