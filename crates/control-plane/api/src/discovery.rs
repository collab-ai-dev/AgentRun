//! Peer discovery: the cell's range members, and for each digest a node reads without a hint, the
//! peers that hold it.
//!
//! The index turns each node's provider inventory around: from a digest to the nodes that state it.
//! A node's own fact stream feeds it, so a statement costs what it changed and a question costs
//! what it asks, whatever the size of the cell. It has its own lock, which nothing else takes.
//!
//! A provider is hinted for an interest when its statement is still valid, it does not drain, it
//! admitted reads and had buffer room when sampled, it is not the caller, and it is an admitted
//! node with a peer endpoint. A plain interest is matched in the manifests, a publication root's
//! in the roots, a canonical blob document's in the documents. At most 8 are answered per
//! interest, rotated across the providers that qualify so equal providers share the readers; each
//! hint expires with its statement, at most 125 s ahead.

use std::cmp::Ordering;
use std::sync::{Arc, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};

use agentrun_fact_wire::node::v1::RangeProviderInventory;
use agentrun_identity::NodeId;
use agentrun_internal_api::models as internal;
use ahash::AHashMap;
use sha2::{Digest as _, Sha256};

use crate::nodes::NodeEntry;

/// The most hints one interest is answered.
pub const MAX_HINTS: usize = 8;

/// The furthest ahead a hint expires.
pub const MAX_HINT_AHEAD_SECS: i64 = 125;

/// How long a statement is valid at most, whatever it says.
const VALID_SECS_MAX: u32 = 120;

/// How far ahead of this replica's clock a statement may be sampled: a node whose clock runs ahead
/// of it by more would be hinted long after it went.
const SAMPLED_AHEAD_MAX_MS: i64 = 5_000;

type Digest = [u8; 32];

/// What a digest names; each kind has its own list in a statement.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Kind {
    Manifest,
    Root,
    Document,
}

const KINDS: [Kind; 3] = [Kind::Manifest, Kind::Root, Kind::Document];

/// What one node states that it holds, each list in order.
type Lists = [Arc<[Digest]>; 3];

/// One node's last statement.
#[derive(Debug)]
struct Provider {
    /// The table's entry of the incarnation that stated it.
    entry: Arc<NodeEntry>,
    lists: Lists,
    /// The manifest each root it holds binds its artifact to, by artifact.
    bindings: AHashMap<String, Digest>,
    read_permits: u32,
    buffer_bytes: u64,
    draining: bool,
    generation: u64,
    sequence: u64,
    valid_until_ms: i64,
}

impl Provider {
    fn serves(&self, caller: &NodeId, now_ms: i64) -> bool {
        self.entry.node_id != *caller
            && self.entry.peer.is_some()
            && !self.draining
            && self.read_permits > 0
            && self.buffer_bytes > 0
            && self.valid_until_ms > now_ms
    }

    /// Whether its root binds `artifact` to another manifest than `digest`: it holds another
    /// publication of it.
    fn bound_elsewhere(&self, artifact: &str, digest: &Digest) -> bool {
        self.bindings
            .get(artifact)
            .is_some_and(|bound| bound != digest)
    }

    fn hint(&self, now_ms: i64) -> Option<internal::RangeProviderHint> {
        let peer = self.entry.peer.as_ref()?;
        let expires_ms = self
            .valid_until_ms
            .min(now_ms.saturating_add(MAX_HINT_AHEAD_SECS * 1000));
        Some(internal::RangeProviderHint {
            identity: internal::ArtifactProviderIdentity {
                node_instance_key: instance_key(&self.entry),
                endpoint_id: peer.endpoint_id.clone(),
            },
            direct_addresses: peer.direct_addresses.clone(),
            generation: self.generation.max(1).to_string(),
            sequence: self.sequence.max(1).to_string(),
            available_read_permits: u64::from(self.read_permits),
            available_buffer_bytes: self.buffer_bytes,
            expires_at_unix_seconds: u64::try_from(expires_ms / 1000).unwrap_or(0),
        })
    }
}

#[derive(Debug, Default)]
struct Index {
    /// A posting names a provider by its place here; a freed place is used again.
    providers: Vec<Option<Provider>>,
    free: Vec<u32>,
    by_node: AHashMap<NodeId, u32>,
    postings: AHashMap<(Kind, Digest), Vec<u32>>,
}

impl Index {
    fn at(&self, place: u32) -> Option<&Provider> {
        self.providers.get(place as usize)?.as_ref()
    }

    fn post(&mut self, place: u32, change: &Change) {
        for (kind, digest) in &change.left {
            let Some(holders) = self.postings.get_mut(&(*kind, *digest)) else {
                continue;
            };
            holders.retain(|holder| *holder != place);
            if holders.is_empty() {
                self.postings.remove(&(*kind, *digest));
            }
        }
        for (kind, digest) in &change.came {
            self.postings
                .entry((*kind, *digest))
                .or_default()
                .push(place);
        }
    }

