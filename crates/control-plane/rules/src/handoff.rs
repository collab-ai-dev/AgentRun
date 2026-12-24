//! Who may take a handed-off sandbox next, and when nobody may any more. The checkpoint is
//! committed and the guest runs nowhere: each attempt gives it to one node, and the last one is its
//! source's own, which still holds what it needs. Two drivers may work on one handoff at once, and
//! both ask here.

use agentrun_error::PublicCode;
use agentrun_identity::Uuid;
use agentrun_internal_api::models::{HandoffAttempt, NodeInstanceKey};

use crate::error::{RefusedSnafu, Result};

/// A committed handoff whose sandbox runs nowhere.
#[derive(Clone, Copy, Debug)]
pub struct Handoff<'a> {
    /// The incarnation that gave the sandbox away.
    pub source: &'a NodeInstanceKey,
    /// The attempts made, the oldest first. None of them runs the sandbox.
    pub attempts: &'a [HandoffAttempt],
    /// The attempts it may take.
    pub retry_attempts: u64,
    /// When its window ends, in Unix milliseconds.
    pub retry_until_ms: i64,
}

impl Handoff<'_> {
    fn left(&self) -> u64 {
        self.retry_attempts
            .saturating_sub(self.attempts.len() as u64)
    }

    /// Nothing comes after the source: no node is nearer to the sandbox.
    fn source_tried(&self) -> bool {
        self.attempts
            .iter()
            .any(|a| a.owner.node_id == self.source.node_id)
    }

    /// Whether no further attempt may be made, so that the checkpoint stays an archive.
    pub fn spent(&self, now_ms: i64) -> bool {
        self.left() == 0 || now_ms >= self.retry_until_ms || self.source_tried()
    }

    /// Whether `target` may take the sandbox next, with the restore `operation`. `source_open` is
    /// whether the source's node is still there to take the last attempt; a node that rebooted is.
    pub fn check_assign(
        &self,
        target: &NodeInstanceKey,
        operation: &Uuid,
        source_open: bool,
        now_ms: i64,
    ) -> Result<()> {
        let refusal = if now_ms >= self.retry_until_ms {
            "the handoff's retry window is spent"
        } else if self.left() == 0 {
            "the handoff's attempts are spent"
        } else if self.source_tried() {
            "the handoff's source had its attempt, which is the last"
        } else if self
            .attempts
            .iter()
            .any(|a| a.owner.instance_uid == target.instance_uid)
        {
            "the node had an attempt of this handoff"
        } else if self.attempts.iter().any(|a| a.operation_id == *operation) {
            "the restore belongs to an earlier attempt of this handoff"
        } else if self.left() == 1 && source_open && target.node_id != self.source.node_id {
            "the last attempt of the handoff is its source's"
        } else {
            return Ok(());
        };
        RefusedSnafu {
            code: PublicCode::LifecycleConflict,
            message: refusal,
        }
        .fail()
    }

    /// Whether the handoff may be given up.
    pub fn check_exhaust(&self, now_ms: i64) -> Result<()> {
        if self.spent(now_ms) {
            return Ok(());
        }
        RefusedSnafu {
            code: PublicCode::LifecycleConflict,
            message: "attempts and time remain to the handoff",
        }
        .fail()
    }
}

#[cfg(test)]
#[path = "handoff.test.rs"]
mod tests;
