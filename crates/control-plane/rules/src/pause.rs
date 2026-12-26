//! What a pause becomes: a local pause, a local pause that its node archives later, or an archived
//! pause. It follows from what the request names and from the tenant's policy, and from nothing
//! else; the node's request is built from the plan, never from the policy.

use agentrun_error::PublicCode;
use agentrun_internal_api::models::{ArchiveTarget, PauseRetention};

use crate::error::{RefusedSnafu, Result};

/// What a request says of a pause's archive.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PauseAsk {
    /// Where the checkpoint is to be kept; none leaves it to the tenant's policy.
    pub retention: Option<PauseRetention>,
    /// The delay after which the node archives it, in place of the tenant's.
    pub archive_after_secs: Option<u64>,
}

/// What a tenant's policy says of its pauses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArchivePolicy {
    /// Where its archives go; none keeps every pause on its node.
    pub target: ArchiveTarget,
    /// How long after a pause its node archives it: 0 is at once.
    pub after_secs: u64,
}

impl ArchivePolicy {
    /// The delay each run of the tenant carries for the pauses its node takes on its own: none
    /// where the tenant archives nothing. 0 is a delay like any other.
    pub fn delay(self) -> Option<u64> {
        (self.target == ArchiveTarget::ObjectStorage).then_some(self.after_secs)
    }
}

/// What a pause becomes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PausePlan {
    /// The checkpoint stays on its node.
    Local,
    /// The pause answers at once, and its node archives the checkpoint this long after its seal.
    LocalThenArchive { after_secs: u64 },
    /// The pause is done when its checkpoint is in the cell's storage: a cluster operation.
    Archived,
}

impl PausePlan {
    /// The retention and the delay a node is asked for. An archived pause carries no delay.
    pub fn of_node(self) -> (PauseRetention, Option<u64>) {
        match self {
            PausePlan::Local => (PauseRetention::NodeLocal, None),
            PausePlan::LocalThenArchive { after_secs } => {
                (PauseRetention::NodeLocal, Some(after_secs))
            }
            PausePlan::Archived => (PauseRetention::Archived, None),
        }
    }
}

/// The plan of a pause that asks for `ask` under `policy`.
pub fn pause_plan(ask: PauseAsk, policy: ArchivePolicy) -> Result<PausePlan> {
    let archives = policy.target == ArchiveTarget::ObjectStorage;
    match (ask.retention, ask.archive_after_secs) {
        (Some(_), Some(_)) => RefusedSnafu {
            code: PublicCode::UnsupportedCombination,
            message: "archive_after_secs takes no retention",
        }
        .fail(),
        (None, Some(_)) if !archives => RefusedSnafu {
            code: PublicCode::LifecycleConflict,
            message: "archive_after_secs needs the tenant's archive target object_storage",
        }
        .fail(),
        (Some(PauseRetention::Archived), None) if !archives => RefusedSnafu {
            code: PublicCode::LifecycleConflict,
            message: "an archived pause needs the tenant's archive target object_storage",
        }
        .fail(),
        (None, Some(after_secs)) => Ok(PausePlan::LocalThenArchive { after_secs }),
        (Some(PauseRetention::Archived), None) => Ok(PausePlan::Archived),
        (Some(PauseRetention::NodeLocal), None) => Ok(PausePlan::Local),
        (None, None) if !archives => Ok(PausePlan::Local),
        (None, None) if policy.after_secs == 0 => Ok(PausePlan::Archived),
        (None, None) => Ok(PausePlan::LocalThenArchive {
            after_secs: policy.after_secs,
        }),
    }
}

#[cfg(test)]
#[path = "pause.test.rs"]
mod tests;
