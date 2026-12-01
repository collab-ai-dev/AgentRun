// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

/// GuestDiagnosticCpu : What the guest's CPUs did since the previous sample, in thousandths of all of them.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GuestDiagnosticCpu {
    #[serde(rename = "busy_permille")]
    pub busy_permille: u64,
    #[serde(rename = "iowait_permille")]
    pub iowait_permille: u64,
    #[serde(rename = "steal_permille")]
    pub steal_permille: u64,
}

impl GuestDiagnosticCpu {
    /// What the guest's CPUs did since the previous sample, in thousandths of all of them.
    pub fn new(
        busy_permille: u64,
        iowait_permille: u64,
        steal_permille: u64,
    ) -> GuestDiagnosticCpu {
        GuestDiagnosticCpu {
            busy_permille,
            iowait_permille,
            steal_permille,
        }
    }
}
