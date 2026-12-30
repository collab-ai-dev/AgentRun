// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiskVersionCommitRequest {
    #[serde(rename = "version")]
    pub version: models::DiskVersion,
    #[serde(rename = "origin_id")]
    pub origin_id: String,
    #[serde(rename = "document")]
    pub document: String,
    /// The document and every layer it names, each once. With `sent` each names its copy at the origin.
    #[serde(rename = "objects")]
    pub objects: Vec<models::DiskVersionObject>,
    /// Unix milliseconds. The store records nothing past it, by its own clock.
    #[serde(rename = "commit_not_after")]
    pub commit_not_after: u64,
    /// Whether the objects are at the origin. Without it the store writes nothing and says whether the version would fit.
    #[serde(rename = "sent")]
    pub sent: bool,
}

impl DiskVersionCommitRequest {
    pub fn new(
        version: models::DiskVersion,
        origin_id: String,
        document: String,
        objects: Vec<models::DiskVersionObject>,
        commit_not_after: u64,
        sent: bool,
    ) -> DiskVersionCommitRequest {
        DiskVersionCommitRequest {
            version,
            origin_id,
            document,
            objects,
            commit_not_after,
            sent,
        }
    }
}
