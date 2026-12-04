// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeBootRegistered {
    #[serde(rename = "kind")]
    pub kind: Kind,
    #[serde(rename = "registered")]
    pub registered: models::RegisteredTemplateRef,
    #[serde(rename = "application", skip_serializing_if = "Option::is_none")]
    pub application: Option<models::TemplateStart>,
    #[serde(rename = "mounts", skip_serializing_if = "Option::is_none")]
    pub mounts: Option<Vec<models::NodeMountDeclaration>>,
    #[serde(rename = "live_fs", skip_serializing_if = "Option::is_none")]
    pub live_fs: Option<models::NodeLiveFs>,
    #[serde(rename = "toolkit_mounts", skip_serializing_if = "Option::is_none")]
    pub toolkit_mounts: Option<Vec<models::NodeToolkitMount>>,
    #[serde(rename = "export_path", skip_serializing_if = "Option::is_none")]
    pub export_path: Option<String>,
    #[serde(rename = "mount_placeholders", skip_serializing_if = "Option::is_none")]
    pub mount_placeholders: Option<Vec<String>>,
    #[serde(rename = "warm", skip_serializing_if = "Option::is_none")]
    pub warm: Option<models::NodeWarmSpec>,
    #[serde(rename = "vcpus_max", skip_serializing_if = "Option::is_none")]
    pub vcpus_max: Option<u32>,
    #[serde(rename = "mem_resize", skip_serializing_if = "Option::is_none")]
    pub mem_resize: Option<models::MemResize>,
}

impl NodeBootRegistered {
    pub fn new(kind: Kind, registered: models::RegisteredTemplateRef) -> NodeBootRegistered {
        NodeBootRegistered {
            kind,
            registered,
            application: None,
            mounts: None,
            live_fs: None,
            toolkit_mounts: None,
            export_path: None,
            mount_placeholders: None,
            warm: None,
            vcpus_max: None,
            mem_resize: None,
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum Kind {
    #[serde(rename = "boot_registered")]
    BootRegistered,
}

impl Default for Kind {
    fn default() -> Kind {
        Self::BootRegistered
    }
}
