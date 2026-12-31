// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateTargetRefusal {
    #[serde(rename = "artifact_id")]
    pub artifact_id: String,
    #[serde(rename = "reason")]
    pub reason: Reason,
}

impl TemplateTargetRefusal {
    pub fn new(artifact_id: String, reason: Reason) -> TemplateTargetRefusal {
        TemplateTargetRefusal {
            artifact_id,
            reason,
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum Reason {
    #[serde(rename = "origin_not_read")]
    OriginNotRead,
    #[serde(rename = "backend_not_linked")]
    BackendNotLinked,
    #[serde(rename = "kernel_not_pinned")]
    KernelNotPinned,
    #[serde(rename = "duplicate")]
    Duplicate,
    #[serde(rename = "disks_not_served")]
    DisksNotServed,
}

impl Default for Reason {
    fn default() -> Reason {
        Self::OriginNotRead
    }
}
