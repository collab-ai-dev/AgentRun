// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActiveAnchor {
    #[serde(rename = "state")]
    pub state: State,
    #[serde(rename = "sandbox_id")]
    pub sandbox_id: String,
    #[serde(rename = "tenant_id")]
    pub tenant_id: String,
    #[serde(rename = "tenancy")]
    pub tenancy: String,
    #[serde(rename = "owner")]
    pub owner: models::NodeInstanceKey,
    #[serde(rename = "restore_spec")]
    pub restore_spec: models::SandboxRestoreSpec,
    #[serde(rename = "pending", deserialize_with = "Option::deserialize")]
    pub pending: Option<models::PendingRestore>,
    #[serde(rename = "replica", skip_serializing_if = "Option::is_none")]
    pub replica: Option<models::AnchorReplica>,
    #[serde(rename = "expires_at")]
    pub expires_at: i64,
    #[serde(rename = "updated_at")]
    pub updated_at: i64,
}

impl ActiveAnchor {
    pub fn new(
        state: State,
        sandbox_id: String,
        tenant_id: String,
        tenancy: String,
        owner: models::NodeInstanceKey,
        restore_spec: models::SandboxRestoreSpec,
        pending: Option<models::PendingRestore>,
        expires_at: i64,
        updated_at: i64,
    ) -> ActiveAnchor {
        ActiveAnchor {
            state,
            sandbox_id,
            tenant_id,
            tenancy,
            owner,
            restore_spec,
            pending,
            replica: None,
            expires_at,
            updated_at,
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum State {
    #[serde(rename = "active")]
    Active,
}

impl Default for State {
    fn default() -> State {
        Self::Active
    }
}
