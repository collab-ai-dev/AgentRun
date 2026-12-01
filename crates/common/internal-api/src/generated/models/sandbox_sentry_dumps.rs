// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SandboxSentryDumps {
    #[serde(rename = "sandbox_id")]
    pub sandbox_id: String,
    #[serde(rename = "sentries")]
    pub sentries: Vec<models::SandboxSentryDump>,
}

impl SandboxSentryDumps {
    pub fn new(sandbox_id: String, sentries: Vec<models::SandboxSentryDump>) -> SandboxSentryDumps {
        SandboxSentryDumps {
            sandbox_id,
            sentries,
        }
    }
}
