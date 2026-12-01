// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TenantArchivedCount {
    #[serde(rename = "tenant_id")]
    pub tenant_id: String,
    #[serde(rename = "archived")]
    pub archived: u64,
}

impl TenantArchivedCount {
    pub fn new(tenant_id: String, archived: u64) -> TenantArchivedCount {
        TenantArchivedCount {
            tenant_id,
            archived,
        }
    }
}
