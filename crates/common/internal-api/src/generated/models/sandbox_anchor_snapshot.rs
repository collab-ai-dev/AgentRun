// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SandboxAnchorSnapshot {
    #[serde(rename = "anchors")]
    pub anchors: Vec<models::SandboxAnchor>,
}

impl SandboxAnchorSnapshot {
    pub fn new(anchors: Vec<models::SandboxAnchor>) -> SandboxAnchorSnapshot {
        SandboxAnchorSnapshot { anchors }
    }
}
