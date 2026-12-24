// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExpiredOperationPage {
    #[serde(rename = "operations")]
    pub operations: Vec<models::InternalOperationView>,
    /// The `after` of the page that follows; null where this page is the last.
    #[serde(rename = "next", deserialize_with = "Option::deserialize")]
    pub next: Option<String>,
}

impl ExpiredOperationPage {
    pub fn new(
        operations: Vec<models::InternalOperationView>,
        next: Option<String>,
    ) -> ExpiredOperationPage {
        ExpiredOperationPage { operations, next }
    }
}
