//! Peer discovery data: which peers hold an object and which nodes are members, learned from
//! the control plane off the read path. No read waits for discovery: when it fails, admitted
//! origins and unexpired hints stay usable, and members expire within 125 s.
//!
//! | Bound | Value |
//! |---|---|
//! | Digests per inventory list | 1,024 |
//! | Inventory validity | At most 120 s |
//! | Hints per interest | 8 |
//! | Interests per request | 64, of at most 2,048 tracked |
//! | Member, hint and seed expiry | At most 125 s ahead |
//! | Members kept on a node | 4,096 |
//! | A seed | 8 digests and 8 peers, for 120 s; 256 digests held |

use std::collections::{BTreeSet, VecDeque};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use agentrun_identity::ObjectDigest;
use ahash::AHashMap;
use tokio::time::Instant;

use crate::error::{DiscoverySnafu, Result};
use crate::interests::{InterestCounts, Interests};
use crate::metrics::METRICS;
use crate::source::ProviderKey;

pub const MAX_INVENTORY_DIGESTS: usize = 1024;
pub const INVENTORY_VALIDITY: Duration = Duration::from_secs(120);
pub const MAX_HINTS: usize = 8;
pub const MAX_INTERESTS: usize = 64;
pub const MAX_EXPIRY_AHEAD: Duration = Duration::from_secs(125);
pub const MAX_MEMBERS: usize = 4096;
pub const SEED_TTL: Duration = Duration::from_secs(120);
pub const MAX_SEED_DIGESTS: usize = 8;
pub const MAX_SEED_PEERS: usize = 8;
pub const MAX_SEEDED_DIGESTS: usize = 256;
/// The wait after a change before the inventory is stated.
pub const INVENTORY_SETTLE: Duration = Duration::from_millis(200);
/// The least time between two statements.
pub const INVENTORY_SPACING: Duration = Duration::from_secs(2);
/// A statement with no change.
pub const INVENTORY_REFRESH: Duration = Duration::from_secs(30);

/// A peer's endpoint: its range identity (an Ed25519 public key), its node and incarnation, and
/// the addresses it is dialed at.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PeerEndpoint {
    endpoint_id: String,
    node: String,
    instance: String,
    addresses: Vec<SocketAddr>,
}

impl PeerEndpoint {
    /// Parses an endpoint ID (64 lower-case hex digits) and a `<node>/<instance>` key.
    pub fn parse(
        endpoint_id: &str,
        node_instance: &str,
        addresses: Vec<SocketAddr>,
    ) -> Result<Self> {
        let hex_ok = endpoint_id.len() == 64
            && endpoint_id
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        if !hex_ok {
            return DiscoverySnafu {
                reason: format!("endpoint ID {endpoint_id:?} is not 64 lower-case hex digits"),
            }
            .fail();
        }
        let Some((node, instance)) = node_instance.split_once('/') else {
            return DiscoverySnafu {
                reason: format!("{node_instance:?} is not <node>/<instance>"),
            }
            .fail();
        };
        if node.is_empty() || instance.is_empty() || instance.contains('/') {
            return DiscoverySnafu {
                reason: format!("{node_instance:?} is not <node>/<instance>"),
            }
            .fail();
        }
        Ok(PeerEndpoint {
            endpoint_id: endpoint_id.to_owned(),
            node: node.to_owned(),
            instance: instance.to_owned(),
            addresses,
        })
    }

    /// The endpoint ID.
    pub fn endpoint_id(&self) -> &str {
        &self.endpoint_id
    }

    /// The node.
    pub fn node(&self) -> &str {
        &self.node
    }

    /// The addresses it is dialed at.
    pub fn addresses(&self) -> &[SocketAddr] {
        &self.addresses
    }

    /// The provider this endpoint is: endpoint and incarnation.
    pub fn provider(&self) -> ProviderKey {
        ProviderKey {
            endpoint: self.endpoint_id.clone(),
            instance: format!("{}/{}", self.node, self.instance),
        }
    }
}

/// A peer that holds an object, as a hint or a seed names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Holder {
    pub endpoint: PeerEndpoint,
    /// Its stated headroom.
    pub weight: u32,
    /// Until when the hint holds.
    pub expires: Instant,
}

/// The holders a restore is told before it reads: `SeedPeers`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seed {
    /// The manifest's and each chain document's digest.
    pub digests: Vec<ObjectDigest>,
    /// The holders.
    pub holders: Vec<PeerEndpoint>,
}

#[derive(Debug)]
struct HeldSeed {
    digests: Vec<ObjectDigest>,
    holders: Vec<PeerEndpoint>,
    expires: Instant,
}

/// What an interest's digest is the digest of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum InterestKind {
    /// A manifest, whose objects the read asked for.
    #[default]
    Manifest,
    /// A publication root, by its own digest.
    Root,
    /// A canonical chain document, by its own digest.
    Document,
}

