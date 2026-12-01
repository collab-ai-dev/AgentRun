// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoreArchiveAbandon {
    #[serde(rename = "caller")]
    pub caller: models::NodeInstanceKey,
    #[serde(rename = "abandon")]
    pub abandon: models::ArchiveAbandonRequest,
}

impl StoreArchiveAbandon {
    pub fn new(
        caller: models::NodeInstanceKey,
        abandon: models::ArchiveAbandonRequest,
    ) -> StoreArchiveAbandon {
        StoreArchiveAbandon { caller, abandon }
    }
}
