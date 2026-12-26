// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CoordinatorPlan {
    #[serde(rename = "source_node", deserialize_with = "Option::deserialize")]
    pub source_node: Option<models::NodeInstanceKey>,
    #[serde(rename = "target_node", deserialize_with = "Option::deserialize")]
    pub target_node: Option<models::NodeInstanceKey>,
    #[serde(
        rename = "fork_source_request",
        deserialize_with = "Option::deserialize"
    )]
    pub fork_source_request: Option<models::NodeForkSourceRequest>,
    #[serde(rename = "accepted_at")]
    pub accepted_at: u64,
    #[serde(
        rename = "fork_network_authority",
        skip_serializing_if = "Option::is_none"
    )]
    pub fork_network_authority: Option<models::NodeNetworkAuthority>,
    #[serde(rename = "fork_virt", skip_serializing_if = "Option::is_none")]
    pub fork_virt: Option<models::TenantVirt>,
    #[serde(
        rename = "template_prepare_request",
        skip_serializing_if = "Option::is_none"
    )]
    pub template_prepare_request: Option<models::NodeTemplatePrepareRequest>,
    #[serde(rename = "template_publish", skip_serializing_if = "Option::is_none")]
    pub template_publish: Option<models::TemplatePublishPlan>,
    #[serde(
        rename = "migration_on_timeout",
        skip_serializing_if = "Option::is_none"
    )]
    pub migration_on_timeout: Option<models::HandoffOnTimeout>,
    #[serde(rename = "toolkit_build", skip_serializing_if = "Option::is_none")]
    pub toolkit_build: Option<models::ToolkitBuildPlan>,
}

impl CoordinatorPlan {
    pub fn new(
        source_node: Option<models::NodeInstanceKey>,
        target_node: Option<models::NodeInstanceKey>,
        fork_source_request: Option<models::NodeForkSourceRequest>,
        accepted_at: u64,
    ) -> CoordinatorPlan {
        CoordinatorPlan {
            source_node,
            target_node,
            fork_source_request,
            accepted_at,
            fork_network_authority: None,
            fork_virt: None,
            template_prepare_request: None,
            template_publish: None,
            migration_on_timeout: None,
            toolkit_build: None,
        }
    }
}
