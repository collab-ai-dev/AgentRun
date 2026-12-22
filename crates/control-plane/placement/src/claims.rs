//! The in-flight account: this replica's claims on each node's room, for direct creates its
//! report does not show yet.
//!
//! A claim is made before a `TryCreate` is sent. It ends when the node's report reaches the
//! reply's capacity revision, on a refusal, on detach, or after [`CLAIM_TTL_MS`]. 64 shards on
//! cache lines of their own, so a rank reads a node with one lookup under one shard lock.
//!
//! The account also holds the warm stock this replica took and no report shows gone, which only a
//! stock build reads.

use std::collections::BTreeMap;

use agentrun_identity::OperationId;
use agentrun_scheduling::{NodeKey, ResourceVector, UnixMs, WarmKeyText};
use crossbeam_utils::CachePadded;
use parking_lot::{Mutex, MutexGuard};

use crate::board::{SHARDS, shard_of};

/// How long a claim lasts at most.
pub const CLAIM_TTL_MS: u64 = 10_000;

/// How long a stock build counts as stock of its key at the node it was sent to: until the claim
/// ends, for at most this long.
pub const STOCK_PICK_MS: u64 = 5_000;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Claim {
    request: ResourceVector,
    /// The capacity revision the reply named; the claim ends when a report reaches it.
    until_revision: Option<u64>,
    expires: UnixMs,
    /// The key of a stock build, and until when it counts in the stock spread.
    stock: Option<(WarmKeyText, UnixMs)>,
}

/// One sandbox this replica took of a node's idle stock, which no report of the node shows yet.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Taken {
    key: WarmKeyText,
    /// The node's state the view held when the take was answered: a later one shows the take.
    state_seq: u64,
    expires: UnixMs,
}

type Shard = CachePadded<Mutex<BTreeMap<NodeKey, BTreeMap<OperationId, Claim>>>>;

/// The in-flight account.
#[derive(Debug)]
pub struct InFlightClaims {
    shards: Vec<Shard>,
    taken: Mutex<BTreeMap<NodeKey, Vec<Taken>>>,
    /// Held while a build of stock chooses its node and claims it.
    picks: Mutex<()>,
}

impl Default for InFlightClaims {
    fn default() -> Self {
        InFlightClaims::new()
    }
}

impl InFlightClaims {
    /// An empty account.
    pub fn new() -> Self {
        InFlightClaims {
            shards: (0..SHARDS)
                .map(|_| CachePadded::new(Mutex::new(BTreeMap::new())))
                .collect(),
            taken: Mutex::new(BTreeMap::new()),
            picks: Mutex::new(()),
        }
    }

