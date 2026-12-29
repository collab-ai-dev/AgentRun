// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// DiskVersionsRequest : What of the sandbox keeps disk versions beside its data disk, and by which rules.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiskVersionsRequest {
    /// Disk versions may hold the root disk too. Each take says whether it does.
    #[serde(rename = "root", skip_serializing_if = "Option::is_none")]
    pub root: Option<bool>,
    #[serde(rename = "rules", skip_serializing_if = "Option::is_none")]
    pub rules: Option<models::DiskVersionRules>,
}

impl DiskVersionsRequest {
    /// What of the sandbox keeps disk versions beside its data disk, and by which rules.
    pub fn new() -> DiskVersionsRequest {
        DiskVersionsRequest {
            root: None,
            rules: None,
        }
    }
}
