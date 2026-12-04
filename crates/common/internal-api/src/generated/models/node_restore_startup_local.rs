// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeRestoreStartupLocal {
    #[serde(rename = "kind")]
    pub kind: Kind,
    #[serde(rename = "template_ref")]
    pub template_ref: String,
    #[serde(rename = "application", skip_serializing_if = "Option::is_none")]
    pub application: Option<models::TemplateStart>,
    #[serde(rename = "warm", skip_serializing_if = "Option::is_none")]
    pub warm: Option<models::NodeWarmSpec>,
    #[serde(rename = "mounts", skip_serializing_if = "Option::is_none")]
    pub mounts: Option<Vec<models::NodeMountDeclaration>>,
    #[serde(rename = "live_fs", skip_serializing_if = "Option::is_none")]
    pub live_fs: Option<models::NodeLiveFs>,
    #[serde(rename = "toolkit_mounts", skip_serializing_if = "Option::is_none")]
    pub toolkit_mounts: Option<Vec<models::NodeToolkitMount>>,
    #[serde(rename = "export_path", skip_serializing_if = "Option::is_none")]
    pub export_path: Option<String>,
}

impl NodeRestoreStartupLocal {
    pub fn new(kind: Kind, template_ref: String) -> NodeRestoreStartupLocal {
        NodeRestoreStartupLocal {
            kind,
            template_ref,
            application: None,
            warm: None,
            mounts: None,
            live_fs: None,
            toolkit_mounts: None,
            export_path: None,
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum Kind {
    #[serde(rename = "restore_startup_local")]
    RestoreStartupLocal,
}

impl Default for Kind {
    fn default() -> Kind {
        Self::RestoreStartupLocal
    }
}
