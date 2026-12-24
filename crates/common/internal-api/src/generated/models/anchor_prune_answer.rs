// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnchorPruneAnswer {
    /// The tombstones dropped
    #[serde(rename = "pruned")]
    pub pruned: u64,
    /// Whether the pass stopped at its limit for some kind of row
    #[serde(rename = "more")]
    pub more: bool,
}

impl AnchorPruneAnswer {
    pub fn new(pruned: u64, more: bool) -> AnchorPruneAnswer {
        AnchorPruneAnswer { pruned, more }
    }
}
