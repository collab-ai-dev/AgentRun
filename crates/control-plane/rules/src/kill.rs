//! What a kill does with what it finds. A kill names a sandbox, never a run, and is done only when
//! it has proof: the run ended at its node, or nothing runs and nothing can start; and where the
//! store holds an anchor of the sandbox, or may come to hold one, that anchor is a tombstone.
//!
//! The kill starts at the node that a hint or the sandbox's tag names. From then on the anchor
//! decides: a tombstone that is refused because the anchor moved sends the kill back to it.
//!
//! | A crash, or a lost answer, after | Leaves | Who ends it |
//! |---|---|---|
//! | the node ended the run | an ended row; an anchor that still names the run, where it has one | the caller's repeat: the node replays, and the tombstone follows; else the node reports the end itself ([`on_report`]) |
//! | the target of a pending restore was fenced | a pending anchor whose target says `failed` | the repeat; else the settling round reverts it |
//! | the tombstone was written | nothing open | the repeat finds the tombstone of its own operation |

use agentrun_identity::Uuid;
use agentrun_internal_api::models::{
    AbsentAnchorExpectation, ActiveAnchor, ActiveAnchorExpectation, AnchorExpectation,
    ArchivedAnchor, ArchivedAnchorExpectation, DeletedAnchor, NodeInstanceKey,
    NodeRestoreFenceOutcome, NodeSandboxLifecycle, NodeSandboxRecord, PendingAnchorExpectation,
    PendingRestore, SandboxAnchor, absent_anchor_expectation, active_anchor_expectation,
    archived_anchor_expectation, pending_anchor_expectation,
};

/// The most anchors one kill acts on. A sandbox can hardly change its state more often within one
/// request; past them the caller asks again.
pub const ROUNDS: usize = 3;

/// A run that has ended at its node: the node's own word.
#[derive(Clone, Debug, PartialEq)]
pub struct Ended {
    pub owner: NodeInstanceKey,
    pub tenancy: u64,
    /// The store may hold, or may come to hold, an anchor of the run although its tenancy is 0:
    /// the node has sent the commit of an archive, a handoff or a replica of it.
    pub archive_in_flight: bool,
}

impl Ended {
    /// What an ended row says; none where the row does not say that the run ended there.
    pub fn of(record: &NodeSandboxRecord) -> Option<Self> {
        let over = matches!(
            record.state,
            NodeSandboxLifecycle::TerminalLocal | NodeSandboxLifecycle::Killing
        );
        if over && record.ended_here != Some(false) {
            Ended::said_by(record)
        } else {
            None
        }
    }

    /// The run of a node's success answer to a kill, whatever the row states: a node that could
    /// not record a kill yet has ended the run all the same. None where the tenancy is no number.
    pub fn said_by(record: &NodeSandboxRecord) -> Option<Self> {
        Some(Ended {
            owner: record.owner.clone(),
            tenancy: record.tenancy.parse().ok()?,
            archive_in_flight: record.archive_in_flight == Some(true),
        })
    }

    /// The anchor its tombstone replaces: none where the run never had one and never will, whose
    /// kill makes no store call.
    pub fn anchor_to_expect(&self) -> Option<AnchorExpectation> {
        if self.tenancy > 0 {
            Some(active(&self.owner, &self.tenancy.to_string()))
        } else if self.archive_in_flight {
            Some(absent())
        } else {
            None
        }
    }
}

/// The restore of a pending anchor, as its target is asked about it.
#[derive(Clone, Debug, PartialEq)]
pub struct Assignment {
    pub owner: NodeInstanceKey,
    pub tenancy: String,
    pub operation_id: Uuid,
    pub lease_until: i64,
}

impl Assignment {
    /// The assignment of `anchor`'s pending restore.
    pub fn of(anchor: &ActiveAnchor, pending: &PendingRestore) -> Self {
        Assignment {
            owner: anchor.owner.clone(),
            tenancy: anchor.tenancy.clone(),
            operation_id: pending.operation_id,
            lease_until: pending.lease_until,
        }
    }

    /// The tombstone's expectation. It names the attempt whatever became of the run: an anchor
    /// stays pending until it is confirmed, also when its run has started and was killed.
    pub fn expectation(&self) -> AnchorExpectation {
        AnchorExpectation::PendingAnchorExpectation(PendingAnchorExpectation {
            kind: pending_anchor_expectation::Kind::Pending,
            owner: self.owner.clone(),
            tenancy: self.tenancy.clone(),
            operation_id: self.operation_id,
        })
    }
}

/// What a kill does next.
#[derive(Clone, Debug, PartialEq)]
pub enum KillStep {
    /// Send the kill to the node that the anchor names. Where that node does not hold the run, the
    /// run is over, and the tombstone expects this anchor.
    End {
        owner: NodeInstanceKey,
        expect: AnchorExpectation,
    },
    /// Fence the target of a pending restore, and act on its answer ([`on_fence`]).
    Fence(Assignment),
    /// Nothing runs: write the tombstone.
    Bury(AnchorExpectation),
    /// No run and no anchor: the node that the sandbox's tag names must refuse a create that is
    /// still on its way.
    CancelCreate,
    /// The tombstone is this kill's own.
    Replay(Box<DeletedAnchor>),
    /// The sandbox ended before this kill.
    Gone,
}

