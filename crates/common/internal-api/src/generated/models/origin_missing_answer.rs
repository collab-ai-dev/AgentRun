// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OriginMissingAnswer {
    /// How many of the copies were present until this call
    #[serde(rename = "lost")]
    pub lost: u64,
}

impl OriginMissingAnswer {
    pub fn new(lost: u64) -> OriginMissingAnswer {
        OriginMissingAnswer { lost }
    }
}
