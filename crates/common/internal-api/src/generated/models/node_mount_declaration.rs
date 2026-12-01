// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeMountDeclaration {
    #[serde(rename = "name")]
    pub name: String,
    #[serde(rename = "guest_path")]
    pub guest_path: String,
    #[serde(rename = "source")]
    pub source: models::NodeMountSource,
    #[serde(rename = "snapshot_policy")]
    pub snapshot_policy: models::NodeMountSnapshotPolicy,
    #[serde(rename = "device_profile", skip_serializing_if = "Option::is_none")]
    pub device_profile: Option<models::NodeMountDeviceProfile>,
    /// For a provider's volume alone: whether the guest caches the mount's attributes and lookups. Absent is true for a read_only mount and false for another; an exclusive mount may ask true, and true on a shared_write one is refused.
    #[serde(rename = "cache", skip_serializing_if = "Option::is_none")]
    pub cache: Option<bool>,
}

impl NodeMountDeclaration {
    pub fn new(
        name: String,
        guest_path: String,
        source: models::NodeMountSource,
        snapshot_policy: models::NodeMountSnapshotPolicy,
    ) -> NodeMountDeclaration {
        NodeMountDeclaration {
            name,
            guest_path,
            source,
            snapshot_policy,
            device_profile: None,
            cache: None,
        }
    }
}