    fn remove(&mut self, node: &NodeId) {
        let Some(place) = self.by_node.remove(node) else {
            return;
        };
        let Some(provider) = self
            .providers
            .get_mut(place as usize)
            .and_then(Option::take)
        else {
            return;
        };
        self.post(place, &Change::between(&provider.lists, &Lists::default()));
        self.free.push(place);
    }
}

/// The digests one statement gained and lost against the one before it.
#[derive(Debug, Default, PartialEq, Eq)]
struct Change {
    came: Vec<(Kind, Digest)>,
    left: Vec<(Kind, Digest)>,
}

impl Change {
    fn between(before: &Lists, after: &Lists) -> Self {
        let mut change = Change::default();
        for ((kind, before), after) in KINDS.into_iter().zip(before).zip(after) {
            let (mut old, mut new) = (before.iter().peekable(), after.iter().peekable());
            loop {
                let order = match (old.peek(), new.peek()) {
                    (None, None) => break,
                    (Some(_), None) => Ordering::Less,
                    (None, Some(_)) => Ordering::Greater,
                    (Some(old), Some(new)) => old.cmp(new),
                };
                if order.is_le() {
                    let digest = old.next();
                    if order.is_lt() {
                        change.left.extend(digest.map(|digest| (kind, *digest)));
                    }
                }
                if order.is_ge() {
                    let digest = new.next();
                    if order.is_gt() {
                        change.came.extend(digest.map(|digest| (kind, *digest)));
                    }
                }
            }
        }
        change
    }
}

/// The digests of `list` in order; one of another length is left out.
fn digests(list: &[Vec<u8>]) -> Arc<[Digest]> {
    let mut digests: Vec<Digest> = list
        .iter()
        .filter_map(|digest| Digest::try_from(digest.as_slice()).ok())
        .collect();
    digests.sort_unstable();
    digests.dedup();
    digests.into()
}

/// Which nodes hold which digests, as the replica's fact streams last heard it.
#[derive(Debug, Default)]
pub struct ProviderIndex {
    index: RwLock<Index>,
}

impl ProviderIndex {
    fn read(&self) -> RwLockReadGuard<'_, Index> {
        self.index.read().unwrap_or_else(PoisonError::into_inner)
    }

    fn write(&self) -> RwLockWriteGuard<'_, Index> {
        self.index.write().unwrap_or_else(PoisonError::into_inner)
    }

    /// Takes the statement of the node `entry`, heard at `now_ms` on its own stream; none, and one
    /// sampled in the future, withdraws the last. Answers how many postings it wrote.
    pub fn update(
        &self,
        entry: &Arc<NodeEntry>,
        stated: Option<&RangeProviderInventory>,
        now_ms: i64,
    ) -> usize {
        let stated = stated.filter(|inventory| {
            let ahead = inventory.sampled_at_ms.saturating_sub(now_ms);
            if ahead > SAMPLED_AHEAD_MAX_MS {
                tracing::warn!(
                    node = %entry.node_id,
                    ahead_ms = ahead,
                    "a node's clock is ahead: no peer is sent to it"
                );
            }
            ahead <= SAMPLED_AHEAD_MAX_MS
        });
        let Some(inventory) = stated else {
            self.withdraw(entry);
            return 0;
        };
        let lists: Lists = [
            digests(&inventory.manifest_digests),
            digests(&inventory.root_manifests),
            digests(&inventory.document_digests),
        ];
        let provider = Provider {
            entry: Arc::clone(entry),
            lists: lists.clone(),
            bindings: inventory
                .artifact_bindings
                .iter()
                .filter_map(|(artifact, manifest)| Some((artifact.clone(), hex32(manifest)?)))
                .collect(),
            read_permits: inventory.available_read_permits,
            buffer_bytes: inventory.available_buffer_bytes,
            draining: inventory.draining,
            generation: inventory.generation,
            sequence: inventory.sequence,
            valid_until_ms: inventory
                .sampled_at_ms
                .saturating_add(i64::from(inventory.valid_for_secs.min(VALID_SECS_MAX)) * 1000),
        };
        // One stream feeds a node's place, so the lists compared here are those still held below.
        let before: Lists = {
            let index = self.read();
            index
                .by_node
                .get(&entry.node_id)
                .and_then(|place| index.at(*place))
                .map(|provider| provider.lists.clone())
                .unwrap_or_default()
        };
        let mut change = Change::between(&before, &lists);
        let mut index = self.write();
        let place = match index.by_node.get(&entry.node_id) {
            Some(place) => *place,
            None => {
                let place = index.free.pop().unwrap_or_else(|| {
                    index.providers.push(None);
                    u32::try_from(index.providers.len() - 1).unwrap_or(u32::MAX)
                });
                index.by_node.insert(entry.node_id.clone(), place);
                place
            }
        };
        let Some(held) = index.providers.get_mut(place as usize) else {
            return 0;
        };
        let replaced = held.replace(provider).map(|provider| provider.lists);
        let replaced = replaced.unwrap_or_default();
        if !replaced.iter().zip(&before).all(|(a, b)| Arc::ptr_eq(a, b)) {
            change = Change::between(&replaced, &lists);
        }
        index.post(place, &change);
        change.came.len() + change.left.len()
    }

    /// Withdraws what the stream of `entry` stated; a newer entry of the node keeps its own.
    pub fn withdraw(&self, entry: &Arc<NodeEntry>) {
        let mut index = self.write();
        let stated = index
            .by_node
            .get(&entry.node_id)
            .and_then(|place| index.at(*place))
            .is_some_and(|provider| Arc::ptr_eq(&provider.entry, entry));
        if stated {
            index.remove(&entry.node_id);
        }
    }

    /// The hints of `interests` for the node `caller` at `now_ms`; `turn` rotates equal providers.
    pub fn hints(
        &self,
        interests: &[internal::RangeDiscoveryInterest],
        caller: &NodeId,
        now_ms: i64,
        turn: usize,
    ) -> Vec<internal::RangeDiscoveryCoverage> {
        let index = self.read();
        interests
            .iter()
            .map(|interest| internal::RangeDiscoveryCoverage {
                publication_root: interest.publication_root,
                blob_document: interest.blob_document,
                manifest_digest: interest.manifest_digest.clone(),
                partial: true,
                providers: index.holders(interest, caller, now_ms, turn),
            })
            .collect()
    }
}