/// What a kill under `operation`, which has `ended` a run already or has not, does with the
/// sandbox's `anchor`.
pub fn on_anchor(
    operation: Uuid,
    ended: Option<&Ended>,
    anchor: Option<&SandboxAnchor>,
) -> KillStep {
    match anchor {
        None if ended.is_some() => KillStep::Bury(absent()),
        None => KillStep::CancelCreate,
        Some(SandboxAnchor::DeletedAnchor(tombstone))
            if tombstone.operation_id == Some(operation) =>
        {
            KillStep::Replay(Box::new(tombstone.clone()))
        }
        Some(SandboxAnchor::DeletedAnchor(_)) => KillStep::Gone,
        Some(SandboxAnchor::ArchivedAnchor(archived)) => KillStep::Bury(archive(archived)),
        Some(SandboxAnchor::ActiveAnchor(anchor)) => match &anchor.pending {
            Some(pending) => KillStep::Fence(Assignment::of(anchor, pending)),
            None => {
                let expect = active(&anchor.owner, &anchor.tenancy);
                let over = ended.is_some_and(|ended| {
                    ended.owner == anchor.owner && ended.tenancy.to_string() == anchor.tenancy
                });
                if over {
                    KillStep::Bury(expect)
                } else {
                    KillStep::End {
                        owner: anchor.owner.clone(),
                        expect,
                    }
                }
            }
        },
    }
}

/// What a fence's answer leaves to do before the tombstone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FenceStep {
    /// The target has, or is starting, a run: kill it there first.
    End,
    /// Nothing runs at the target, and nothing can start.
    Bury,
}

/// What a kill does after its fence's `outcome`.
pub fn on_fence(outcome: NodeRestoreFenceOutcome) -> FenceStep {
    match outcome {
        NodeRestoreFenceOutcome::Running | NodeRestoreFenceOutcome::Restoring => FenceStep::End,
        NodeRestoreFenceOutcome::Failed | NodeRestoreFenceOutcome::Fenced => FenceStep::Bury,
    }
}

/// What a node's word that a run ended there does to the sandbox's anchor.
#[derive(Clone, Debug, PartialEq)]
pub enum EndStep {
    /// Write the tombstone.
    Bury(AnchorExpectation),
    /// A restore is pending, and is settled first.
    Wait,
    /// No anchor names the run, and none will.
    Over,
}

/// What the end of the run `ended`, which a caller's kill asked for or not, does to `anchor`. It
/// repairs what a kill that was cut off left, and ends the anchor of a run that ended on its own.
///
/// An archive of the run stays where nobody killed the sandbox: a paused one has no deadline.
pub fn on_report(ended: &Ended, killed: bool, anchor: Option<&SandboxAnchor>) -> EndStep {
    let tenancy = ended.tenancy.to_string();
    match anchor {
        None if killed && ended.archive_in_flight => EndStep::Bury(absent()),
        Some(SandboxAnchor::ActiveAnchor(anchor)) if anchor.pending.is_some() => EndStep::Wait,
        Some(SandboxAnchor::ActiveAnchor(anchor))
            if anchor.owner == ended.owner && anchor.tenancy == tenancy =>
        {
            EndStep::Bury(active(&anchor.owner, &anchor.tenancy))
        }
        // An archive that a restore was reverted to is of a later attempt than the run.
        Some(SandboxAnchor::ArchivedAnchor(archived))
            if killed
                && archived.source == ended.owner
                && archived.tenancy == tenancy
                && archived.reverted_owner.is_none() =>
        {
            EndStep::Bury(archive(archived))
        }
        Some(_) | None => EndStep::Over,
    }
}

fn archive(anchor: &ArchivedAnchor) -> AnchorExpectation {
    AnchorExpectation::ArchivedAnchorExpectation(ArchivedAnchorExpectation {
        kind: archived_anchor_expectation::Kind::Archived,
        artifact_id: anchor.artifact_id.clone(),
        tenancy: anchor.tenancy.clone(),
    })
}

fn absent() -> AnchorExpectation {
    AnchorExpectation::AbsentAnchorExpectation(AbsentAnchorExpectation {
        kind: absent_anchor_expectation::Kind::Absent,
    })
}

fn active(owner: &NodeInstanceKey, tenancy: &str) -> AnchorExpectation {
    AnchorExpectation::ActiveAnchorExpectation(ActiveAnchorExpectation {
        kind: active_anchor_expectation::Kind::Active,
        owner: owner.clone(),
        tenancy: tenancy.to_owned(),
    })
}

#[cfg(test)]
#[path = "kill.test.rs"]
mod tests;
