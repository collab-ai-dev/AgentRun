// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateTools {
    #[serde(rename = "release")]
    pub release: String,
    #[serde(rename = "image")]
    pub image: models::ToolsImage,
    /// The kernels that a boot of the version takes one of, at most one for each kind of node; a version runs on no node of a kind it pins none for. Absent where the guest boots no kernel of the release.
    #[serde(rename = "kernels", skip_serializing_if = "Option::is_none")]
    pub kernels: Option<Vec<models::ToolsKernel>>,
}

impl TemplateTools {
    pub fn new(release: String, image: models::ToolsImage) -> TemplateTools {
        TemplateTools {
            release,
            image,
            kernels: None,
        }
    }
}
