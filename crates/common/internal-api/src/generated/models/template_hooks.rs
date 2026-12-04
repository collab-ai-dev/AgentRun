// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateHooks {
    #[serde(rename = "before_checkpoint", skip_serializing_if = "Option::is_none")]
    pub before_checkpoint: Option<models::TemplateHook>,
    #[serde(rename = "after_restore", skip_serializing_if = "Option::is_none")]
    pub after_restore: Option<models::TemplateHook>,
}

impl TemplateHooks {
    pub fn new() -> TemplateHooks {
        TemplateHooks {
            before_checkpoint: None,
            after_restore: None,
        }
    }
}
