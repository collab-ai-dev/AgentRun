// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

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
}

impl StartupCheckpoint {
    pub fn new(
        artifact_id: String,
        vcpus: u32,
        mem_mib: u64,
        built_at_ms: u64,
    ) -> StartupCheckpoint {
        StartupCheckpoint {
            artifact_id,
            vcpus,
            mem_mib,
            built_at_ms,
        }
    }
}
