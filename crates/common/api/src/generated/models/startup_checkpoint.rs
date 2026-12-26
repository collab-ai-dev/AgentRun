// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct StartupCheckpoint {
    #[serde(rename = "artifact_id")]
    pub artifact_id: String,
    #[serde(rename = "vcpus")]
    pub vcpus: u32,
    #[serde(rename = "mem_mib")]
    pub mem_mib: u64,
    #[serde(rename = "built_at_ms")]
    pub built_at_ms: u64,
    #[serde(rename = "class")]
    pub class: models::NodeClass,
    /// Whether a create can start from it: its artifact exists and is ready.
    #[serde(rename = "ready")]
    pub ready: bool,
    /// The nodes that take creates now and restore it, by the rule that places a create. Absent where this replica hears no node.
    #[serde(rename = "nodes", skip_serializing_if = "Option::is_none")]
    pub nodes: Option<u64>,
}

impl StartupCheckpoint {
    pub fn new(
        artifact_id: String,
        vcpus: u32,
        mem_mib: u64,
        built_at_ms: u64,
        class: models::NodeClass,
        ready: bool,
    ) -> StartupCheckpoint {
        StartupCheckpoint {
            artifact_id,
            vcpus,
            mem_mib,
            built_at_ms,
            class,
            ready,
            nodes: None,
        }
    }
}
