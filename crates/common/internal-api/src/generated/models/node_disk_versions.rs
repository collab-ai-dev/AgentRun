// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// NodeDiskVersions : What of a boot keeps disk versions beside its data disk, where its root begins, and by which rules.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeDiskVersions {
    #[serde(rename = "root", skip_serializing_if = "Option::is_none")]
    pub root: Option<bool>,
    #[serde(rename = "root_from_version", skip_serializing_if = "Option::is_none")]
    pub root_from_version: Option<String>,
    #[serde(rename = "rules", skip_serializing_if = "Option::is_none")]
    pub rules: Option<models::DiskVersionRules>,
    #[serde(rename = "durable", skip_serializing_if = "Option::is_none")]
    pub durable: Option<models::NodeDurableVersion>,
}

impl NodeDiskVersions {
    /// What of a boot keeps disk versions beside its data disk, where its root begins, and by which rules.
    pub fn new() -> NodeDiskVersions {
        NodeDiskVersions {
            root: None,
            root_from_version: None,
            rules: None,
            durable: None,
        }
    }
}
