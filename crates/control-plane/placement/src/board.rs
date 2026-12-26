//! The fault board: one per replica, shared by its scheduler, takes and artifact planner.
//!
//! 64 cache-padded shards by a hash of the node ID, and an atomic count of entries, so a healthy
//! cell answers every band, gate and trial query with one load. An answer about another
//! incarnation replaces the node's entry; an entry with nothing left is removed; a node that
//! detaches is forgotten; a replica restart starts every node clear.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};

use agentrun_identity::NodeId;
use agentrun_scheduling::{
    Answer, FailureClass, FaultBand, FaultEntry, Gate, NodeKey, RejectionCode, Subject, UnixMs,
};
use crossbeam_utils::CachePadded;
use parking_lot::Mutex;

use crate::metrics::{Evidence, PLACEMENT_METRICS};

/// The number of shards of the board and of the in-flight account.
pub const SHARDS: usize = 64;

/// The shard of a node ID.
pub fn shard_of(node: &NodeId) -> usize {
    let hash = node
        .as_str()
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
        });
    (hash % SHARDS as u64) as usize
}

/// How many nodes the board holds something against.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Marked {
    /// Nodes no create is sent to but a trial.
    pub tripped: i64,
    /// Nodes ranked behind the healthy ones.
    pub degraded: i64,
    /// Subjects held against a node.
    pub subjects: i64,
}

/// What an answer says of its node, for the count.
fn evidence(answer: &Answer<'_>) -> Option<Evidence> {
    match answer {
        Answer::NoAnswer
        | Answer::TakeFault
        | Answer::Rejected {
            code: RejectionCode::NodeFault,
            ..
        }
        | Answer::Failed {
            class: FailureClass::HostFault | FailureClass::Ambiguous,
        } => Some(Evidence::Fault),
        Answer::TakeBusy
        | Answer::Rejected {
            code: RejectionCode::NodeBusy,
            ..
        } => Some(Evidence::Busy),
        Answer::Accepted | Answer::Taken => Some(Evidence::Success),
        Answer::Rejected { .. } | Answer::Failed { .. } => None,
    }
}

/// The trial of a tripped node: the one create or ticket it is given until that is answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trial {
    /// The node.
    pub node: NodeKey,
    /// When it was taken: a node's trials are a second apart, so this tells them apart.
    pub taken_at: UnixMs,
}

type Shard = CachePadded<Mutex<BTreeMap<NodeId, FaultEntry>>>;

/// The fault board.
#[derive(Debug)]
pub struct FaultBoard {
    shards: Vec<Shard>,
    entries: AtomicUsize,
}

impl Default for FaultBoard {
    fn default() -> Self {
        FaultBoard::new()
    }
}

impl FaultBoard {
    /// An empty board: every node clear.
    pub fn new() -> Self {
        FaultBoard {
            shards: (0..SHARDS)
                .map(|_| CachePadded::new(Mutex::new(BTreeMap::new())))
                .collect(),
            entries: AtomicUsize::new(0),
        }
    }

    fn shard(&self, node: &NodeId) -> &Shard {
        &self.shards[shard_of(node)]
    }

    /// How many nodes have an entry.
    pub fn len(&self) -> usize {
        self.entries.load(Ordering::Acquire)
    }

    /// Whether every node is clear.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The gate of `node` and the band it has for a create that carries `carried`: open and clear
    /// with one load in a healthy cell, under one lock in any other.
    pub fn look(
        &self,
        node: &NodeKey,
        carried: &[Subject],
        holdings_revision: u64,
        now: UnixMs,
    ) -> (Gate, FaultBand) {
        let clear = (Gate::Open, FaultBand::CLEAR);
        if self.is_empty() {
            return clear;
        }
        let shard = self.shard(&node.node_id).lock();
        shard
            .get(&node.node_id)
            .filter(|entry| entry.incarnation() == node.incarnation)
            .map_or(clear, |entry| {
                (entry.gate(now), entry.band(carried, holdings_revision, now))
            })
    }

