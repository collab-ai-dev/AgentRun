// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OperationQuery {
    #[serde(rename = "operations")]
    pub operations: Vec<models::OperationKnown>,
}

impl OperationQuery {
    pub fn new(operations: Vec<models::OperationKnown>) -> OperationQuery {
        OperationQuery { operations }
    }
}