/// A digest read without a hint, with the read that noted it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Interest {
    /// The digest holders are found by.
    pub digest: ObjectDigest,
    /// What the digest is of.
    pub kind: InterestKind,
    /// The object the read asked for.
    pub blob: String,
    /// The tenant the read is for, where its broker knows it.
    pub tenant: Option<agentrun_identity::TenantId>,
    /// The artifact the read is for, where its broker knows it: a holder that binds it to
    /// another manifest is not hinted. A document's names none.
    pub artifact: Option<agentrun_identity::ArtifactId>,
}

/// What a remote process knows of other nodes' holdings.
#[derive(Debug, Default)]
pub struct Discovery {
    hints: AHashMap<ObjectDigest, Vec<Holder>>,
    members: AHashMap<String, (PeerEndpoint, Instant)>,
    seeds: VecDeque<HeldSeed>,
    interests: Interests,
}

impl Discovery {
    /// Nothing known.
    pub fn new() -> Self {
        Discovery::default()
    }

    /// Takes the hints answered for `digest`: at most 8, each expiring at most 125 s ahead. An
    /// answer that names no holder leaves the hints there are until they end.
    pub fn apply_hints(&mut self, digest: ObjectDigest, mut holders: Vec<Holder>, now: Instant) {
        holders.truncate(MAX_HINTS);
        for holder in &mut holders {
            holder.expires = holder.expires.min(now + MAX_EXPIRY_AHEAD);
        }
        holders.retain(|h| h.expires > now);
        if let Some(until) = holders.iter().map(|h| h.expires).max() {
            if let Some(waited) = self.interests.answered(&digest, until, now) {
                METRICS.peer_hint_seconds.observe_duration(waited);
            }
            self.hints.insert(digest, holders);
        }
    }

    /// Takes a page of members; past 4,096, the soonest to expire go.
    pub fn apply_members(&mut self, page: Vec<(PeerEndpoint, Instant)>, now: Instant) {
        for (endpoint, expires) in page {
            let expires = expires.min(now + MAX_EXPIRY_AHEAD);
            if expires > now {
                self.members
                    .insert(endpoint.endpoint_id.clone(), (endpoint, expires));
            }
        }
        if self.members.len() > MAX_MEMBERS {
            let mut by_expiry: Vec<(Instant, String)> = self
                .members
                .iter()
                .map(|(id, (_, at))| (*at, id.clone()))
                .collect();
            by_expiry.sort();
            let excess = self.members.len() - MAX_MEMBERS;
            for (_, id) in by_expiry.into_iter().take(excess) {
                self.members.remove(&id);
            }
        }
    }

    /// Whether `endpoint_id` is a member at `now`.
    pub fn is_member(&self, endpoint_id: &str, now: Instant) -> bool {
        self.members
            .get(endpoint_id)
            .is_some_and(|(_, expires)| *expires > now)
    }

    /// The members known at `now`.
    pub fn members(&self, now: Instant) -> usize {
        self.members.values().filter(|(_, at)| *at > now).count()
    }

    /// Takes a seed for 120 s; past 256 seeded digests, the oldest seeds go.
    pub fn seed(&mut self, seed: Seed, now: Instant) -> Result<()> {
        if seed.digests.len() > MAX_SEED_DIGESTS || seed.holders.len() > MAX_SEED_PEERS {
            return DiscoverySnafu {
                reason: format!(
                    "a seed of {} digests and {} peers passes 8 and 8",
                    seed.digests.len(),
                    seed.holders.len()
                ),
            }
            .fail();
        }
        self.seeds.push_back(HeldSeed {
            digests: seed.digests,
            holders: seed.holders,
            expires: now + SEED_TTL,
        });
        while self.seeds.iter().map(|s| s.digests.len()).sum::<usize>() > MAX_SEEDED_DIGESTS {
            self.seeds.pop_front();
        }
        Ok(())
    }

    /// The holders of `digest` at `now`: unexpired hints, then seeded holders, each endpoint once.
    pub fn holders(&self, digest: &ObjectDigest, now: Instant) -> Vec<Holder> {
        self.holders_seeded(digest, now)
            .into_iter()
            .map(|(holder, _)| holder)
            .collect()
    }

