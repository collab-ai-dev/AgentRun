// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum TemplateRestart {
    #[serde(rename = "never")]
    Never,
    #[serde(rename = "on_failure")]
    OnFailure,
    #[serde(rename = "always")]
    Always,
}

impl std::fmt::Display for TemplateRestart {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Never => write!(f, "never"),
            Self::OnFailure => write!(f, "on_failure"),
            Self::Always => write!(f, "always"),
        }
    }
}

impl Default for TemplateRestart {
    fn default() -> TemplateRestart {
        Self::Never
    }
}
