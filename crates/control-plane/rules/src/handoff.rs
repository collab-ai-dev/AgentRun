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

/// What is known of the node that gave the sandbox away.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// It takes its sandbox back; one that started again does too, for its files are still there.
    Open,
    /// It is to be emptied: it takes its sandbox back where no other node takes it.
    Leaving,
    /// The registry knows it no more, or it is silent.
    Gone,
    /// This process cannot tell.
    Unsure,
}

/// Who gets a handed-off sandbox next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    /// Nobody: the checkpoint stays an archive.
    GiveUp,
    /// Its source.
    Source,
    /// The best of the nodes that had no attempt. Where none has room the source gets it, if
    /// `or_source`: a guest that runs where it was is better off than one that waits.
    /// `source_closed` is to be said to the store, which keeps the last attempt for the source.
    Another {
        or_source: bool,
        source_closed: bool,
    },
    /// Nobody yet: the source may have to be the one.
    Wait,
}

impl Handoff<'_> {
    /// Who gets the sandbox next, now that it runs nowhere.
    pub fn turn(&self, source: Source, now_ms: i64) -> Turn {
        if self.spent(now_ms) {
            return Turn::GiveUp;
        }
        let last = self.left() == 1;
        match source {
            Source::Open if last => Turn::Source,
            Source::Unsure if last => Turn::Wait,
            Source::Open | Source::Leaving => Turn::Another {
                or_source: true,
                source_closed: last,
            },
            Source::Gone | Source::Unsure => Turn::Another {
                or_source: false,
                source_closed: last,
            },
        }
    }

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
