// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolkitAccepted {
    #[serde(rename = "toolkit")]
    pub toolkit: models::Toolkit,
    #[serde(rename = "operation")]
    pub operation: models::Operation,
}

impl ToolkitAccepted {
    pub fn new(toolkit: models::Toolkit, operation: models::Operation) -> ToolkitAccepted {
        ToolkitAccepted { toolkit, operation }
    }
}
