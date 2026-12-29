// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// NodeDiskVersions : What of a boot keeps disk versions beside its data disk, and by which rules.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeDiskVersions {
    #[serde(rename = "root", skip_serializing_if = "Option::is_none")]
    pub root: Option<bool>,
    #[serde(rename = "rules", skip_serializing_if = "Option::is_none")]
    pub rules: Option<models::DiskVersionRules>,
}

impl NodeDiskVersions {
    /// What of a boot keeps disk versions beside its data disk, and by which rules.
    pub fn new() -> NodeDiskVersions {
        NodeDiskVersions {
            root: None,
            rules: None,
        }
    }
}
