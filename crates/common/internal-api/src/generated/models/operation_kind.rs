// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum OperationKind {
    #[serde(rename = "pause")]
    Pause,
    #[serde(rename = "fork")]
    Fork,
    #[serde(rename = "template_prepare")]
    TemplatePrepare,
    #[serde(rename = "template_publish")]
    TemplatePublish,
    #[serde(rename = "migrate")]
    Migrate,
    #[serde(rename = "toolkit_build")]
    ToolkitBuild,
}

impl std::fmt::Display for OperationKind {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Pause => write!(f, "pause"),
            Self::Fork => write!(f, "fork"),
            Self::TemplatePrepare => write!(f, "template_prepare"),
            Self::TemplatePublish => write!(f, "template_publish"),
            Self::Migrate => write!(f, "migrate"),
            Self::ToolkitBuild => write!(f, "toolkit_build"),
        }
    }
}

impl Default for OperationKind {
    fn default() -> OperationKind {
        Self::Pause
    }
}
