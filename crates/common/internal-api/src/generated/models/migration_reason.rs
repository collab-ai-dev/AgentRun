// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum MigrationReason {
    #[serde(rename = "unmovable")]
    Unmovable,
    #[serde(rename = "operation_in_flight")]
    OperationInFlight,
    #[serde(rename = "not_running")]
    NotRunning,
    #[serde(rename = "no_target")]
    NoTarget,
    #[serde(rename = "stop_timeout")]
    StopTimeout,
    #[serde(rename = "store_unavailable")]
    StoreUnavailable,
    #[serde(rename = "target_failed")]
    TargetFailed,
    #[serde(rename = "source_failed")]
    SourceFailed,
    #[serde(rename = "aborted")]
    Aborted,
    #[serde(rename = "sandbox_ended")]
    SandboxEnded,
    #[serde(rename = "deadline")]
    Deadline,
    #[serde(rename = "not_converging")]
    NotConverging,
}

impl std::fmt::Display for MigrationReason {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Unmovable => write!(f, "unmovable"),
            Self::OperationInFlight => write!(f, "operation_in_flight"),
            Self::NotRunning => write!(f, "not_running"),
            Self::NoTarget => write!(f, "no_target"),
            Self::StopTimeout => write!(f, "stop_timeout"),
            Self::StoreUnavailable => write!(f, "store_unavailable"),
            Self::TargetFailed => write!(f, "target_failed"),
            Self::SourceFailed => write!(f, "source_failed"),
            Self::Aborted => write!(f, "aborted"),
            Self::SandboxEnded => write!(f, "sandbox_ended"),
            Self::Deadline => write!(f, "deadline"),
            Self::NotConverging => write!(f, "not_converging"),
        }
    }
}

impl Default for MigrationReason {
    fn default() -> MigrationReason {
        Self::Unmovable
    }
}