impl Index {
    fn holders(
        &self,
        interest: &internal::RangeDiscoveryInterest,
        caller: &NodeId,
        now_ms: i64,
        turn: usize,
    ) -> Vec<internal::RangeProviderHint> {
        let kind = if interest.blob_document {
            Kind::Document
        } else if interest.publication_root {
            Kind::Root
        } else {
            Kind::Manifest
        };
        let Some(digest) = hex32(&interest.manifest_digest) else {
            return Vec::new();
        };
        let Some(holders) = self.postings.get(&(kind, digest)) else {
            return Vec::new();
        };
        let artifact = interest
            .artifact_id
            .as_deref()
            .filter(|_| kind == Kind::Manifest);
        let (before, from) = holders.split_at(turn % holders.len().max(1));
        from.iter()
            .chain(before)
            .filter_map(|place| self.at(*place))
            .filter(|provider| provider.serves(caller, now_ms))
            .filter(|provider| {
                artifact.is_none_or(|artifact| !provider.bound_elsewhere(artifact, &digest))
            })
            .filter_map(|provider| provider.hint(now_ms))
            .take(MAX_HINTS)
            .collect()
    }
}

/// The key of a node incarnation among the members and the hints.
fn instance_key(entry: &NodeEntry) -> String {
    format!("{}/{}", entry.node_id, entry.instance)
}

/// One range member: a node incarnation that registered a peer endpoint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    /// Its node ID and its incarnation.
    pub node_instance: String,
    /// The transport key it registered.
    pub endpoint_id: String,
}

/// The cell's range members, by node instance.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Members {
    list: Vec<Member>,
    generation: String,
}

impl Default for Members {
    fn default() -> Self {
        Members::of([].into_iter())
    }
}

impl Members {
    /// The members among `entries`.
    pub fn of<'a>(entries: impl Iterator<Item = &'a Arc<NodeEntry>>) -> Self {
        let mut list: Vec<Member> = entries
            .filter_map(|entry| {
                Some(Member {
                    node_instance: instance_key(entry),
                    endpoint_id: entry.peer.as_ref()?.endpoint_id.clone(),
                })
            })
            .collect();
        list.sort_by(|a, b| a.node_instance.cmp(&b.node_instance));
        let mut hash = Sha256::new();
        for text in list
            .iter()
            .flat_map(|member| [&member.node_instance, &member.endpoint_id])
        {
            hash.update((text.len() as u64).to_be_bytes());
            hash.update(text);
        }
        let generation = hash.finalize()[..16]
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        Members { list, generation }
    }

    /// What names these members: every replica that holds the same ones names them alike.
    pub fn generation(&self) -> &str {
        &self.generation
    }

    /// The members after the one `cursor` names, at most `most`, and the cursor of the next page.
    pub fn page(&self, cursor: Option<&str>, most: usize) -> (&[Member], Option<&str>) {
        let start = cursor.map_or(0, |cursor| {
            self.list
                .partition_point(|member| member.node_instance.as_str() <= cursor)
        });
        let left = self.list.get(start..).unwrap_or_default();
        let page = left.get(..most).unwrap_or(left);
        let next = (page.len() < left.len())
            .then(|| page.last().map(|member| member.node_instance.as_str()))
            .flatten();
        (page, next)
    }
}

/// The 32 bytes of a 64-digit hex digest.
fn hex32(text: &str) -> Option<Digest> {
    let digits = text.as_bytes();
    if digits.len() != 64 {
        return None;
    }
    let digit = |byte: u8| char::from(byte).to_digit(16);
    let mut out = [0; 32];
    for (byte, pair) in out.iter_mut().zip(digits.chunks_exact(2)) {
        *byte = u8::try_from(digit(*pair.first()?)? * 16 + digit(*pair.get(1)?)?).ok()?;
    }
    Some(out)
}

#[cfg(test)]
#[path = "discovery.test.rs"]
mod tests;
