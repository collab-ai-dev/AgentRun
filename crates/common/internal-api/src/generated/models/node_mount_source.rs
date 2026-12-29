// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeMountSource {
    #[serde(rename = "kind")]
    pub kind: models::NodeMountSourceKind,
    #[serde(rename = "path", skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(rename = "socket_path", skip_serializing_if = "Option::is_none")]
    pub socket_path: Option<String>,
    #[serde(rename = "export_id", skip_serializing_if = "Option::is_none")]
    pub export_id: Option<String>,
    #[serde(rename = "provider", skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(rename = "volume", skip_serializing_if = "Option::is_none")]
    pub volume: Option<String>,
    #[serde(rename = "options", skip_serializing_if = "Option::is_none")]
    pub options: Option<std::collections::HashMap<String, String>>,
    #[serde(rename = "size_bytes", skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
    #[serde(rename = "fs", skip_serializing_if = "Option::is_none")]
    pub fs: Option<models::NodeMountEphemeralFs>,
    #[serde(rename = "owner", skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    #[serde(rename = "mode", skip_serializing_if = "Option::is_none")]
    pub mode: Option<u64>,
    /// An ephemeral disk that keeps disk versions: no capture leaves it out.
    #[serde(rename = "keeps_versions", skip_serializing_if = "Option::is_none")]
    pub keeps_versions: Option<bool>,
    #[serde(rename = "from_version", skip_serializing_if = "Option::is_none")]
    pub from_version: Option<String>,
    #[serde(rename = "access", skip_serializing_if = "Option::is_none")]
    pub access: Option<models::NodeMountAccess>,
    #[serde(rename = "subpath", skip_serializing_if = "Option::is_none")]
    pub subpath: Option<String>,
    #[serde(rename = "secret_ref", skip_serializing_if = "Option::is_none")]
    pub secret_ref: Option<String>,
}

impl NodeMountSource {
    pub fn new(kind: models::NodeMountSourceKind) -> NodeMountSource {
        NodeMountSource {
            kind,
            path: None,
            socket_path: None,
            export_id: None,
            provider: None,
            volume: None,
            options: None,
            size_bytes: None,
            fs: None,
            owner: None,
            mode: None,
            keeps_versions: None,
            from_version: None,
            access: None,
            subpath: None,
            secret_ref: None,
        }
    }
}
