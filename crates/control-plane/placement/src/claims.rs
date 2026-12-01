//! The in-flight account: this replica's claims on each node's room, for direct creates its
//! report does not show yet.
//!
//! A claim is made before a `TryCreate` is sent. It ends when the node's report reaches the
//! reply's capacity revision, on a refusal, on detach, or after [`CLAIM_TTL_MS`]. 64 shards on
//! cache lines of their own, so a rank reads a node with one lookup under one shard lock.

use std::collections::BTreeMap;

use agentrun_identity::OperationId;
use agentrun_scheduling::{NodeKey, ResourceVector, UnixMs};
use crossbeam_utils::CachePadded;
use parking_lot::Mutex;

use crate::board::{SHARDS, shard_of};

/// How long a claim lasts at most.
pub const CLAIM_TTL_MS: u64 = 10_000;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Claim {
    request: ResourceVector,
    /// The capacity revision the reply named; the claim ends when a report reaches it.
    until_revision: Option<u64>,
    expires: UnixMs,
}

type Shard = CachePadded<Mutex<BTreeMap<NodeKey, BTreeMap<OperationId, Claim>>>>;

/// The in-flight account.
#[derive(Debug)]
pub struct InFlightClaims {
    shards: Vec<Shard>,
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
        }
    }

    fn shard(&self, node: &NodeKey) -> &Shard {
        &self.shards[shard_of(&node.node_id)]
    }

    /// Claims `request` at `node` for `operation`.
    pub fn claim(
        &self,
        node: &NodeKey,
        operation: OperationId,
        request: ResourceVector,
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

    /// Ends every claim at a node that detached.
    pub fn forget(&self, node: &NodeKey) {
        self.shard(node).lock().remove(node);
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
