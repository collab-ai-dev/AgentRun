// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum ResumeMode {
    #[serde(rename = "memory_restore")]
    MemoryRestore,
    #[serde(rename = "cold_boot")]
    ColdBoot,
}

impl std::fmt::Display for ResumeMode {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::MemoryRestore => write!(f, "memory_restore"),
            Self::ColdBoot => write!(f, "cold_boot"),
        }
    }
}

impl Default for ResumeMode {
    fn default() -> ResumeMode {
        Self::MemoryRestore
    }
}
