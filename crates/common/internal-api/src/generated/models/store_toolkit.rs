// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoreToolkit {
    #[serde(rename = "id")]
    pub id: String,
    #[serde(rename = "tenant_id")]
    pub tenant_id: String,
    #[serde(rename = "state")]
    pub state: models::StoreToolkitState,
    #[serde(rename = "description", skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(rename = "owner")]
    pub owner: models::NodeToolkitOwner,
    #[serde(rename = "pushed")]
    pub pushed: bool,
    #[serde(rename = "digest", skip_serializing_if = "Option::is_none")]
    pub digest: Option<String>,
    #[serde(rename = "size_bytes", skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
    #[serde(rename = "error", skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(rename = "operation_id", skip_serializing_if = "Option::is_none")]
    pub operation_id: Option<agentrun_identity::Uuid>,
    /// The physical copy the toolkit's build stored at the cell's durable origin, as its `origin` key names it (`objects/<digest>.<copy>`).
    #[serde(rename = "copy", skip_serializing_if = "Option::is_none")]
    pub copy: Option<String>,
    #[serde(rename = "created_at")]
    pub created_at: i64,
}

impl StoreToolkit {
    pub fn new(
        id: String,
        tenant_id: String,
        state: models::StoreToolkitState,
        owner: models::NodeToolkitOwner,
        pushed: bool,
        created_at: i64,
    ) -> StoreToolkit {
        StoreToolkit {
            id,
            tenant_id,
            state,
            description: None,
            owner,
            pushed,
            digest: None,
            size_bytes: None,
            error: None,
            operation_id: None,
            copy: None,
            created_at,
        }
    }
}
