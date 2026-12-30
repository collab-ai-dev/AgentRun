// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoreDiskVersionRoster {
    #[serde(rename = "caller")]
    pub caller: models::NodeInstanceKey,
    #[serde(rename = "roster")]
    pub roster: models::DiskVersionRoster,
}

impl StoreDiskVersionRoster {
    pub fn new(
        caller: models::NodeInstanceKey,
        roster: models::DiskVersionRoster,
    ) -> StoreDiskVersionRoster {
        StoreDiskVersionRoster { caller, roster }
    }
}
