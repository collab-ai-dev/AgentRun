// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

/// GuestHookRun : The latest run of the template's hook of one point, at at_unix_ms by the guest's clock. reason checkpoint: a capture followed; restored: the guest resumed from a snapshot; source_resumed: the guest a capture took runs on. outcome failed: the hook ended otherwise than well, or did not start; timed_out: it ran past its time and the agent ended it; started: an async hook the agent did not wait for.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GuestHookRun {
    #[serde(rename = "point")]
    pub point: Point,
    #[serde(rename = "reason")]
    pub reason: Reason,
    #[serde(rename = "outcome")]
    pub outcome: Outcome,
    #[serde(rename = "at_unix_ms")]
    pub at_unix_ms: u64,
    #[serde(rename = "duration_ms")]
    pub duration_ms: u64,
}

impl GuestHookRun {
    /// The latest run of the template's hook of one point, at at_unix_ms by the guest's clock. reason checkpoint: a capture followed; restored: the guest resumed from a snapshot; source_resumed: the guest a capture took runs on. outcome failed: the hook ended otherwise than well, or did not start; timed_out: it ran past its time and the agent ended it; started: an async hook the agent did not wait for.
    pub fn new(
        point: Point,
        reason: Reason,
        outcome: Outcome,
        at_unix_ms: u64,
        duration_ms: u64,
    ) -> GuestHookRun {
        GuestHookRun {
            point,
            reason,
            outcome,
            at_unix_ms,
            duration_ms,
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum Point {
    #[serde(rename = "before_checkpoint")]
    BeforeCheckpoint,
    #[serde(rename = "after_restore")]
    AfterRestore,
}

impl Default for Point {
    fn default() -> Point {
        Self::BeforeCheckpoint
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum Reason {
    #[serde(rename = "checkpoint")]
    Checkpoint,
    #[serde(rename = "restored")]
    Restored,
    #[serde(rename = "source_resumed")]
    SourceResumed,
}

impl Default for Reason {
    fn default() -> Reason {
        Self::Checkpoint
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum Outcome {
    #[serde(rename = "passed")]
    Passed,
    #[serde(rename = "failed")]
    Failed,
    #[serde(rename = "timed_out")]
    TimedOut,
    #[serde(rename = "started")]
    Started,
}

impl Default for Outcome {
    fn default() -> Outcome {
        Self::Passed
    }
}
