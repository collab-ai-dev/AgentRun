// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TenantRegistration {
    #[serde(rename = "name")]
    pub name: String,
}

impl TenantRegistration {
    pub fn new(name: String) -> TenantRegistration {
        TenantRegistration { name }
    }
}
