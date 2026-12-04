// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeCreateResponse {
    #[serde(rename = "outcome")]
    pub outcome: models::NodeCreateOutcome,
    #[serde(rename = "sandbox", deserialize_with = "Option::deserialize")]
    pub sandbox: Option<models::NodeSandboxRecord>,
    #[serde(rename = "error", deserialize_with = "Option::deserialize")]
    pub error: Option<models::InternalError>,
    #[serde(rename = "boot", deserialize_with = "Option::deserialize")]
    pub boot: Option<models::NodeBootMarks>,
    #[serde(rename = "timing", deserialize_with = "Option::deserialize")]
    pub timing: Option<models::NodeCreateTiming>,
    #[serde(rename = "served_from", deserialize_with = "Option::deserialize")]
    pub served_from: Option<models::ServedFrom>,
}

impl NodeCreateResponse {
    pub fn new(
        outcome: models::NodeCreateOutcome,
        sandbox: Option<models::NodeSandboxRecord>,
        error: Option<models::InternalError>,
        boot: Option<models::NodeBootMarks>,
        timing: Option<models::NodeCreateTiming>,
        served_from: Option<models::ServedFrom>,
    ) -> NodeCreateResponse {
        NodeCreateResponse {
            outcome,
            sandbox,
            error,
            boot,
            timing,
            served_from,
        }
    }
}
