//! A node's sandbox roster as a fact stream consumer keeps it, protected by its set digest.
//!
//! | Delta | Outcome |
//! |---|---|
//! | A reset with `to_seq` at or below the cursor of an initialized view | Ignored |
//! | A reset whose staged digest matches | The set is replaced; the entries the node holds no more are reported |
//! | Incremental before any reset; `from_seq` above the cursor; `to_seq` not above `from_seq` | Gap: resync |
//! | `from_seq` below the cursor | Ignored as a duplicate |
//! | Staged digest differs from the declared one | Digest mismatch: resync; the view is unchanged |
//! | Otherwise | Applied |
//!
//! The view changes only after the staged digest matches, and a reset never moves an
//! initialized view backward.
//!
//! The entries are 16 sorted arrays, each behind a reference count, chosen by the low bits of the
//! key, which are random. A [`RosterSnapshot`] shares them: the reader goes on applying while
//! others walk an older one, and a change copies only the arrays it touches. Which tenants the
//! node holds is kept beside them, so nobody walks a roster to learn it.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use crate::node::v1 as facts;
use agentrun_identity::{NodeTag, SandboxId, TenantId};
use snafu::ResultExt;

use crate::dictionary::TenantDictionary;
use crate::digest::{CanonicalRosterEntry, SetDigest};
use crate::error::{IdentitySnafu, Result, malformed};

/// One sandbox of a node's roster.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RosterEntry {
    /// The entry in canonical form.
    pub canonical: CanonicalRosterEntry,
    /// Whether the birth tag is the reporting node's own.
    pub own_tag: bool,
    hash: u128,
}

impl RosterEntry {
    /// The entry's hash.
    pub fn hash(&self) -> u128 {
        self.hash
    }
}

/// The state number of idle warm stock: held for a tenant, and no sandbox of it yet.
pub const STOCK_STATE: u8 = 14;

impl RosterEntry {
    /// The key in the set: the number of the sandbox ID.
    fn key(&self) -> u128 {
        self.canonical.sandbox_key
    }

    /// The sandbox.
    pub fn sandbox(&self) -> SandboxId {
        let c = &self.canonical;
        SandboxId::new(c.tenant, c.sandbox_key, c.birth_tag)
    }

    /// Whether it is idle warm stock.
    pub fn is_stock(&self) -> bool {
        self.canonical.state == STOCK_STATE
    }
}

/// What a delta did. An entry that left is given whole: nobody can name its sandbox by the key
/// alone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RosterOutcome {
    /// The delta applied.
    Applied {
        /// The entries it upserted, as they are now.
        upserted: Vec<RosterEntry>,
        /// The entries it removed.
        removed: Vec<RosterEntry>,
    },
    /// A reset replaced the set. A view that is new held nothing: whoever kept a snapshot of an
    /// earlier stream compares with that.
    Reset {
        /// The entries held before that the node holds no more.
        removed: Vec<RosterEntry>,
        /// The entries held now.
        upserted: Vec<RosterEntry>,
    },
    /// The delta changes nothing (a duplicate, or a reset that would move the view back).
    Ignored(&'static str),
    /// A gap: the consumer drops the stream and dials again at cursor 0.
    Gap(&'static str),
    /// The staged digest differs from the declared one: the view is unchanged; resync.
    DigestMismatch,
}

/// The shards of a set.
const SHARDS: usize = 16;

fn shard_of(key: u128) -> usize {
    (key & (SHARDS as u128 - 1)) as usize
}

/// A node's sandboxes at one instant: what the reader holds shares what did not change since.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RosterSnapshot {
    shards: [Arc<Vec<RosterEntry>>; SHARDS],
    len: usize,
    /// The tenants with an entry.
    tenants: Arc<BTreeSet<TenantId>>,
    /// The tenants with an entry that is not idle stock.
    beyond_stock: Arc<BTreeSet<TenantId>>,
}

