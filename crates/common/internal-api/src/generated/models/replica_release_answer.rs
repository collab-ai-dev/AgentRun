// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReplicaReleaseAnswer {
    #[serde(rename = "outcome")]
    pub outcome: models::ReplicaReleaseOutcome,
}

impl ReplicaReleaseAnswer {
    pub fn new(outcome: models::ReplicaReleaseOutcome) -> ReplicaReleaseAnswer {
        ReplicaReleaseAnswer { outcome }
    }
}
