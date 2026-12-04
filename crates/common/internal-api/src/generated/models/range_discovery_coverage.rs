// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RangeDiscoveryCoverage {
    #[serde(rename = "publication_root")]
    pub publication_root: bool,
    /// Query a canonical blob document by its own digest in manifest_digest. Mutually exclusive with publication_root; artifact_id must be null.
    #[serde(rename = "blob_document")]
    pub blob_document: bool,
    #[serde(rename = "manifest_digest")]
    pub manifest_digest: String,
    #[serde(rename = "providers")]
    pub providers: Vec<models::RangeProviderHint>,
    #[serde(rename = "partial")]
    pub partial: bool,
}

impl RangeDiscoveryCoverage {
    pub fn new(
        publication_root: bool,
        blob_document: bool,
        manifest_digest: String,
        providers: Vec<models::RangeProviderHint>,
        partial: bool,
    ) -> RangeDiscoveryCoverage {
        RangeDiscoveryCoverage {
            publication_root,
            blob_document,
            manifest_digest,
            providers,
            partial,
        }
    }
}
