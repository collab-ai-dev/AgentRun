// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeContacts {
    #[serde(rename = "cell_id")]
    pub cell_id: String,
    #[serde(rename = "fence")]
    pub fence: u64,
    #[serde(rename = "contacts")]
    pub contacts: Vec<models::NodeContact>,
}

impl NodeContacts {
    pub fn new(cell_id: String, fence: u64, contacts: Vec<models::NodeContact>) -> NodeContacts {
        NodeContacts {
            cell_id,
            fence,
            contacts,
        }
    }
}