    /// Has this build of stock choose alone: two that chose at once would each count the stock of
    /// a node without the other.
    pub fn picks(&self) -> MutexGuard<'_, ()> {
        self.picks.lock()
    }

    fn shard(&self, node: &NodeKey) -> &Shard {
        &self.shards[shard_of(&node.node_id)]
    }

    /// Claims `request` at `node` for `operation`: a build of `stock`'s key where it names one.
    pub fn claim(
        &self,
        node: &NodeKey,
        operation: OperationId,
        request: ResourceVector,
        stock: Option<WarmKeyText>,
        now: UnixMs,
    ) {
        self.shard(node)
            .lock()
            .entry(node.clone())
            .or_default()
            .insert(
                operation,
                Claim {
                    request,
                    until_revision: None,
                    expires: now.plus(CLAIM_TTL_MS),
                    stock: stock.map(|key| (key, now.plus(STOCK_PICK_MS))),
                },
            );
    }

    /// Records the capacity revision a reply named: the claim ends when a report reaches it.
    pub fn until_revision(&self, node: &NodeKey, operation: OperationId, revision: u64) {
        if let Some(claim) = self
            .shard(node)
            .lock()
            .get_mut(node)
            .and_then(|claims| claims.get_mut(&operation))
        {
            claim.until_revision = Some(revision);
        }
    }

    /// Ends a claim: the node refused.
    pub fn release(&self, node: &NodeKey, operation: OperationId) {
        let mut shard = self.shard(node).lock();
        if let Some(claims) = shard.get_mut(node) {
            claims.remove(&operation);
            if claims.is_empty() {
                shard.remove(node);
            }
        }
    }

    /// Ends the claims at `node` that a report at `capacity_revision` reached, and those
    /// expired at `now`.
    pub fn settle(&self, node: &NodeKey, capacity_revision: u64, now: UnixMs) {
        let mut shard = self.shard(node).lock();
        if let Some(claims) = shard.get_mut(node) {
            claims.retain(|_, claim| {
                now < claim.expires
                    && claim
                        .until_revision
                        .is_none_or(|revision| capacity_revision < revision)
            });
            if claims.is_empty() {
                shard.remove(node);
            }
        }
    }

    /// Ends every claim that expired: one whose call never told its end.
    pub fn sweep(&self, now: UnixMs) {
        for shard in &self.shards {
            shard.lock().retain(|_, claims| {
                claims.retain(|_, claim| now < claim.expires);
                !claims.is_empty()
            });
        }
        self.taken.lock().retain(|_, of| {
            of.retain(|take| now < take.expires);
            !of.is_empty()
        });
    }

    /// Ends every claim at a node that detached.
    pub fn forget(&self, node: &NodeKey) {
        self.shard(node).lock().remove(node);
        self.taken.lock().remove(node);
    }

    /// Counts a sandbox this replica took of `node`'s idle stock of `key`, where the view holds
    /// the node's state `state_seq`: until a later state arrives, for at most [`STOCK_PICK_MS`].
    pub fn take(&self, node: &NodeKey, key: WarmKeyText, state_seq: u64, now: UnixMs) {
        let mut taken = self.taken.lock();
        let of = taken.entry(node.clone()).or_default();
        of.retain(|take| now < take.expires);
        of.push(Taken {
            key,
            state_seq,
            expires: now.plus(STOCK_PICK_MS),
        });
    }

    /// Ends the takes of `node`'s stock that its state `state_seq` shows.
    pub fn settle_takes(&self, node: &NodeKey, state_seq: u64) {
        let mut taken = self.taken.lock();
        if let Some(of) = taken.get_mut(node) {
            of.retain(|take| state_seq <= take.state_seq);
            if of.is_empty() {
                taken.remove(node);
            }
        }
    }

    /// The idle stock of `key` this replica took of `node` that no report of the node shows yet: a
    /// take's replacement, placed at once, finds the node the take left short.
    pub fn stock_taken(&self, node: &NodeKey, key: &WarmKeyText, now: UnixMs) -> u64 {
        self.taken.lock().get(node).map_or(0, |of| {
            of.iter()
                .filter(|take| take.key == *key && now < take.expires)
                .count() as u64
        })
    }

    /// The sum of the live claims at `node`.
    pub fn sum(&self, node: &NodeKey, now: UnixMs) -> ResourceVector {
        let shard = self.shard(node).lock();
        let Some(claims) = shard.get(node) else {
            return ResourceVector::new();
        };
        claims
            .values()
            .filter(|claim| now < claim.expires)
            .fold(ResourceVector::new(), |sum, claim| {
                sum.checked_add(&claim.request).unwrap_or(sum)
            })
    }

    /// The builds of stock under `key` this replica sent `node` that no report of the node shows
    /// yet: creates of one key dispatched in one round each see the picks before them.
    pub fn stock_sent(&self, node: &NodeKey, key: &WarmKeyText, now: UnixMs) -> u64 {
        self.shard(node).lock().get(node).map_or(0, |claims| {
            claims
                .values()
                .filter(|claim| {
                    claim
                        .stock
                        .as_ref()
                        .is_some_and(|(held, until)| held == key && now < *until)
                })
                .count() as u64
        })
    }

    /// How many live claims `node` has.
    pub fn count(&self, node: &NodeKey, now: UnixMs) -> usize {
        self.shard(node).lock().get(node).map_or(0, |claims| {
            claims.values().filter(|claim| now < claim.expires).count()
        })
    }
}

#[cfg(test)]
#[path = "claims.test.rs"]
mod tests;
