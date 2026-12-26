// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArchivedAnchor {
    #[serde(rename = "state")]
    pub state: State,
    #[serde(rename = "sandbox_id")]
    pub sandbox_id: String,
    #[serde(rename = "tenant_id")]
    pub tenant_id: String,
    #[serde(rename = "tenancy")]
    pub tenancy: String,
    #[serde(rename = "artifact_id")]
    pub artifact_id: String,
    #[serde(rename = "manifest_digest")]
    pub manifest_digest: String,
    #[serde(rename = "source")]
    pub source: models::NodeInstanceKey,
    #[serde(rename = "reverted_owner", deserialize_with = "Option::deserialize")]
    pub reverted_owner: Option<models::NodeInstanceKey>,
    #[serde(rename = "resume_mode")]
    pub resume_mode: models::ResumeMode,
    #[serde(rename = "restore_spec")]
    pub restore_spec: models::SandboxRestoreSpec,
    #[serde(rename = "expires_at")]
    pub expires_at: i64,
    #[serde(rename = "updated_at")]
    pub updated_at: i64,
    #[serde(rename = "resume_wanted", skip_serializing_if = "Option::is_none")]
    pub resume_wanted: Option<bool>,
}

impl ArchivedAnchor {
    pub fn new(
        state: State,
        sandbox_id: String,
        tenant_id: String,
        tenancy: String,
        artifact_id: String,
        manifest_digest: String,
        source: models::NodeInstanceKey,
        reverted_owner: Option<models::NodeInstanceKey>,
        resume_mode: models::ResumeMode,
        restore_spec: models::SandboxRestoreSpec,
        expires_at: i64,
        updated_at: i64,
    ) -> ArchivedAnchor {
        ArchivedAnchor {
            state,
            sandbox_id,
            tenant_id,
            tenancy,
            artifact_id,
            manifest_digest,
            source,
            reverted_owner,
            resume_mode,
            restore_spec,
            expires_at,
            updated_at,
            resume_wanted: None,
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum State {
    #[serde(rename = "archived")]
    Archived,
}

impl Default for State {
    fn default() -> State {
        Self::Archived
    }
}
