// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateTargetAck {
    #[serde(rename = "accepted_fence")]
    pub accepted_fence: u64,
    #[serde(rename = "accepted_revision")]
    pub accepted_revision: u64,
    #[serde(rename = "refused")]
    pub refused: Vec<models::TemplateTargetRefusal>,
}

impl TemplateTargetAck {
    pub fn new(
        accepted_fence: u64,
        accepted_revision: u64,
        refused: Vec<models::TemplateTargetRefusal>,
    ) -> TemplateTargetAck {
        TemplateTargetAck {
            accepted_fence,
            accepted_revision,
            refused,
        }
    }
}
