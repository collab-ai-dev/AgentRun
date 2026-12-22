//! The in-flight account: this replica's claims on each node's room, for direct creates its
//! report does not show yet.
//!
//! A claim is made before a `TryCreate` is sent. It ends when the node's report reaches the
//! reply's capacity revision, on a refusal, on detach, or after [`CLAIM_TTL_MS`]. It is of one
//! attempt: an operation sent to a second node while the first may still have it counts at both,
//! and the end of one leaves the other.
//!
//! Every node a create looks at is asked for the sum of its claims, so the sum is kept: a change
//! puts another in its place and never touches the one a reader has, and a replica with nothing
//! on its way answers with one load. 64 shards on cache lines of their own keep the writers apart.
//!
//! The account also holds the warm stock this replica took and no report shows gone, which only a
//! stock build reads.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use agentrun_identity::OperationId;
use agentrun_scheduling::{NodeKey, ResourceVector, StockKey, UnixMs};
use ahash::AHashMap;
use crossbeam_utils::CachePadded;
use parking_lot::{Mutex, MutexGuard};

use crate::board::{SHARDS, shard_of};

/// How long a claim lasts at most.
pub const CLAIM_TTL_MS: u64 = 10_000;

/// How long a stock build counts as stock of its key at the node it was sent to: until the claim
/// ends, for at most this long.
pub const STOCK_PICK_MS: u64 = 5_000;

/// The most claims the account holds: creates past them go out uncounted, so a flood costs each
/// create no more than any other time.
pub const MAX_CLAIMS: usize = 65_536;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Claim {
    operation: OperationId,
    request: Arc<ResourceVector>,
    /// The capacity revision the reply named; the claim ends when a report reaches it.
    until_revision: Option<u64>,
    expires: UnixMs,
    /// The key of a stock build, and until when it counts in the stock spread.
    stock: Option<(StockKey, UnixMs)>,
}

/// The claims at one node.
#[derive(Clone, Debug, Default)]
struct AtNode {
    claims: Vec<Claim>,
    /// What they ask together: of one claim, its own request. A request that does not fit in the
    /// sum is held and not in it.
    sum: Arc<ResourceVector>,
}

impl AtNode {
    fn add(&mut self, claim: Claim) {
        if self.claims.is_empty() {
            self.sum = Arc::clone(&claim.request);
        } else if let Ok(sum) = self.sum.checked_add(&claim.request) {
            self.sum = Arc::new(sum);
        }
        self.claims.push(claim);
    }

    /// Keeps the claims `stays` tells; answers how many ended.
    fn retain(&mut self, stays: impl FnMut(&Claim) -> bool) -> usize {
        let before = self.claims.len();
        self.claims.retain(stays);
        let ended = before - self.claims.len();
        if ended > 0 {
            self.sum = sum_of(&self.claims);
        }
        ended
    }
}

fn sum_of(claims: &[Claim]) -> Arc<ResourceVector> {
    let mut claims = claims.iter();
    let Some(first) = claims.next() else {
        return Arc::default();
    };
    claims.fold(Arc::clone(&first.request), |sum, claim| {
        sum.checked_add(&claim.request).map_or(sum, Arc::new)
    })
}

/// One sandbox this replica took of a node's idle stock, which no report of the node shows yet.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Taken {
    key: StockKey,
    /// The node's state the view held when the take was answered: a later one shows the take.
    state_seq: u64,
    expires: UnixMs,
}

type Shard = CachePadded<Mutex<AHashMap<NodeKey, AtNode>>>;

/// The in-flight account.
#[derive(Debug)]
pub struct InFlightClaims {
    shards: Vec<Shard>,
    /// How many claims all shards hold.
    claims: AtomicUsize,
    taken: Mutex<AHashMap<NodeKey, Vec<Taken>>>,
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
                .map(|_| CachePadded::new(Mutex::new(AHashMap::new())))
                .collect(),
            claims: AtomicUsize::new(0),
            taken: Mutex::new(AHashMap::new()),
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

    /// Whether no create is on its way.
    pub fn is_empty(&self) -> bool {
        self.claims.load(Ordering::Acquire) == 0
    }

