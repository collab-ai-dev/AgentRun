// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

/// SandboxEndReason : Why a node or the cell ended a sandbox. expiry_pause_refused: its mounts refused the pause its expiry asks, for good or for too long. backing_lost: the memory or disk backing the VM read through ended or stopped answering while its remote process served (written by the keepers, and at its VMM's exit). host_lost: the admin worker's retirement round tombstoned an unprotected sandbox of a retired incarnation.
/// Why a node or the cell ended a sandbox. expiry_pause_refused: its mounts refused the pause its expiry asks, for good or for too long. backing_lost: the memory or disk backing the VM read through ended or stopped answering while its remote process served (written by the keepers, and at its VMM's exit). host_lost: the admin worker's retirement round tombstoned an unprotected sandbox of a retired incarnation.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum SandboxEndReason {
    #[serde(rename = "disk_pressure")]
    DiskPressure,
    #[serde(rename = "oom_killed")]
    OomKilled,
    #[serde(rename = "vmm_exited")]
    VmmExited,
    #[serde(rename = "hook_aborted")]
    HookAborted,
    #[serde(rename = "expiry_pause_refused")]
    ExpiryPauseRefused,
    #[serde(rename = "backing_lost")]
    BackingLost,
    #[serde(rename = "host_lost")]
    HostLost,
}

impl std::fmt::Display for SandboxEndReason {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::DiskPressure => write!(f, "disk_pressure"),
            Self::OomKilled => write!(f, "oom_killed"),
            Self::VmmExited => write!(f, "vmm_exited"),
            Self::HookAborted => write!(f, "hook_aborted"),
            Self::ExpiryPauseRefused => write!(f, "expiry_pause_refused"),
            Self::BackingLost => write!(f, "backing_lost"),
            Self::HostLost => write!(f, "host_lost"),
        }
    }
}

impl Default for SandboxEndReason {
    fn default() -> SandboxEndReason {
        Self::DiskPressure
    }
}
