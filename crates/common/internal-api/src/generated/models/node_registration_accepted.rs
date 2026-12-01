// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeRegistrationAccepted {
    #[serde(rename = "view_epoch")]
    pub view_epoch: u64,
    #[serde(rename = "condemnations")]
    pub condemnations: Vec<models::Condemnation>,
}

impl NodeRegistrationAccepted {
    pub fn new(
        view_epoch: u64,
        condemnations: Vec<models::Condemnation>,
    ) -> NodeRegistrationAccepted {
        NodeRegistrationAccepted {
            view_epoch,
            condemnations,
        }
    }
}
