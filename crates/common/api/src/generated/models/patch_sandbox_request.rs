// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// PatchSandboxRequest : A lifecycle patch of a running sandbox restarts nothing.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PatchSandboxRequest {
    /// At most 128 string labels, and 16,384 bytes of names and values.
    #[serde(rename = "labels", skip_serializing_if = "Option::is_none")]
    pub labels: Option<std::collections::HashMap<String, String>>,
    #[serde(rename = "lifecycle", skip_serializing_if = "Option::is_none")]
    pub lifecycle: Option<models::LifecycleRequest>,
}

impl PatchSandboxRequest {
    /// A lifecycle patch of a running sandbox restarts nothing.
    pub fn new() -> PatchSandboxRequest {
        PatchSandboxRequest {
            labels: None,
            lifecycle: None,
        }
    }
}
