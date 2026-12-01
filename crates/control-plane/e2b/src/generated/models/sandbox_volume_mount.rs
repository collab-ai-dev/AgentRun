// Generated from specs/openapi/e2b.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SandboxVolumeMount {
    /// `<provider>://<volume>[/<subpath>][?secret=<ref>&access=<access>&cache=<bool>]`.
    #[serde(rename = "name")]
    pub name: String,
    /// The guest path.
    #[serde(rename = "path")]
    pub path: String,
}

impl SandboxVolumeMount {
    pub fn new(name: String, path: String) -> SandboxVolumeMount {
        SandboxVolumeMount { name, path }
    }
}
