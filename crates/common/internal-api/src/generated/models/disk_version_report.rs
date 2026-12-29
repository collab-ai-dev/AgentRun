// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// DiskVersionReport : At most 80 rows, where a sandbox is one and each version that it names is one.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiskVersionReport {
    #[serde(rename = "disks")]
    pub disks: Vec<models::DiskVersionListChange>,
}

impl DiskVersionReport {
    /// At most 80 rows, where a sandbox is one and each version that it names is one.
    pub fn new(disks: Vec<models::DiskVersionListChange>) -> DiskVersionReport {
        DiskVersionReport { disks }
    }
}