impl RosterSnapshot {
    /// The entry of `sandbox`. An entry of another tenant or tag with its number is not it.
    pub fn get(&self, sandbox: &SandboxId) -> Option<&RosterEntry> {
        self.of_key(sandbox.id())
            .filter(|entry| entry.sandbox() == *sandbox)
    }

    fn of_key(&self, key: u128) -> Option<&RosterEntry> {
        let shard = &self.shards[shard_of(key)];
        let at = shard.binary_search_by_key(&key, RosterEntry::key).ok()?;
        Some(&shard[at])
    }

    /// The entries, in no order.
    pub fn iter(&self) -> impl Iterator<Item = &RosterEntry> {
        self.shards.iter().flat_map(|shard| shard.iter())
    }

    /// How many sandboxes there are.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Whether there is none.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Whether there is an entry of `tenant`, idle stock included.
    pub fn holds(&self, tenant: &TenantId) -> bool {
        self.tenants.contains(tenant)
    }

    /// Whether there is a sandbox of `tenant` that is not idle stock.
    pub fn holds_beyond_stock(&self, tenant: &TenantId) -> bool {
        self.beyond_stock.contains(tenant)
    }

    fn insert(&mut self, entry: RosterEntry) -> Option<RosterEntry> {
        let shard = Arc::make_mut(&mut self.shards[shard_of(entry.key())]);
        match shard.binary_search_by_key(&entry.key(), RosterEntry::key) {
            Ok(at) => Some(std::mem::replace(&mut shard[at], entry)),
            Err(at) => {
                if shard.len() == shard.capacity() {
                    // An array is copied at its exact size at the first change after a
                    // snapshot: room for twice as many would mostly stay empty.
                    shard.reserve_exact((shard.len() / 8).max(4));
                }
                shard.insert(at, entry);
                self.len += 1;
                None
            }
        }
    }

    fn remove(&mut self, key: u128) -> Option<RosterEntry> {
        let shard = &mut self.shards[shard_of(key)];
        let at = shard.binary_search_by_key(&key, RosterEntry::key).ok()?;
        self.len -= 1;
        Some(Arc::make_mut(shard).remove(at))
    }
}

/// How many entries a tenant has, and how many of them are idle stock.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Held {
    all: usize,
    stock: usize,
}

/// A node's roster.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RosterView {
    node_tag: NodeTag,
    initialized: bool,
    cursor: u64,
    entries: RosterSnapshot,
    held: BTreeMap<TenantId, Held>,
    digest: SetDigest,
}

/// The largest lifecycle state number; 12 is reserved.
const MAX_STATE: i32 = 14;

/// Whether a roster entry in the lifecycle state `state` shows that the start which made its run
/// finished: running, snapshotting, pausing, paused, forking, rolling back or archiving. A start
/// that fails passes through the other states too.
pub const fn shows_finished_restore(state: u8) -> bool {
    matches!(state, 3 | 4 | 5 | 6 | 8 | 9 | 11)
}

fn entry(
    wire: &facts::RosterEntry,
    node_tag: NodeTag,
    tenants: &TenantDictionary,
) -> Result<RosterEntry> {
    let Ok(key) = <[u8; 16]>::try_from(wire.sandbox_key.as_slice()) else {
        return malformed("roster entry", "a sandbox key that is not 16 bytes");
    };
    let execution = match wire.execution.len() {
        0 => [0u8; 16],
        16 => {
            let mut out = [0u8; 16];
            out.copy_from_slice(&wire.execution);
            out
        }
        _ => return malformed("roster entry", "an execution that is not 16 bytes"),
    };
    if wire.state <= 0 || wire.state > MAX_STATE || wire.state == 12 {
        return malformed("roster entry", "an unknown lifecycle state");
    }
    let (birth_tag, own_tag) = if wire.node_tag.is_empty() {
        (node_tag, true)
    } else {
        (
            NodeTag::parse(&wire.node_tag).context(IdentitySnafu {
                what: "roster birth tag",
            })?,
            false,
        )
    };
    let canonical = CanonicalRosterEntry {
        sandbox_key: u128::from_be_bytes(key),
        tenant: *tenants.get(wire.tenant_ordinal)?,
        execution,
        tenancy: wire.tenancy,
        roster_seq: wire.seq,
        // Checked above: 1 to 14.
        state: u8::try_from(wire.state).unwrap_or(0),
        expiry_bucket: wire.expires_at_bucket,
        birth_tag,
    };
    Ok(RosterEntry {
        hash: canonical.hash(),
        canonical,
        own_tag,
    })
}

