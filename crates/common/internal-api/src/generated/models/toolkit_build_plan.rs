// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// ToolkitBuildPlan : A toolkit build as its operation records it, so the admin worker can send it again to the node the plan names while that node keeps no result of it.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolkitBuildPlan {
    #[serde(rename = "request")]
    pub request: models::NodeToolkitBuildRequest,
    #[serde(rename = "sealed_source", skip_serializing_if = "Option::is_none")]
    pub sealed_source: Option<models::SealedToolkitSource>,
}

impl ToolkitBuildPlan {
    /// A toolkit build as its operation records it, so the admin worker can send it again to the node the plan names while that node keeps no result of it.
    pub fn new(request: models::NodeToolkitBuildRequest) -> ToolkitBuildPlan {
        ToolkitBuildPlan {
            request,
            sealed_source: None,
        }
    }
}
