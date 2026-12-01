// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

/// ResizeRequest : A mixed grow and shrink is refused.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResizeRequest {
    #[serde(rename = "vcpus", skip_serializing_if = "Option::is_none")]
    pub vcpus: Option<u32>,
    #[serde(rename = "mem_mib", skip_serializing_if = "Option::is_none")]
    pub mem_mib: Option<u64>,
}

impl ResizeRequest {
    /// A mixed grow and shrink is refused.
    pub fn new() -> ResizeRequest {
        ResizeRequest {
            vcpus: None,
            mem_mib: None,
        }
    }
}
