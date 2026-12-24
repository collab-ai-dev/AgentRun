// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoreHandoffAnswer {
    #[serde(rename = "outcome")]
    pub outcome: models::ArchiveCommitOutcome,
    #[serde(rename = "recovery", skip_serializing_if = "Option::is_none")]
    pub recovery: Option<models::HandoffRecovery>,
}

impl StoreHandoffAnswer {
    pub fn new(outcome: models::ArchiveCommitOutcome) -> StoreHandoffAnswer {
        StoreHandoffAnswer {
            outcome,
            recovery: None,
        }
    }
}
