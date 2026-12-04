// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RangeDiscoveryInterest {
    #[serde(rename = "publication_root")]
    pub publication_root: bool,
    /// Query a canonical blob document by its own digest in manifest_digest. Mutually exclusive with publication_root; artifact_id must be null.
    #[serde(rename = "blob_document")]
    pub blob_document: bool,
    #[serde(rename = "artifact_id", deserialize_with = "Option::deserialize")]
    pub artifact_id: Option<String>,
    #[serde(rename = "manifest_digest")]
    pub manifest_digest: String,
    /// Null only for canonical blob documents, whose admission supplies the content digest.
    #[serde(rename = "tenant_id", deserialize_with = "Option::deserialize")]
    pub tenant_id: Option<String>,
    #[serde(rename = "blob")]
    pub blob: String,
    #[serde(rename = "operation_id", deserialize_with = "Option::deserialize")]
    pub operation_id: Option<agentrun_identity::Uuid>,
}

impl RangeDiscoveryInterest {
    pub fn new(
        publication_root: bool,
        blob_document: bool,
        artifact_id: Option<String>,
        manifest_digest: String,
        tenant_id: Option<String>,
        blob: String,
        operation_id: Option<agentrun_identity::Uuid>,
    ) -> RangeDiscoveryInterest {
        RangeDiscoveryInterest {
            publication_root,
            blob_document,
            artifact_id,
            manifest_digest,
            tenant_id,
            blob,
            operation_id,
        }
    }
}
