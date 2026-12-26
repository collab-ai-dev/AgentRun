// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeContactStates {
    /// One entry for each incarnation asked for that is in the registry.
    #[serde(rename = "contacts")]
    pub contacts: Vec<models::NodeContactState>,
}

impl NodeContactStates {
    pub fn new(contacts: Vec<models::NodeContactState>) -> NodeContactStates {
        NodeContactStates { contacts }
    }
}
