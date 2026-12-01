// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateSentryOptions {
    #[serde(rename = "cpu_mitigations", skip_serializing_if = "Option::is_none")]
    pub cpu_mitigations: Option<bool>,
    #[serde(
        rename = "indirect_branch_barrier",
        skip_serializing_if = "Option::is_none"
    )]
    pub indirect_branch_barrier: Option<bool>,
    #[serde(rename = "user_namespace", skip_serializing_if = "Option::is_none")]
    pub user_namespace: Option<bool>,
    #[serde(
        rename = "landlock_file_rules",
        skip_serializing_if = "Option::is_none"
    )]
    pub landlock_file_rules: Option<bool>,
    #[serde(rename = "tenant_root", skip_serializing_if = "Option::is_none")]
    pub tenant_root: Option<bool>,
    #[serde(
        rename = "randomize_kstack_offset",
        skip_serializing_if = "Option::is_none"
    )]
    pub randomize_kstack_offset: Option<bool>,
    #[serde(rename = "init_on_alloc", skip_serializing_if = "Option::is_none")]
    pub init_on_alloc: Option<bool>,
}

impl TemplateSentryOptions {
    pub fn new() -> TemplateSentryOptions {
        TemplateSentryOptions {
            cpu_mitigations: None,
            indirect_branch_barrier: None,
            user_namespace: None,
            landlock_file_rules: None,
            tenant_root: None,
            randomize_kstack_offset: None,
            init_on_alloc: None,
        }
    }
}
