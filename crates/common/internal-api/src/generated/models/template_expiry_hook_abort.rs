// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum TemplateExpiryHookAbort {
    #[serde(rename = "kill")]
    Kill,
    #[serde(rename = "filesystem_only")]
    FilesystemOnly,
}

impl std::fmt::Display for TemplateExpiryHookAbort {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Kill => write!(f, "kill"),
            Self::FilesystemOnly => write!(f, "filesystem_only"),
        }
    }
}

impl Default for TemplateExpiryHookAbort {
    fn default() -> TemplateExpiryHookAbort {
        Self::Kill
    }
}
