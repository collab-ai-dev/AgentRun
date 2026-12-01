// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArchivedAnchorCounts {
    #[serde(rename = "tenants")]
    pub tenants: Vec<models::TenantArchivedCount>,
}

impl ArchivedAnchorCounts {
    pub fn new(tenants: Vec<models::TenantArchivedCount>) -> ArchivedAnchorCounts {
        ArchivedAnchorCounts { tenants }
    }
}
