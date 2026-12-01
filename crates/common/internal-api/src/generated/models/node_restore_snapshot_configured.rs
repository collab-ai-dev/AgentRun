// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeRestoreSnapshotConfigured {
    #[serde(rename = "kind")]
    pub kind: Kind,
    #[serde(rename = "template_ref")]
    pub template_ref: String,
    #[serde(rename = "application", skip_serializing_if = "Option::is_none")]
    pub application: Option<models::TemplateStart>,
    #[serde(rename = "source")]
    pub source: models::AuthorizedArtifactDescriptor,
    #[serde(rename = "mounts", skip_serializing_if = "Option::is_none")]
    pub mounts: Option<Vec<models::NodeMountDeclaration>>,
    #[serde(rename = "live_fs", skip_serializing_if = "Option::is_none")]
    pub live_fs: Option<models::NodeLiveFs>,
}

impl NodeRestoreSnapshotConfigured {
    pub fn new(
        kind: Kind,
        template_ref: String,
        source: models::AuthorizedArtifactDescriptor,
    ) -> NodeRestoreSnapshotConfigured {
        NodeRestoreSnapshotConfigured {
            kind,
            template_ref,
            application: None,
            source,
            mounts: None,
            live_fs: None,
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum Kind {
    #[serde(rename = "restore_snapshot_configured")]
    RestoreSnapshotConfigured,
}

impl Default for Kind {
    fn default() -> Kind {
        Self::RestoreSnapshotConfigured
    }
}