/// The entries of `before` whose sandboxes `now` does not hold.
pub fn gone(before: &RosterSnapshot, now: &RosterSnapshot) -> Vec<RosterEntry> {
    before
        .iter()
        .filter(|entry| now.get(&entry.sandbox()).is_none())
        .copied()
        .collect()
}

fn declared(delta: &facts::RosterDelta) -> Result<SetDigest> {
    let Ok(sum) = <[u8; 16]>::try_from(delta.digest.as_slice()) else {
        return malformed("roster delta", "a digest that is not 16 bytes");
    };
    Ok(SetDigest {
        count: delta.count,
        sum: u128::from_le_bytes(sum),
    })
}

impl RosterView {
    /// An empty roster of the node tagged `node_tag`.
    pub fn new(node_tag: NodeTag) -> Self {
        RosterView {
            node_tag,
            initialized: false,
            cursor: 0,
            entries: RosterSnapshot::default(),
            held: BTreeMap::new(),
            digest: SetDigest::default(),
        }
    }

    /// The set as it is now: later changes leave it as it is.
    pub fn snapshot(&self) -> RosterSnapshot {
        self.entries.clone()
    }

    /// Counts an entry that came. A tenant's first of a kind enters the shared set of its kind.
    fn count(&mut self, entry: &RosterEntry) {
        let tenant = entry.canonical.tenant;
        let held = self.held.entry(tenant).or_default();
        held.all += 1;
        held.stock += usize::from(entry.is_stock());
        if held.all == 1 {
            Arc::make_mut(&mut self.entries.tenants).insert(tenant);
        }
        if !entry.is_stock() && held.all - held.stock == 1 {
            Arc::make_mut(&mut self.entries.beyond_stock).insert(tenant);
        }
    }

    /// Takes the count of an entry that left. What replaced it is counted before: a tenant whose
    /// only sandbox changes never leaves the shared sets.
    fn discount(&mut self, entry: &RosterEntry) {
        let tenant = entry.canonical.tenant;
        let Some(held) = self.held.get_mut(&tenant) else {
            return;
        };
        held.all -= 1;
        held.stock -= usize::from(entry.is_stock());
        let left = *held;
        if !entry.is_stock() && left.all == left.stock {
            Arc::make_mut(&mut self.entries.beyond_stock).remove(&tenant);
        }
        if left.all == 0 {
            self.held.remove(&tenant);
            Arc::make_mut(&mut self.entries.tenants).remove(&tenant);
        }
    }

    /// Whether a reset has been applied.
    pub fn is_initialized(&self) -> bool {
        self.initialized
    }

    /// The roster sequence the view has reached.
    pub fn cursor(&self) -> u64 {
        self.cursor
    }

    /// The set digest.
    pub fn digest(&self) -> SetDigest {
        self.digest
    }

    /// The entries, in no order.
    pub fn entries(&self) -> impl Iterator<Item = &RosterEntry> {
        self.entries.iter()
    }

