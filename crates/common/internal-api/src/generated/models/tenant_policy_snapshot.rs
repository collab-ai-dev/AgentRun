// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// TenantPolicySnapshot : Answered with ETag \"<epoch>.<revision>\"; a matching If-None-Match answers 304 with no body. The revision moves when a policy or a warm profile changes and when a template record a profile needs changes.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TenantPolicySnapshot {
    /// One history of the store's database. The revisions of two epochs do not compare. A database that was loaded from a backup, and one that went on after a failover, have another epoch than before.
    #[serde(rename = "epoch")]
    pub epoch: String,
    #[serde(rename = "revision")]
    pub revision: u64,
    #[serde(rename = "template_generation")]
    pub template_generation: u64,
    #[serde(rename = "policies")]
    pub policies: Vec<models::TenantPolicy>,
    #[serde(rename = "warm_profiles")]
    pub warm_profiles: Vec<models::StoreWarmProfile>,
    #[serde(rename = "warm_templates")]
    pub warm_templates: Vec<models::WarmTemplateView>,
}

impl TenantPolicySnapshot {
    /// Answered with ETag \"<epoch>.<revision>\"; a matching If-None-Match answers 304 with no body. The revision moves when a policy or a warm profile changes and when a template record a profile needs changes.
    pub fn new(
        epoch: String,
        revision: u64,
        template_generation: u64,
        policies: Vec<models::TenantPolicy>,
        warm_profiles: Vec<models::StoreWarmProfile>,
        warm_templates: Vec<models::WarmTemplateView>,
    ) -> TenantPolicySnapshot {
        TenantPolicySnapshot {
            epoch,
            revision,
            template_generation,
            policies,
            warm_profiles,
            warm_templates,
        }
    }
}
