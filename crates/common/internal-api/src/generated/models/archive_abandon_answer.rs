// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArchiveAbandonAnswer {
    #[serde(rename = "outcome")]
    pub outcome: models::ArchiveAbandonOutcome,
}

impl ArchiveAbandonAnswer {
    pub fn new(outcome: models::ArchiveAbandonOutcome) -> ArchiveAbandonAnswer {
        ArchiveAbandonAnswer { outcome }
    }
}
