// Generated from specs/openapi/e2b.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct SandboxLifecycle {
    #[serde(rename = "autoResume")]
    pub auto_resume: bool,
    #[serde(rename = "onTimeout")]
    pub on_timeout: models::SandboxOnTimeout,
}

impl SandboxLifecycle {
    pub fn new(auto_resume: bool, on_timeout: models::SandboxOnTimeout) -> SandboxLifecycle {
        SandboxLifecycle {
            auto_resume,
            on_timeout,
        }
    }
}
