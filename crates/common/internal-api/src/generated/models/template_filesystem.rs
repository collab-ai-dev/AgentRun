// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum TemplateFilesystem {
    #[serde(rename = "ext4")]
    Ext4,
    #[serde(rename = "erofs")]
    Erofs,
    #[serde(rename = "whole_disk")]
    WholeDisk,
}

impl std::fmt::Display for TemplateFilesystem {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Ext4 => write!(f, "ext4"),
            Self::Erofs => write!(f, "erofs"),
            Self::WholeDisk => write!(f, "whole_disk"),
        }
    }
}

impl Default for TemplateFilesystem {
    fn default() -> TemplateFilesystem {
        Self::Ext4
    }
}
