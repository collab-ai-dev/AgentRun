// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArchiveCommitAnswer {
    #[serde(rename = "outcome")]
    pub outcome: models::ArchiveCommitOutcome,
}

impl ArchiveCommitAnswer {
    pub fn new(outcome: models::ArchiveCommitOutcome) -> ArchiveCommitAnswer {
        ArchiveCommitAnswer { outcome }
    }
}
