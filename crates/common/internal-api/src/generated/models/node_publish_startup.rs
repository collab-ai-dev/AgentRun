// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodePublishStartup {
    #[serde(rename = "snapshot_artifact_id")]
    pub snapshot_artifact_id: String,
    #[serde(rename = "version_artifact_id")]
    pub version_artifact_id: String,
    #[serde(rename = "snapshot_of")]
    pub snapshot_of: models::StartupSnapshotOf,
    #[serde(rename = "start", skip_serializing_if = "Option::is_none")]
    pub start: Option<models::TemplateStart>,
    #[serde(rename = "memory_compression", skip_serializing_if = "Option::is_none")]
    pub memory_compression: Option<models::MemoryCompression>,
    #[serde(rename = "tools", skip_serializing_if = "Option::is_none")]
    pub tools: Option<models::TemplateTools>,
    #[serde(rename = "network", skip_serializing_if = "Option::is_none")]
    pub network: Option<models::NodeNetworkInput>,
}

impl NodePublishStartup {
    pub fn new(
        snapshot_artifact_id: String,
        version_artifact_id: String,
        snapshot_of: models::StartupSnapshotOf,
    ) -> NodePublishStartup {
        NodePublishStartup {
            snapshot_artifact_id,
            version_artifact_id,
            snapshot_of,
            start: None,
            memory_compression: None,
            tools: None,
            network: None,
        }
    }
}
