// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MountDeclaration {
    #[serde(rename = "name")]
    pub name: String,
    /// Where the guest sees the mount. A provider's mount that binds a mount slot of the template may leave it out where the slot fixes it, as it may the source's provider, volume and access; every other mount names it.
    #[serde(rename = "guest_path", skip_serializing_if = "Option::is_none")]
    pub guest_path: Option<String>,
    #[serde(rename = "source")]
    pub source: models::MountSource,
    #[serde(rename = "snapshot_policy")]
    pub snapshot_policy: models::MountSnapshotPolicy,
    #[serde(rename = "device_profile", skip_serializing_if = "Option::is_none")]
    pub device_profile: Option<models::MountDeviceProfile>,
    /// For a provider's volume alone: whether the guest caches the mount's attributes and lookups. Absent is true for a read_only mount and false for another; an exclusive mount may ask true, and true on a shared_write one is refused.
    #[serde(rename = "cache", skip_serializing_if = "Option::is_none")]
    pub cache: Option<bool>,
    /// For a cached mount alone: the longest the guest keeps an attribute, of a file and of a directory alike. Absent is 60. Refused on a mount that is not cached.
    #[serde(rename = "cache_secs", skip_serializing_if = "Option::is_none")]
    pub cache_secs: Option<u32>,
    #[serde(rename = "cache_lookups", skip_serializing_if = "Option::is_none")]
    pub cache_lookups: Option<models::MountCacheLookups>,
}

impl MountDeclaration {
    pub fn new(
        name: String,
        source: models::MountSource,
        snapshot_policy: models::MountSnapshotPolicy,
    ) -> MountDeclaration {
        MountDeclaration {
            name,
            guest_path: None,
            source,
            snapshot_policy,
            device_profile: None,
            cache: None,
            cache_secs: None,
            cache_lookups: None,
        }
    }
}
