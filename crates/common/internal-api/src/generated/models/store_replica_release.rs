// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoreReplicaRelease {
    #[serde(rename = "caller")]
    pub caller: models::NodeInstanceKey,
    #[serde(rename = "release")]
    pub release: models::ReplicaReleaseRequest,
}

impl StoreReplicaRelease {
    pub fn new(
        caller: models::NodeInstanceKey,
        release: models::ReplicaReleaseRequest,
    ) -> StoreReplicaRelease {
        StoreReplicaRelease { caller, release }
    }
}
