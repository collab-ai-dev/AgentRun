// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublishedStartupPlan {
    #[serde(rename = "snapshot_artifact_id")]
    pub snapshot_artifact_id: String,
    #[serde(rename = "snapshot_of")]
    pub snapshot_of: models::StartupSnapshotOf,
    #[serde(rename = "vcpus")]
    pub vcpus: u32,
    #[serde(rename = "mem_mib")]
    pub mem_mib: u64,
    #[serde(rename = "network")]
    pub network: models::GuestNetworkShape,
}

impl PublishedStartupPlan {
    pub fn new(
        snapshot_artifact_id: String,
        snapshot_of: models::StartupSnapshotOf,
        vcpus: u32,
        mem_mib: u64,
        network: models::GuestNetworkShape,
    ) -> PublishedStartupPlan {
        PublishedStartupPlan {
            snapshot_artifact_id,
            snapshot_of,
            vcpus,
            mem_mib,
            network,
        }
    }
}
