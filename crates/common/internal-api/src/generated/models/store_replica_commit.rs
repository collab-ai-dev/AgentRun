// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoreReplicaCommit {
    #[serde(rename = "caller")]
    pub caller: models::NodeInstanceKey,
    #[serde(rename = "commit")]
    pub commit: models::ReplicaCommitRequest,
}

impl StoreReplicaCommit {
    pub fn new(
        caller: models::NodeInstanceKey,
        commit: models::ReplicaCommitRequest,
    ) -> StoreReplicaCommit {
        StoreReplicaCommit { caller, commit }
    }
}
