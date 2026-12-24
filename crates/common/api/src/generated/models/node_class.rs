// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// NodeClass : What the nodes that restore a checkpoint have in common. A node of the class reads the format at this revision, and one of a newer revision reads it too.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeClass {
    #[serde(rename = "restore_format")]
    pub restore_format: models::RestoreFormat,
    /// The processor a guest sees.
    #[serde(rename = "cpu_template")]
    pub cpu_template: String,
}

impl NodeClass {
    /// What the nodes that restore a checkpoint have in common. A node of the class reads the format at this revision, and one of a newer revision reads it too.
    pub fn new(restore_format: models::RestoreFormat, cpu_template: String) -> NodeClass {
        NodeClass {
            restore_format,
            cpu_template,
        }
    }
}
