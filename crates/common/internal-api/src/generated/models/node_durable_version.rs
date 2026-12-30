// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// NodeDurableVersion : The version that the data disk begins as, where the origin has it. A node that has the version itself starts from its own files and reads nothing of this.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeDurableVersion {
    #[serde(rename = "version_id")]
    pub version_id: String,
    /// The size of the disk that the version is of.
    #[serde(rename = "size_bytes")]
    pub size_bytes: u64,
    #[serde(rename = "origin_id")]
    pub origin_id: String,
    #[serde(rename = "document")]
    pub document: String,
    /// The document and every layer it names, each with its newest copy at the origin.
    #[serde(rename = "objects")]
    pub objects: Vec<models::DiskVersionObject>,
}

impl NodeDurableVersion {
    /// The version that the data disk begins as, where the origin has it. A node that has the version itself starts from its own files and reads nothing of this.
    pub fn new(
        version_id: String,
        size_bytes: u64,
        origin_id: String,
        document: String,
        objects: Vec<models::DiskVersionObject>,
    ) -> NodeDurableVersion {
        NodeDurableVersion {
            version_id,
            size_bytes,
            origin_id,
            document,
            objects,
        }
    }
}
