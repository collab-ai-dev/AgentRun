// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// DiskVersionRecord : What a node needs to start a disk from a durable version that it does not hold.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiskVersionRecord {
    #[serde(rename = "version")]
    pub version: models::DiskVersion,
    #[serde(rename = "origin_id")]
    pub origin_id: String,
    #[serde(rename = "document")]
    pub document: String,
    /// The document and every layer it names, each with its newest copy at the origin; one without a copy was lost there.
    #[serde(rename = "objects")]
    pub objects: Vec<models::DiskVersionObject>,
}

impl DiskVersionRecord {
    /// What a node needs to start a disk from a durable version that it does not hold.
    pub fn new(
        version: models::DiskVersion,
        origin_id: String,
        document: String,
        objects: Vec<models::DiskVersionObject>,
    ) -> DiskVersionRecord {
        DiskVersionRecord {
            version,
            origin_id,
            document,
            objects,
        }
    }
}