    /// How many sandboxes the roster holds.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the roster holds nothing.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Applies a delta with the stream's tenant dictionary.
    pub fn apply(
        &mut self,
        delta: &facts::RosterDelta,
        tenants: &mut TenantDictionary,
    ) -> Result<RosterOutcome> {
        let declared = declared(delta)?;
        if delta.reset {
            if self.initialized && delta.to_seq <= self.cursor {
                return Ok(RosterOutcome::Ignored("a reset at or below the cursor"));
            }
            tenants.clear();
            self.bind(delta, tenants)?;
            let mut staged = RosterView::new(self.node_tag);
            let mut upserted = Vec::with_capacity(delta.upserts.len());
            for upsert in &delta.upserts {
                let entry = entry(upsert, self.node_tag, tenants)?;
                if staged.entries.insert(entry).is_some() {
                    return malformed("roster delta", "a key named twice");
                }
                staged.count(&entry);
                staged.digest.insert(entry.hash);
                upserted.push(entry);
            }
            if !delta.removed.is_empty() {
                return malformed("roster delta", "a reset that removes keys");
            }
            if staged.digest != declared {
                return Ok(RosterOutcome::DigestMismatch);
            }
            let removed = gone(&self.entries, &staged.entries);
            staged.cursor = delta.to_seq;
            staged.initialized = true;
            *self = staged;
            return Ok(RosterOutcome::Reset { removed, upserted });
        }
        if !self.initialized {
            return Ok(RosterOutcome::Gap("an incremental delta before any reset"));
        }
        if delta.to_seq <= delta.from_seq {
            return Ok(RosterOutcome::Gap("to_seq not above from_seq"));
        }
        if delta.from_seq > self.cursor {
            return Ok(RosterOutcome::Gap("from_seq above the cursor"));
        }
        if delta.from_seq < self.cursor {
            return Ok(RosterOutcome::Ignored("a duplicate"));
        }
        self.bind(delta, tenants)?;
        // Stage: fold the digest without touching the set.
        let mut digest = self.digest;
        let mut touched = BTreeSet::new();
        let mut removed = Vec::with_capacity(delta.removed.len());
        for key in &delta.removed {
            let Ok(key) = <[u8; 16]>::try_from(key.as_slice()) else {
                return malformed("roster delta", "a removed key that is not 16 bytes");
            };
            let key = u128::from_be_bytes(key);
            if !touched.insert(key) {
                return malformed("roster delta", "a key named twice");
            }
            if let Some(old) = self.entries.of_key(key) {
                digest.remove(old.hash);
                removed.push(*old);
            }
        }
        let mut upserts = Vec::with_capacity(delta.upserts.len());
        for upsert in &delta.upserts {
            let entry = entry(upsert, self.node_tag, tenants)?;
            let key = entry.canonical.sandbox_key;
            if !touched.insert(key) {
                return malformed("roster delta", "a key named twice");
            }
            match self.entries.of_key(key) {
                Some(old) => digest.replace(old.hash, entry.hash),
                None => digest.insert(entry.hash),
            }
            upserts.push(entry);
        }
        if digest != declared {
            return Ok(RosterOutcome::DigestMismatch);
        }
        // What came is counted before what left: no tenant leaves the shared sets for a moment.
        let mut replaced = Vec::new();
        for entry in &upserts {
            self.count(entry);
            if let Some(old) = self.entries.insert(*entry) {
                self.discount(&old);
                if old.sandbox() != entry.sandbox() {
                    replaced.push(old);
                }
            }
        }
        for entry in &removed {
            self.entries.remove(entry.key());
            self.discount(entry);
        }
        removed.append(&mut replaced);
        self.digest = digest;
        self.cursor = delta.to_seq;
        Ok(RosterOutcome::Applied {
            upserted: upserts,
            removed,
        })
    }

    fn bind(&self, delta: &facts::RosterDelta, tenants: &mut TenantDictionary) -> Result<()> {
        for addition in &delta.tenants {
            let tenant = TenantId::parse(&addition.tenant_id).context(IdentitySnafu {
                what: "roster tenant",
            })?;
            tenants.bind(addition.ordinal, tenant)?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "roster.test.rs"]
mod tests;
