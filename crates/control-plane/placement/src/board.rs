//! The fault board: one per replica, shared by its scheduler, takes and artifact planner.
//!
//! 64 cache-padded shards by a hash of the node ID, and an atomic count of entries, so a healthy
//! cell answers every band, gate and trial query with one load. An answer about another
//! incarnation replaces the node's entry; an entry with nothing left is removed; a node that
//! detaches is forgotten; a replica restart starts every node clear.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};

use agentrun_identity::NodeId;
use agentrun_scheduling::{Answer, FaultBand, FaultEntry, Gate, NodeKey, Subject, UnixMs};
use crossbeam_utils::CachePadded;
use parking_lot::Mutex;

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

    /// A create's band at `node`: clear with one load in a healthy cell.
    pub fn band(
        &self,
        node: &NodeKey,
        carried: &[Subject],
        holdings_revision: u64,
        now: UnixMs,
    ) -> FaultBand {
        if self.is_empty() {
            return FaultBand::CLEAR;
        }
        let shard = self.shard(&node.node_id).lock();
        shard
            .get(&node.node_id)
            .filter(|entry| entry.incarnation() == node.incarnation)
            .map_or(FaultBand::CLEAR, |entry| {
                entry.band(carried, holdings_revision, now)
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
        let mut shard = self.shard(&node.node_id).lock();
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

    /// Takes the node's trial where its gate is a trial; answers whether it was taken.
    pub fn take_trial(&self, node: &NodeKey, now: UnixMs) -> bool {
        if self.is_empty() {
            return false;
        }
        let mut shard = self.shard(&node.node_id).lock();
        shard
            .get_mut(&node.node_id)
            .filter(|entry| entry.incarnation() == node.incarnation)
            .is_some_and(|entry| entry.take_trial(now))
    }

    /// Ends the node's trial once its create's answer is weighed; answers whether one was out.
    pub fn end_trial(&self, node: &NodeKey, now: UnixMs) -> bool {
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
        let was_out = entry.trial_out();
        entry.end_trial();
        if entry.is_clear(now) {
            shard.remove(&node.node_id);
            self.entries.fetch_sub(1, Ordering::AcqRel);
        }
        was_out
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