    /// The node's gate.
    pub fn gate(&self, node: &NodeKey, now: UnixMs) -> Gate {
        if self.is_empty() {
            return Gate::Open;
        }
        let shard = self.shard(&node.node_id).lock();
        shard
            .get(&node.node_id)
            .filter(|entry| entry.incarnation() == node.incarnation)
            .map_or(Gate::Open, |entry| entry.gate(now))
    }

    /// Weighs an answer of `node` to a create that carried `carried`.
    pub fn weigh(
        &self,
        node: &NodeKey,
        answer: Answer<'_>,
        carried: &[Subject],
        holdings_revision: u64,
        now: UnixMs,
    ) {
        let says = evidence(&answer);
        if let Some(says) = says {
            PLACEMENT_METRICS.node_evidence_total.with(says).inc();
        }
        let bad = matches!(says, Some(Evidence::Fault | Evidence::Busy));
        if !bad && self.is_empty() {
            return;
        }
        let mut shard = self.shard(&node.node_id).lock();
        if !bad && !shard.contains_key(&node.node_id) {
            // Nothing is held against the node, and this holds nothing against it.
            return;
        }
        let replaced = match shard.get(&node.node_id) {
            Some(entry) => entry.incarnation() != node.incarnation,
            None => {
                self.entries.fetch_add(1, Ordering::AcqRel);
                true
            }
        };
        if replaced {
            shard.insert(node.node_id.clone(), FaultEntry::new(node.incarnation));
        }
        if let Some(entry) = shard.get_mut(&node.node_id) {
            entry.weigh(answer, carried, holdings_revision, now);
            if entry.is_clear(now) {
                shard.remove(&node.node_id);
                self.entries.fetch_sub(1, Ordering::AcqRel);
            }
        }
    }

    /// Takes the node's trial where its gate is a trial.
    pub fn take_trial(&self, node: &NodeKey, now: UnixMs) -> Option<Trial> {
        if self.is_empty() {
            return None;
        }
        let mut shard = self.shard(&node.node_id).lock();
        shard
            .get_mut(&node.node_id)
            .filter(|entry| entry.incarnation() == node.incarnation)
            .is_some_and(|entry| entry.take_trial(now))
            .then(|| Trial {
                node: node.clone(),
                taken_at: now,
            })
    }

    /// Ends `trial` once what it asked is answered; answers whether it was out. The node's next
    /// trial is another one, which this leaves out.
    pub fn end_trial(&self, trial: &Trial, now: UnixMs) -> bool {
        let node = &trial.node;
        if self.is_empty() {
            return false;
        }
        let mut shard = self.shard(&node.node_id).lock();
        let Some(entry) = shard
            .get_mut(&node.node_id)
            .filter(|entry| entry.incarnation() == node.incarnation)
        else {
            return false;
        };
        let was_out = entry.end_trial(trial.taken_at);
        if entry.is_clear(now) {
            shard.remove(&node.node_id);
            self.entries.fetch_sub(1, Ordering::AcqRel);
        }
        was_out
    }

    /// How many nodes the board holds something against; one load in a healthy cell.
    pub fn census(&self, now: UnixMs) -> Marked {
        let mut marked = Marked::default();
        if self.is_empty() {
            return marked;
        }
        for shard in &self.shards {
            for entry in shard.lock().values() {
                marked.tripped += i64::from(entry.node_score().is_tripped_at(now));
                marked.degraded += i64::from(entry.node_score().band_at(now) != FaultBand::CLEAR);
                marked.subjects += entry.subjects().count() as i64;
            }
        }
        marked
    }

    /// Forgets a node that detached.
    pub fn forget(&self, node: &NodeId) {
        let mut shard = self.shard(node).lock();
        if shard.remove(node).is_some() {
            self.entries.fetch_sub(1, Ordering::AcqRel);
        }
    }
}

#[cfg(test)]
#[path = "board.test.rs"]
mod tests;
