//! Candidates: a node's standing for one create, the key it ranks by, and why a create ends
//! unplaced.

use std::cmp::Ordering;
use std::fmt;

use agentrun_identity::{NodeId, OperationId};

use crate::fault::FaultBand;
use crate::node::PressureLevel;
use crate::refusal::RejectionCode;
use crate::value::NodeKey;

/// How many nodes the sample walks to that can host the create now before it stops.
pub const SAMPLE_IMMEDIATE: usize = 4;

/// A node list of at most this many nodes is ranked whole.
pub const RANK_WHOLE_LIST_AT_MOST: usize = 16;

/// How many of each set (feasible, immediate) the selector keeps.
pub const SELECTOR_KEEP: usize = 8;

/// A node's standing for one create.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Standing {
    /// Not statically feasible: the node can never take this create.
    Infeasible,
    /// Feasible; the operation already tried it: it counts as feasible and is no candidate.
    Tried,
    /// Feasible; the node is tripped and its trial is out: it counts as feasible and is no
    /// candidate.
    Shut,
    /// Feasible, and a candidate for a wait ticket.
    Feasible,
    /// Feasible, and its free room less this replica's claims in flight holds the request now:
    /// a candidate for a direct attempt.
    Immediate,
}

impl Standing {
    /// Whether the node counts as feasible.
    pub const fn is_feasible(self) -> bool {
        !matches!(self, Standing::Infeasible)
    }

    /// Whether the node is a candidate.
    pub const fn is_candidate(self) -> bool {
        matches!(self, Standing::Feasible | Standing::Immediate)
    }
}

/// How near a node is to the template a create starts from; nearer ranks better.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TemplateDistance {
    /// The template is realized on the node.
    Realized,
    /// The node holds the template complete.
    Complete,
    /// The template is registered on the node.
    Registered,
    /// The node does not hold it.
    NotHeld,
}

/// How near a node is to the memory a create restores; nearer ranks better.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MemoryDistance {
    /// The node has the image mapped.
    Mapped,
    /// The node holds the image decoded.
    Decoded,
    /// The node holds neither.
    None,
}

/// What a node's rank for one create says before the node's name does: compared field by field in
/// this order; less is better. Pressure, traffic and the fault band rank and never exclude, so a
/// cell whose every node is pressed or failing still places.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Score {
    /// The node's network is degraded.
    pub traffic_degraded: bool,
    /// The worst band of the node's own score and each subject the create carries.
    pub fault_band: FaultBand,
    /// The node's host pressure.
    pub pressure: PressureLevel,
    /// A stock build: the node is at its warm ceiling.
    pub at_warm_ceiling: bool,
    /// A stock build: stock of the key held or sent to the node.
    pub stock_of_key: u32,
    /// Distance to the template.
    pub template: TemplateDistance,
    /// Distance to the memory.
    pub memory: MemoryDistance,
    /// The fill rank the policy gives the node's use after placement; a node without room now
    /// ranks last.
    pub fill: u32,
    /// The quarters that the node's stocks for its next starts lack.
    pub stocks_lacking: u32,
}

/// A node's rank for one create: its score, then the names.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RankKey {
    /// Its score.
    pub score: Score,
    /// A stable tie-break of the operation and the node ([`stable_tie`]).
    pub tie: u64,
    /// The node, the last tie-break.
    pub node: NodeKey,
}

impl RankKey {
    /// How this rank compares with the one of these parts.
    pub(crate) fn order(&self, score: &Score, tie: u64, node: &NodeKey) -> Ordering {
        self.score
            .cmp(score)
            .then_with(|| self.tie.cmp(&tie))
            .then_with(|| self.node.cmp(node))
    }
}

/// A node considered for one create: its standing and its rank.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Candidate {
    /// The node's standing.
    pub standing: Standing,
    /// The node's rank.
    pub rank: RankKey,
}

impl Candidate {
    /// The node.
    pub fn node(&self) -> &NodeKey {
        &self.rank.node
    }
}

/// Where an FNV-1a hash starts.
pub(crate) const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;

