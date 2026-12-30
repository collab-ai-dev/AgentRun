// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

/// NodeKeptVersions : What the sandbox keeps disk versions of; absent where it keeps none. No checkpoint holds such a data disk and no other node has the versions, so a caller refuses by it what would leave them behind.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeKeptVersions {
    /// Its data disk keeps versions. The record's mounts name no data disk.
    #[serde(rename = "data_disk")]
    pub data_disk: bool,
    /// Versions may hold its root.
    #[serde(rename = "root")]
    pub root: bool,
}

impl NodeKeptVersions {
    /// What the sandbox keeps disk versions of; absent where it keeps none. No checkpoint holds such a data disk and no other node has the versions, so a caller refuses by it what would leave them behind.
    pub fn new(data_disk: bool, root: bool) -> NodeKeptVersions {
        NodeKeptVersions { data_disk, root }
    }
}
