// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SandboxAnchorSnapshot {
    #[serde(rename = "anchors")]
    pub anchors: Vec<models::SandboxAnchor>,
    /// The `after` of the page that follows; null where this page is the last.
    #[serde(rename = "next", deserialize_with = "Option::deserialize")]
    pub next: Option<String>,
}

impl SandboxAnchorSnapshot {
    pub fn new(anchors: Vec<models::SandboxAnchor>, next: Option<String>) -> SandboxAnchorSnapshot {
        SandboxAnchorSnapshot { anchors, next }
    }
}