    /// Claims `request` at `node` for `operation`: a build of `stock`'s key where it names one.
    pub fn claim(
        &self,
        node: &NodeKey,
        operation: OperationId,
        request: Arc<ResourceVector>,
        stock: Option<StockKey>,
        now: UnixMs,
    ) {
        if self.claims.load(Ordering::Acquire) >= MAX_CLAIMS {
            return;
        }
        let claim = Claim {
            operation,
            request,
            until_revision: None,
            expires: now.plus(CLAIM_TTL_MS),
            stock: stock.map(|key| (key, now.plus(STOCK_PICK_MS))),
        };
        let mut shard = self.shard(node).lock();
        let at = shard.entry(node.clone()).or_default();
        let replaced = at.retain(|held| held.operation != operation);
        at.add(claim);
        self.claims.fetch_add(1, Ordering::AcqRel);
        self.claims.fetch_sub(replaced, Ordering::AcqRel);
    }

    /// Records the capacity revision a reply named: the claim ends when a report reaches it.
    pub fn until_revision(&self, node: &NodeKey, operation: OperationId, revision: u64) {
        let mut shard = self.shard(node).lock();
        let claim = shard.get_mut(node).and_then(|at| {
            at.claims
                .iter_mut()
                .find(|claim| claim.operation == operation)
        });
        if let Some(claim) = claim {
            claim.until_revision = Some(revision);
        }
    }

    /// Ends the claims at `node` that `stays` does not tell to keep.
    fn retain(&self, node: &NodeKey, stays: impl FnMut(&Claim) -> bool) {
        if self.is_empty() {
            return;
        }
        let mut shard = self.shard(node).lock();
        let Some(at) = shard.get_mut(node) else {
            return;
        };
        let ended = at.retain(stays);
        if at.claims.is_empty() {
            shard.remove(node);
        }
        self.claims.fetch_sub(ended, Ordering::AcqRel);
    }

    /// Ends a claim: the node refused.
    pub fn release(&self, node: &NodeKey, operation: OperationId) {
        self.retain(node, |claim| claim.operation != operation);
    }

    /// Ends the claims at `node` that a report at `capacity_revision` reached, and those
    /// expired at `now`.
    pub fn settle(&self, node: &NodeKey, capacity_revision: u64, now: UnixMs) {
        self.retain(node, |claim| {
            now < claim.expires
                && claim
                    .until_revision
                    .is_none_or(|revision| capacity_revision < revision)
        });
    }

    /// Ends every claim that expired: one whose call never told its end. A claim counts until
    /// then.
    pub fn sweep(&self, now: UnixMs) {
        for shard in &self.shards {
            if self.is_empty() {
                break;
            }
            let mut ended = 0;
            shard.lock().retain(|_, at| {
                ended += at.retain(|claim| now < claim.expires);
                !at.claims.is_empty()
            });
            self.claims.fetch_sub(ended, Ordering::AcqRel);
        }
        self.taken.lock().retain(|_, of| {
            of.retain(|take| now < take.expires);
            !of.is_empty()
        });
    }

    /// Ends every claim at a node that detached.
    pub fn forget(&self, node: &NodeKey) {
        self.retain(node, |_| false);
        self.taken.lock().remove(node);
    }

    /// Counts a sandbox this replica took of `node`'s idle stock of `key`, where the view holds
    /// the node's state `state_seq`: until a later state arrives, for at most [`STOCK_PICK_MS`].
    pub fn take(&self, node: &NodeKey, key: StockKey, state_seq: u64, now: UnixMs) {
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
    pub fn stock_taken(&self, node: &NodeKey, key: &StockKey, now: UnixMs) -> u64 {
        self.taken.lock().get(node).map_or(0, |of| {
            of.iter()
                .filter(|take| take.key == *key && now < take.expires)
                .count() as u64
        })
    }

    /// The sum of the claims at `node`; none where nothing is on its way there.
    pub fn held(&self, node: &NodeKey) -> Option<Arc<ResourceVector>> {
        if self.is_empty() {
            return None;
        }
        let shard = self.shard(node).lock();
        shard.get(node).map(|at| Arc::clone(&at.sum))
    }

    /// The builds of stock under `key` this replica sent `node` that no report of the node shows
    /// yet: creates of one key dispatched in one round each see the picks before them.
    pub fn stock_sent(&self, node: &NodeKey, key: &StockKey, now: UnixMs) -> u64 {
        if self.is_empty() {
            return 0;
        }
        self.shard(node).lock().get(node).map_or(0, |at| {
            at.claims
                .iter()
                .filter_map(|claim| claim.stock.as_ref())
                .filter(|(held, until)| held == key && now < *until)
                .count() as u64
        })
    }

    /// How many claims `node` has.
    pub fn count(&self, node: &NodeKey) -> usize {
        self.shard(node)
            .lock()
            .get(node)
            .map_or(0, |at| at.claims.len())
    }
}

#[cfg(test)]
#[path = "claims.test.rs"]
mod tests;
