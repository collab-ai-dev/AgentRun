// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// TemplateStartVm : What the version's start makes of its VM, which a node that holds the version keeps with it: `sentry` only where the start asks for the sentry. The start itself comes with each boot alone, since its environment is a secret. Absent where the start asks nothing of the VM.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateStartVm {
    #[serde(rename = "sentry", skip_serializing_if = "Option::is_none")]
    pub sentry: Option<models::TemplateSentryOptions>,
    #[serde(rename = "disk_atime", skip_serializing_if = "Option::is_none")]
    pub disk_atime: Option<models::DiskAtime>,
    #[serde(rename = "dev_shm_mib", skip_serializing_if = "Option::is_none")]
    pub dev_shm_mib: Option<u32>,
    /// Whether the start declares this hook.
    #[serde(rename = "before_checkpoint")]
    pub before_checkpoint: bool,
    /// Whether the start declares this hook.
    #[serde(rename = "after_restore")]
    pub after_restore: bool,
}

impl TemplateStartVm {
    /// What the version's start makes of its VM, which a node that holds the version keeps with it: `sentry` only where the start asks for the sentry. The start itself comes with each boot alone, since its environment is a secret. Absent where the start asks nothing of the VM.
    pub fn new(before_checkpoint: bool, after_restore: bool) -> TemplateStartVm {
        TemplateStartVm {
            sentry: None,
            disk_atime: None,
            dev_shm_mib: None,
            before_checkpoint,
            after_restore,
        }
    }
}
