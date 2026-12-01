// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DataPlaneNodeTable {
    #[serde(rename = "nodes")]
    pub nodes: Vec<models::DataPlaneNode>,
}

impl DataPlaneNodeTable {
    pub fn new(nodes: Vec<models::DataPlaneNode>) -> DataPlaneNodeTable {
        DataPlaneNodeTable { nodes }
    }
}