/// FNV-1a over `bytes`, going on from `hash`.
pub(crate) fn fnv1a(hash: u64, bytes: &[u8]) -> u64 {
    bytes.iter().fold(hash, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

/// The finalizer of SplitMix64: each bit of the input moves every bit of the output.
pub(crate) const fn mix64(mut hash: u64) -> u64 {
    hash ^= hash >> 30;
    hash = hash.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    hash ^= hash >> 27;
    hash = hash.wrapping_mul(0x94d0_49bb_1331_11eb);
    hash ^ (hash >> 31)
}

/// The stable tie-break of an operation and a node: FNV-1a over the operation's bytes and the
/// node ID's bytes, then a 64-bit mixer. Every rank of the same pair gives the same value.
pub fn stable_tie(operation: &OperationId, node: &NodeId) -> u64 {
    let started = fnv1a(FNV_OFFSET, operation.as_bytes());
    mix64(fnv1a(started, node.as_str().as_bytes()))
}

/// Why a create whose every feasible node was tried ends unplaced, in the order the reasons are
/// chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Unplaced {
    /// An attempt may be unanswered.
    OutcomeAmbiguous,
    /// An admitted attempt failed, or every refusal was a fault.
    HostFaults,
    /// The refusals say the snapshot is not ready.
    SnapshotNotReady,
    /// The refusals say the node failed internally.
    Internal,
    /// No node had room.
    NoCapacity,
}

/// What the attempts of a create whose every feasible node was tried showed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct AttemptSummary {
    /// An attempt may be unanswered.
    pub unanswered: bool,
    /// An admitted attempt failed.
    pub admitted_failed: bool,
    /// A node failed to read its own store.
    pub store_failed: bool,
    /// What its refusals say together: the one that weighs most.
    pub refused: Option<RefusalWeight>,
}

/// What a refusal says of the create it refused, lightest first. Of the refusals a create met the
/// heaviest names its end: one node that was only full may take the create a second later, whatever
/// the others said.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RefusalWeight {
    /// The disk version the create starts a disk from is not on the node: it says nothing of the
    /// node, which takes every other create.
    VersionGone,
    /// The node read the request as another sender's or another request's: this replica's defect,
    /// not the caller's and no want of room.
    SenderDefect,
    /// The snapshot it restores is not ready there.
    SnapshotNotReady,
    /// The node failed before it took the create.
    Fault,
    /// The node does not take it now, or never will: no room, too busy, draining, unfit.
    Ordinary,
}

impl RefusalWeight {
    /// What a refusal of `code` says. Only a fault is a fault: a node that is busy, with every
    /// placement worker and queue place taken, refuses for want of room.
    pub const fn of(code: RejectionCode) -> Self {
        match code {
            RejectionCode::DuplicateConflict | RejectionCode::SenderMismatch => {
                RefusalWeight::SenderDefect
            }
            RejectionCode::SnapshotNotReady => RefusalWeight::SnapshotNotReady,
            RejectionCode::NodeFault => RefusalWeight::Fault,
            RejectionCode::DiskVersionNotFound => RefusalWeight::VersionGone,
            _ => RefusalWeight::Ordinary,
        }
    }
}

impl Unplaced {
    /// The reason a create ends unplaced after `summary`.
    pub const fn of(summary: AttemptSummary) -> Self {
        if summary.unanswered {
            return Unplaced::OutcomeAmbiguous;
        }
        if summary.admitted_failed {
            return Unplaced::HostFaults;
        }
        match summary.refused {
            Some(RefusalWeight::Fault) => Unplaced::HostFaults,
            Some(RefusalWeight::SnapshotNotReady) => Unplaced::SnapshotNotReady,
            _ if summary.store_failed => Unplaced::Internal,
            Some(RefusalWeight::SenderDefect) => Unplaced::Internal,
            Some(RefusalWeight::Ordinary | RefusalWeight::VersionGone) | None => {
                Unplaced::NoCapacity
            }
        }
    }

    /// The reason's text.
    pub const fn as_str(self) -> &'static str {
        match self {
            Unplaced::OutcomeAmbiguous => "outcome_ambiguous",
            Unplaced::HostFaults => "host_faults",
            Unplaced::SnapshotNotReady => "snapshot_not_ready",
            Unplaced::Internal => "internal",
            Unplaced::NoCapacity => "no_capacity",
        }
    }
}

impl fmt::Display for Unplaced {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
#[path = "candidate.test.rs"]
mod tests;
