// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// TemplateRuntime : The runtime that the root's disk chain document names, in the document's own form. Absent where it names none, which is a Linux guest of an architecture not stated.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateRuntime {
    #[serde(rename = "platform")]
    pub platform: models::TemplatePlatform,
    #[serde(rename = "boot")]
    pub boot: models::TemplateRuntimeBoot,
}

impl TemplateRuntime {
    /// The runtime that the root's disk chain document names, in the document's own form. Absent where it names none, which is a Linux guest of an architecture not stated.
    pub fn new(
        platform: models::TemplatePlatform,
        boot: models::TemplateRuntimeBoot,
    ) -> TemplateRuntime {
        TemplateRuntime { platform, boot }
    }
}
