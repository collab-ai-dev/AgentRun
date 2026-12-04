// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeRestoreFenceAnswer {
    #[serde(rename = "outcome")]
    pub outcome: models::NodeRestoreFenceOutcome,
    #[serde(rename = "ready", deserialize_with = "Option::deserialize")]
    pub ready: Option<models::NodeResumeReady>,
}

impl NodeRestoreFenceAnswer {
    pub fn new(
        outcome: models::NodeRestoreFenceOutcome,
        ready: Option<models::NodeResumeReady>,
    ) -> NodeRestoreFenceAnswer {
        NodeRestoreFenceAnswer { outcome, ready }
    }
}