    /// [`Discovery::holders`], each marked `true` where only a seed names it.
    pub(crate) fn holders_seeded(
        &self,
        digest: &ObjectDigest,
        now: Instant,
    ) -> Vec<(Holder, bool)> {
        let mut out: Vec<(Holder, bool)> = self
            .hints
            .get(digest)
            .map(|holders| {
                holders
                    .iter()
                    .filter(|h| h.expires > now)
                    .map(|h| (h.clone(), false))
                    .collect()
            })
            .unwrap_or_default();
        for seed in self.seeds.iter().filter(|s| s.expires > now) {
            if !seed.digests.contains(digest) {
                continue;
            }
            for endpoint in &seed.holders {
                if out
                    .iter()
                    .all(|(h, _)| h.endpoint.endpoint_id != endpoint.endpoint_id)
                {
                    out.push((
                        Holder {
                            endpoint: endpoint.clone(),
                            weight: 1,
                            expires: seed.expires,
                        },
                        true,
                    ));
                }
            }
        }
        out
    }

    /// The holders a read of `digest` may ask at `now`, as [`Discovery::holders`]. The read is
    /// noted: with no holder, or none for longer than the time it takes to ask again, as
    /// `interest`, which the cell is asked about.
    pub fn look(
        &mut self,
        digest: &ObjectDigest,
        now: Instant,
        interest: impl FnOnce() -> Interest,
    ) -> Vec<Holder> {
        self.look_seeded(digest, now, interest)
            .into_iter()
            .map(|(holder, _)| holder)
            .collect()
    }

    /// [`Discovery::look`], each holder marked `true` where only a seed names it.
    pub(crate) fn look_seeded(
        &mut self,
        digest: &ObjectDigest,
        now: Instant,
        interest: impl FnOnce() -> Interest,
    ) -> Vec<(Holder, bool)> {
        let holders = self.holders_seeded(digest, now);
        let lasts = now + crate::interests::RENEW_AHEAD;
        if holders.iter().any(|(holder, _)| holder.expires > lasts) {
            self.interests.read_again(digest, now);
        } else {
            self.interests.note(interest(), now);
        }
        holders
    }

    /// The interests of the post that stands at `now`: at most 64.
    pub fn interests(&mut self, now: Instant) -> Vec<Interest> {
        self.interests.post(now)
    }

    /// What the interests count.
    pub fn interest_counts(&self) -> InterestCounts {
        self.interests.counts()
    }

    /// Told once a digest is read that no interest named before.
    pub fn noticed(&self) -> Arc<tokio::sync::Notify> {
        self.interests.noticed()
    }

    /// Drops what expired by `now`.
    pub fn expire(&mut self, now: Instant) {
        self.hints.retain(|_, holders| {
            holders.retain(|h| h.expires > now);
            !holders.is_empty()
        });
        self.members.retain(|_, (_, at)| *at > now);
        self.seeds.retain(|s| s.expires > now);
    }
}

/// The digests a remote process states it holds whole: the manifests and chain documents.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProviderInventory {
    digests: BTreeSet<ObjectDigest>,
}

impl ProviderInventory {
    /// An inventory of `digests`; more than 1,024 are refused.
    pub fn new(digests: impl IntoIterator<Item = ObjectDigest>) -> Result<Self> {
        let digests: BTreeSet<ObjectDigest> = digests.into_iter().collect();
        if digests.len() > MAX_INVENTORY_DIGESTS {
            return DiscoverySnafu {
                reason: format!("{} digests pass the list's 1,024", digests.len()),
            }
            .fail();
        }
        Ok(ProviderInventory { digests })
    }

    /// The digests, in order.
    pub fn digests(&self) -> impl Iterator<Item = &ObjectDigest> {
        self.digests.iter()
    }

    /// The number of digests.
    pub fn len(&self) -> usize {
        self.digests.len()
    }

    /// Whether it states nothing.
    pub fn is_empty(&self) -> bool {
        self.digests.is_empty()
    }
}

/// When the inventory is stated: 200 ms after a change, at most every 2 s, and every 30 s with no
/// change.
#[derive(Clone, Copy, Debug, Default)]
pub struct InventoryClock {
    last_stated: Option<Instant>,
    changed_at: Option<Instant>,
}

impl InventoryClock {
    /// Never stated.
    pub fn new() -> Self {
        InventoryClock::default()
    }

    /// The inventory changed at `now`.
    pub fn changed(&mut self, now: Instant) {
        if self.changed_at.is_none() {
            self.changed_at = Some(now);
        }
    }

    /// When the next statement is due, given `now`.
    pub fn due(&self, now: Instant) -> Instant {
        match (self.last_stated, self.changed_at) {
            (None, Some(changed)) => changed + INVENTORY_SETTLE,
            (None, None) => now,
            (Some(last), Some(changed)) => {
                (changed + INVENTORY_SETTLE).max(last + INVENTORY_SPACING)
            }
            (Some(last), None) => last + INVENTORY_REFRESH,
        }
    }

    /// The inventory was stated at `now`.
    pub fn stated(&mut self, now: Instant) {
        self.last_stated = Some(now);
        self.changed_at = None;
    }
}

#[cfg(test)]
#[path = "discovery.test.rs"]
mod tests;
