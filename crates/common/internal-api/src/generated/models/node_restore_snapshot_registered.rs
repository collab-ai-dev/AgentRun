// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeRestoreSnapshotRegistered {
    #[serde(rename = "kind")]
    pub kind: Kind,
    #[serde(rename = "registered")]
    pub registered: models::RegisteredTemplateRef,
    #[serde(rename = "source")]
    pub source: models::AuthorizedArtifactDescriptor,
    #[serde(rename = "application", skip_serializing_if = "Option::is_none")]
    pub application: Option<models::TemplateStart>,
    #[serde(rename = "mounts", skip_serializing_if = "Option::is_none")]
    pub mounts: Option<Vec<models::NodeMountDeclaration>>,
    #[serde(rename = "live_fs", skip_serializing_if = "Option::is_none")]
    pub live_fs: Option<models::NodeLiveFs>,
}

impl NodeRestoreSnapshotRegistered {
    pub fn new(
        kind: Kind,
        registered: models::RegisteredTemplateRef,
        source: models::AuthorizedArtifactDescriptor,
    ) -> NodeRestoreSnapshotRegistered {
        NodeRestoreSnapshotRegistered {
            kind,
            registered,
            source,
            application: None,
            mounts: None,
            live_fs: None,
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum Kind {
    #[serde(rename = "restore_snapshot_registered")]
    RestoreSnapshotRegistered,
}

impl Default for Kind {
    fn default() -> Kind {
        Self::RestoreSnapshotRegistered
    }
}
