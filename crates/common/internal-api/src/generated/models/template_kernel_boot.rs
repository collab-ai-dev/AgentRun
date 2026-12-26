// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateKernelBoot {
    #[serde(rename = "kind")]
    pub kind: Kind,
}

impl TemplateKernelBoot {
    pub fn new(kind: Kind) -> TemplateKernelBoot {
        TemplateKernelBoot { kind }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum Kind {
    #[serde(rename = "linux_kernel")]
    LinuxKernel,
}

impl Default for Kind {
    fn default() -> Kind {
        Self::LinuxKernel
    }
}
