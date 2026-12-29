// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// DiskVersionRecordAmend : `version` or `alone`, and never both.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiskVersionRecordAmend {
    #[serde(rename = "tenant_id")]
    pub tenant_id: String,
    #[serde(rename = "operation_id")]
    pub operation_id: agentrun_identity::Uuid,
    #[serde(rename = "request_digest")]
    pub request_digest: String,
    #[serde(rename = "version", skip_serializing_if = "Option::is_none")]
    pub version: Option<models::DiskVersion>,
    #[serde(rename = "alone", skip_serializing_if = "Option::is_none")]
    pub alone: Option<models::DiskVersionRecordAlone>,
}

impl DiskVersionRecordAmend {
    /// `version` or `alone`, and never both.
    pub fn new(
        tenant_id: String,
        operation_id: agentrun_identity::Uuid,
        request_digest: String,
    ) -> DiskVersionRecordAmend {
        DiskVersionRecordAmend {
            tenant_id,
            operation_id,
            request_digest,
            version: None,
            alone: None,
        }
    }
}
