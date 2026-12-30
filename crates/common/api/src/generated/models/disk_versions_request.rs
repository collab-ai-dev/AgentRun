// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// DiskVersionsRequest : What of the sandbox keeps disk versions beside its data disk, where the root begins, and by which rules.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiskVersionsRequest {
    /// Disk versions may hold the root disk too. Each take says whether it does. A root that keeps versions mounts its overlay so that the guest's syncs reach its disk, which costs writes; and the version holds everything the guest wrote to its root, credentials, shell history and logs included.
    #[serde(rename = "root", skip_serializing_if = "Option::is_none")]
    pub root: Option<bool>,
    /// The ID of a disk version: its sandbox's ID and a UUID of its own. One spelling.
    #[serde(rename = "root_from_version", skip_serializing_if = "Option::is_none")]
    pub root_from_version: Option<String>,
    #[serde(rename = "rules", skip_serializing_if = "Option::is_none")]
    pub rules: Option<models::DiskVersionRules>,
}

impl DiskVersionsRequest {
    /// What of the sandbox keeps disk versions beside its data disk, where the root begins, and by which rules.
    pub fn new() -> DiskVersionsRequest {
        DiskVersionsRequest {
            root: None,
            root_from_version: None,
            rules: None,
        }
    }
}
