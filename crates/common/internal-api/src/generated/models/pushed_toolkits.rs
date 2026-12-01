// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PushedToolkits {
    #[serde(rename = "toolkits")]
    pub toolkits: Vec<models::PushedToolkit>,
}

impl PushedToolkits {
    pub fn new(toolkits: Vec<models::PushedToolkit>) -> PushedToolkits {
        PushedToolkits { toolkits }
    }
}
