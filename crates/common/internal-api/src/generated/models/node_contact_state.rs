// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeContactState {
    #[serde(rename = "instance")]
    pub instance: models::NodeInstanceKey,
    #[serde(rename = "admitted")]
    pub admitted: bool,
    #[serde(rename = "last_contact_at")]
    pub last_contact_at: i64,
}

impl NodeContactState {
    pub fn new(
        instance: models::NodeInstanceKey,
        admitted: bool,
        last_contact_at: i64,
    ) -> NodeContactState {
        NodeContactState {
            instance,
            admitted,
            last_contact_at,
        }
    }
}
