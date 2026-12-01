// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportRequest {
    #[serde(rename = "toolkit")]
    pub toolkit: String,
    #[serde(rename = "as")]
    pub r#as: String,
}

impl ExportRequest {
    pub fn new(toolkit: String, r#as: String) -> ExportRequest {
        ExportRequest { toolkit, r#as }
    }
}
