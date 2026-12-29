// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiskVersionRecordRelease {
    #[serde(rename = "tenant_id")]
    pub tenant_id: String,
    #[serde(rename = "operation_id")]
    pub operation_id: agentrun_identity::Uuid,
    #[serde(rename = "request_digest")]
    pub request_digest: String,
    #[serde(rename = "version", skip_serializing_if = "Option::is_none")]
    pub version: Option<models::DiskVersion>,
}

impl DiskVersionRecordRelease {
    pub fn new(
        tenant_id: String,
        operation_id: agentrun_identity::Uuid,
        request_digest: String,
    ) -> DiskVersionRecordRelease {
        DiskVersionRecordRelease {
            tenant_id,
            operation_id,
            request_digest,
            version: None,
        }
    }
}
