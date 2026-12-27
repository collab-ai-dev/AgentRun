// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolsImage {
    #[serde(rename = "system")]
    pub system: System,
    #[serde(rename = "architecture")]
    pub architecture: Architecture,
    #[serde(rename = "flavor")]
    pub flavor: Flavor,
    #[serde(rename = "digest")]
    pub digest: String,
    #[serde(rename = "size_bytes")]
    pub size_bytes: u64,
    #[serde(rename = "format")]
    pub format: Format,
    #[serde(rename = "tools_version", skip_serializing_if = "Option::is_none")]
    pub tools_version: Option<String>,
    #[serde(rename = "agent_wire")]
    pub agent_wire: String,
    #[serde(rename = "envd_version", skip_serializing_if = "Option::is_none")]
    pub envd_version: Option<String>,
    /// The upstream commit the image's SDK daemon was built of. A node fetches and boots an image only where its daemon's version and commit are of the releases it was tested with.
    #[serde(rename = "envd_commit", skip_serializing_if = "Option::is_none")]
    pub envd_commit: Option<String>,
    #[serde(rename = "sentry_revision", skip_serializing_if = "Option::is_none")]
    pub sentry_revision: Option<u32>,
    /// The physical copy the release's upload wrote at the cell's durable origin (`objects/<digest>.<copy>`): a node that does not hold the image fetches it there. Absent, a node boots the image only from its own pool.
    #[serde(rename = "copy", skip_serializing_if = "Option::is_none")]
    pub copy: Option<String>,
}

impl ToolsImage {
    pub fn new(
        system: System,
        architecture: Architecture,
        flavor: Flavor,
        digest: String,
        size_bytes: u64,
        format: Format,
        agent_wire: String,
    ) -> ToolsImage {
        ToolsImage {
            system,
            architecture,
            flavor,
            digest,
            size_bytes,
            format,
            tools_version: None,
            agent_wire,
            envd_version: None,
            envd_commit: None,
            sentry_revision: None,
            copy: None,
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum System {
    #[serde(rename = "linux")]
    Linux,
    #[serde(rename = "windows")]
    Windows,
    #[serde(rename = "macos")]
    Macos,
}

impl Default for System {
    fn default() -> System {
        Self::Linux
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum Architecture {
    #[serde(rename = "x86_64")]
    X8664,
    #[serde(rename = "aarch64")]
    Aarch64,
}

impl Default for Architecture {
    fn default() -> Architecture {
        Self::X8664
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum Flavor {
    #[serde(rename = "plain")]
    Plain,
    #[serde(rename = "envd")]
    Envd,
    #[serde(rename = "agent")]
    Agent,
}

impl Default for Flavor {
    fn default() -> Flavor {
        Self::Plain
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum Format {
    #[serde(rename = "tools-erofs")]
    ToolsErofs,
    #[serde(rename = "agent-disk-fat32")]
    AgentDiskFat32,
}

impl Default for Format {
    fn default() -> Format {
        Self::ToolsErofs
    }
}
