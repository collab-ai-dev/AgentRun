// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RetiredIncarnations {
    #[serde(rename = "incarnations")]
    pub incarnations: Vec<models::NodeInstanceKey>,
}

impl RetiredIncarnations {
    pub fn new(incarnations: Vec<models::NodeInstanceKey>) -> RetiredIncarnations {
        RetiredIncarnations { incarnations }
    }
}
