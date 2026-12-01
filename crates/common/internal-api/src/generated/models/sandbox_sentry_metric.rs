// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SandboxSentryMetric {
    #[serde(rename = "name")]
    pub name: String,
    #[serde(rename = "kind")]
    pub kind: Kind,
    #[serde(rename = "labels")]
    pub labels: std::collections::HashMap<String, String>,
    #[serde(rename = "value")]
    pub value: u64,
}

impl SandboxSentryMetric {
    pub fn new(
        name: String,
        kind: Kind,
        labels: std::collections::HashMap<String, String>,
        value: u64,
    ) -> SandboxSentryMetric {
        SandboxSentryMetric {
            name,
            kind,
            labels,
            value,
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum Kind {
    #[serde(rename = "counter")]
    Counter,
    #[serde(rename = "gauge")]
    Gauge,
}

impl Default for Kind {
    fn default() -> Kind {
        Self::Counter
    }
}
