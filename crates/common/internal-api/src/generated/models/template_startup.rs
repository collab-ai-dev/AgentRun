// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateStartup {
    #[serde(rename = "artifact_id")]
    pub artifact_id: String,
    #[serde(rename = "vcpus")]
    pub vcpus: u32,
    #[serde(rename = "mem_mib")]
    pub mem_mib: u64,
    #[serde(rename = "network")]
    pub network: models::GuestNetworkShape,
    #[serde(rename = "class")]
    pub class: models::NodeClass,
    #[serde(rename = "tools_drive_digest", skip_serializing_if = "Option::is_none")]
    pub tools_drive_digest: Option<String>,
    #[serde(rename = "built_at")]
    pub built_at: i64,
    #[serde(rename = "producer")]
    pub producer: models::TemplateStartupProducer,
}

impl TemplateStartup {
    pub fn new(
        artifact_id: String,
        vcpus: u32,
        mem_mib: u64,
        network: models::GuestNetworkShape,
        class: models::NodeClass,
        built_at: i64,
        producer: models::TemplateStartupProducer,
    ) -> TemplateStartup {
        TemplateStartup {
            artifact_id,
            vcpus,
            mem_mib,
            network,
            class,
            tools_drive_digest: None,
            built_at,
            producer,
        }
    }
}
