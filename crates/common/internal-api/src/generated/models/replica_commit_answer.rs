// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReplicaCommitAnswer {
    #[serde(rename = "outcome")]
    pub outcome: models::ReplicaCommitOutcome,
}

impl ReplicaCommitAnswer {
    pub fn new(outcome: models::ReplicaCommitOutcome) -> ReplicaCommitAnswer {
        ReplicaCommitAnswer { outcome }
    }
}
