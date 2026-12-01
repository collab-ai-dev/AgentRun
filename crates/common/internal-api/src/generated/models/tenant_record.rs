// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TenantRecord {
    #[serde(rename = "tenant_id")]
    pub tenant_id: String,
    #[serde(rename = "name")]
    pub name: String,
    #[serde(rename = "created_at")]
    pub created_at: i64,
}

impl TenantRecord {
    pub fn new(tenant_id: String, name: String, created_at: i64) -> TenantRecord {
        TenantRecord {
            tenant_id,
            name,
            created_at,
        }
    }
}
