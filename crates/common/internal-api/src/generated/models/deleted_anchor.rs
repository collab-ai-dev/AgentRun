// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeletedAnchor {
    #[serde(rename = "state")]
    pub state: State,
    #[serde(rename = "sandbox_id")]
    pub sandbox_id: String,
    #[serde(rename = "tenant_id")]
    pub tenant_id: String,
    #[serde(rename = "tenancy")]
    pub tenancy: String,
    #[serde(rename = "reason")]
    pub reason: models::DeletedReason,
    #[serde(rename = "operation_id", deserialize_with = "Option::deserialize")]
    pub operation_id: Option<agentrun_identity::Uuid>,
    #[serde(rename = "source", deserialize_with = "Option::deserialize")]
    pub source: Option<models::NodeInstanceKey>,
    #[serde(rename = "restore_spec", deserialize_with = "Option::deserialize")]
    pub restore_spec: Option<models::SandboxRestoreSpec>,
    #[serde(rename = "expires_at")]
    pub expires_at: i64,
    #[serde(rename = "updated_at")]
    pub updated_at: i64,
}

impl DeletedAnchor {
    pub fn new(
        state: State,
        sandbox_id: String,
        tenant_id: String,
        tenancy: String,
        reason: models::DeletedReason,
        operation_id: Option<agentrun_identity::Uuid>,
        source: Option<models::NodeInstanceKey>,
        restore_spec: Option<models::SandboxRestoreSpec>,
        expires_at: i64,
        updated_at: i64,
    ) -> DeletedAnchor {
        DeletedAnchor {
            state,
            sandbox_id,
            tenant_id,
            tenancy,
            reason,
            operation_id,
            source,
            restore_spec,
            expires_at,
            updated_at,
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum State {
    #[serde(rename = "deleted")]
    Deleted,
}

impl Default for State {
    fn default() -> State {
        Self::Deleted
    }
}
