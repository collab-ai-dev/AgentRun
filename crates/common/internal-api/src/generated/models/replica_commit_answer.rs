// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReplicaCommitAnswer {
    #[serde(rename = "outcome")]
    pub outcome: models::ReplicaCommitOutcome,
    /// With `stale_copies` only, the objects whose named copy a condemnation took. Nothing was written; the publication stores a new copy of each and of its root, and commits again. Empty where only the root's copy was taken.
    #[serde(rename = "stale", skip_serializing_if = "Option::is_none")]
    pub stale: Option<Vec<String>>,
}

impl ReplicaCommitAnswer {
    pub fn new(outcome: models::ReplicaCommitOutcome) -> ReplicaCommitAnswer {
        ReplicaCommitAnswer {
            outcome,
            stale: None,
        }
    }
}
