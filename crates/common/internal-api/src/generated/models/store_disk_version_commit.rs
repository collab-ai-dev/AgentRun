// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoreDiskVersionCommit {
    #[serde(rename = "caller")]
    pub caller: models::NodeInstanceKey,
    #[serde(rename = "commit")]
    pub commit: models::DiskVersionCommitRequest,
}

impl StoreDiskVersionCommit {
    pub fn new(
        caller: models::NodeInstanceKey,
        commit: models::DiskVersionCommitRequest,
    ) -> StoreDiskVersionCommit {
        StoreDiskVersionCommit { caller, commit }
    }
}
