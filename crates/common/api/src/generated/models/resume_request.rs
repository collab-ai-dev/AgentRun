// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResumeRequest {
    #[serde(
        rename = "restart_application",
        skip_serializing_if = "Option::is_none"
    )]
    pub restart_application: Option<bool>,
    #[serde(rename = "placement", skip_serializing_if = "Option::is_none")]
    pub placement: Option<models::ResumePlacement>,
    #[serde(rename = "remote_memory", skip_serializing_if = "Option::is_none")]
    pub remote_memory: Option<Vec<models::RemoteMemoryBackend>>,
    #[serde(rename = "root", skip_serializing_if = "Option::is_none")]
    pub root: Option<Vec<models::RootfsRealization>>,
    /// Applies to a sandbox paused to its disk alone.
    #[serde(rename = "vcpus", skip_serializing_if = "Option::is_none")]
    pub vcpus: Option<u32>,
    /// Applies to a sandbox paused to its disk alone.
    #[serde(rename = "mem_mib", skip_serializing_if = "Option::is_none")]
    pub mem_mib: Option<u64>,
}

impl ResumeRequest {
    pub fn new() -> ResumeRequest {
        ResumeRequest {
            restart_application: None,
            placement: None,
            remote_memory: None,
            root: None,
            vcpus: None,
            mem_mib: None,
        }
    }
}
