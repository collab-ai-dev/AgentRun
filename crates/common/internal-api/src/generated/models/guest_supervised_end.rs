// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

/// GuestSupervisedEnd : oom_killed: the guest kernel's OOM killer ended the application's own process. liveness: the agent ended it for a failed liveness.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GuestSupervisedEnd {
    #[serde(rename = "exit_code")]
    pub exit_code: i32,
    #[serde(rename = "oom_killed")]
    pub oom_killed: bool,
    #[serde(rename = "liveness")]
    pub liveness: bool,
    #[serde(rename = "at_unix_ms")]
    pub at_unix_ms: u64,
}

impl GuestSupervisedEnd {
    /// oom_killed: the guest kernel's OOM killer ended the application's own process. liveness: the agent ended it for a failed liveness.
    pub fn new(
        exit_code: i32,
        oom_killed: bool,
        liveness: bool,
        at_unix_ms: u64,
    ) -> GuestSupervisedEnd {
        GuestSupervisedEnd {
            exit_code,
            oom_killed,
            liveness,
            at_unix_ms,
        }
    }
}
