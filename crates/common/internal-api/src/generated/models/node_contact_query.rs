// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeContactQuery {
    #[serde(rename = "instances")]
    pub instances: Vec<models::NodeInstanceKey>,
}

impl NodeContactQuery {
    pub fn new(instances: Vec<models::NodeInstanceKey>) -> NodeContactQuery {
        NodeContactQuery { instances }
    }
}
