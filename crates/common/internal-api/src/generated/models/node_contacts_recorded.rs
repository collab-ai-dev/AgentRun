// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeContactsRecorded {
    /// The incarnations whose contact was not recorded, since the registry does not admit them.
    #[serde(rename = "not_admitted")]
    pub not_admitted: Vec<models::NodeInstanceKey>,
}

impl NodeContactsRecorded {
    pub fn new(not_admitted: Vec<models::NodeInstanceKey>) -> NodeContactsRecorded {
        NodeContactsRecorded { not_admitted }
    }
}
