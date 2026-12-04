// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum TemplateStartupProducer {
    #[serde(rename = "source")]
    Source,
    #[serde(rename = "start")]
    Start,
}

impl std::fmt::Display for TemplateStartupProducer {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Source => write!(f, "source"),
            Self::Start => write!(f, "start"),
        }
    }
}

impl Default for TemplateStartupProducer {
    fn default() -> TemplateStartupProducer {
        Self::Source
    }
}
