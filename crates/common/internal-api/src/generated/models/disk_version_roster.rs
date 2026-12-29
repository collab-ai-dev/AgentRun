// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// DiskVersionRoster : The sandboxes in one range of IDs whose disk versions the node holds, by ID.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiskVersionRoster {
    #[serde(rename = "after", skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
    #[serde(rename = "upto", skip_serializing_if = "Option::is_none")]
    pub upto: Option<String>,
    #[serde(rename = "disks")]
    pub disks: Vec<models::DiskVersionRosterEntry>,
}

impl DiskVersionRoster {
    /// The sandboxes in one range of IDs whose disk versions the node holds, by ID.
    pub fn new(disks: Vec<models::DiskVersionRosterEntry>) -> DiskVersionRoster {
        DiskVersionRoster {
            after: None,
            upto: None,
            disks,
        }
    }
}
