// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// NodeResumeReady : The sandbox as its node runs it again, so that who asked needs no record of its own. `resume_mode` is how it was brought back; the record of a guest that runs has none.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeResumeReady {
    #[serde(rename = "sandbox")]
    pub sandbox: models::NodeSandboxRecord,
    #[serde(rename = "resume_mode")]
    pub resume_mode: models::ResumeMode,
    #[serde(rename = "data_plane")]
    pub data_plane: models::DataPlaneEndpoint,
}

impl NodeResumeReady {
    /// The sandbox as its node runs it again, so that who asked needs no record of its own. `resume_mode` is how it was brought back; the record of a guest that runs has none.
    pub fn new(
        sandbox: models::NodeSandboxRecord,
        resume_mode: models::ResumeMode,
        data_plane: models::DataPlaneEndpoint,
    ) -> NodeResumeReady {
        NodeResumeReady {
            sandbox,
            resume_mode,
            data_plane,
        }
    }
}
