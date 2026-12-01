// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum TemplateHookFailure {
    #[serde(rename = "ignore")]
    Ignore,
    #[serde(rename = "abort")]
    Abort,
}

impl std::fmt::Display for TemplateHookFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Ignore => write!(f, "ignore"),
            Self::Abort => write!(f, "abort"),
        }
    }
}

impl Default for TemplateHookFailure {
    fn default() -> TemplateHookFailure {
        Self::Ignore
    }
}
