// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeMountDax {
    #[serde(rename = "mode")]
    pub mode: models::NodeMountDaxMode,
    #[serde(rename = "size_mib", skip_serializing_if = "Option::is_none")]
    pub size_mib: Option<u64>,
    #[serde(rename = "read_only", skip_serializing_if = "Option::is_none")]
    pub read_only: Option<bool>,
}

impl NodeMountDax {
    pub fn new(mode: models::NodeMountDaxMode) -> NodeMountDax {
        NodeMountDax {
            mode,
            size_mib: None,
            read_only: None,
        }
    }
}
