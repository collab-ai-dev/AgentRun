// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OperationChanges {
    /// The asked operations whose revision is above the one held; one that is unchanged or unknown is left out.
    #[serde(rename = "operations")]
    pub operations: Vec<models::InternalOperationView>,
}

impl OperationChanges {
    pub fn new(operations: Vec<models::InternalOperationView>) -> OperationChanges {
        OperationChanges { operations }
    }
}
