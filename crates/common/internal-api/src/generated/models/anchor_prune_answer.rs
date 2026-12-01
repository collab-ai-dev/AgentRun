// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnchorPruneAnswer {
    #[serde(rename = "pruned")]
    pub pruned: u64,
}

impl AnchorPruneAnswer {
    pub fn new(pruned: u64) -> AnchorPruneAnswer {
        AnchorPruneAnswer { pruned }
    }
}
