//! A node's sandbox roster as a fact stream consumer keeps it, protected by its set digest.
//!
//! | Delta | Outcome |
//! |---|---|
//! | A reset with `to_seq` at or below the cursor of an initialized view | Ignored |
//! | A reset whose staged digest matches | The set is replaced; every entry held before is reported removed |
//! | Incremental before any reset; `from_seq` above the cursor; `to_seq` not above `from_seq` | Gap: resync |
//! | `from_seq` below the cursor | Ignored as a duplicate |
//! | Staged digest differs from the declared one | Digest mismatch: resync; the view is unchanged |
//! | Otherwise | Applied |
//!
//! The view changes only after the staged digest matches, and a reset never moves an
//! initialized view backward.

use std::collections::{BTreeMap, BTreeSet};

use crate::node::v1 as facts;
use agentrun_identity::{NodeTag, TenantId};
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

/// What a delta did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RosterOutcome {
    /// The delta applied: the keys it upserted and removed.
    Applied {
        /// Keys upserted.
        upserted: Vec<u128>,
        /// Keys removed.
        removed: Vec<u128>,
    },
    /// A reset replaced the set: every key held before is reported removed.
    Reset {
        /// Keys held before.
        removed: Vec<u128>,
        /// Keys held now.
        upserted: Vec<u128>,
    },
    /// The delta changes nothing (a duplicate, or a reset that would move the view back).
    Ignored(&'static str),
    /// A gap: the consumer drops the stream and dials again at cursor 0.
    Gap(&'static str),
    /// The staged digest differs from the declared one: the view is unchanged; resync.
    DigestMismatch,
}

/// A node's roster.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RosterView {
    node_tag: NodeTag,
    initialized: bool,
    cursor: u64,
    entries: BTreeMap<u128, RosterEntry>,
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
            entries: BTreeMap::new(),
            digest: SetDigest::default(),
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

    /// The entries, by sandbox key.
    pub fn entries(&self) -> impl Iterator<Item = &RosterEntry> {
        self.entries.values()
    }

    /// How many sandboxes the roster holds.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the roster holds nothing.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Entries per tenant.
    pub fn tenant_counts(&self) -> BTreeMap<TenantId, u64> {
        let mut counts = BTreeMap::new();
        for entry in self.entries.values() {
            *counts.entry(entry.canonical.tenant).or_insert(0) += 1;
        }
        counts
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
            let mut staged = BTreeMap::new();
            let mut digest = SetDigest::default();
            for upsert in &delta.upserts {
                let entry = entry(upsert, self.node_tag, tenants)?;
                let key = entry.canonical.sandbox_key;
                if let Some(old) = staged.insert(key, entry) {
                    digest.remove(old.hash);
                }
                digest.insert(entry.hash);
            }
            if !delta.removed.is_empty() {
                return malformed("roster delta", "a reset that removes keys");
            }
            if digest != declared {
                return Ok(RosterOutcome::DigestMismatch);
            }
            let removed = self.entries.keys().copied().collect();
            let upserted = staged.keys().copied().collect();
            self.entries = staged;
            self.digest = digest;
            self.cursor = delta.to_seq;
            self.initialized = true;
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
            if let Some(old) = self.entries.get(&key) {
                digest.remove(old.hash);
                removed.push(key);
            }
        }
        let mut upserts = Vec::with_capacity(delta.upserts.len());
        for upsert in &delta.upserts {
            let entry = entry(upsert, self.node_tag, tenants)?;
            let key = entry.canonical.sandbox_key;
            if !touched.insert(key) {
                return malformed("roster delta", "a key named twice");
            }
            match self.entries.get(&key) {
                Some(old) => digest.replace(old.hash, entry.hash),
                None => digest.insert(entry.hash),
            }
            upserts.push(entry);
        }
        if digest != declared {
            return Ok(RosterOutcome::DigestMismatch);
        }
        for key in &removed {
            self.entries.remove(key);
        }
        let upserted = upserts
            .iter()
            .map(|entry| entry.canonical.sandbox_key)
            .collect();
        for entry in upserts {
            self.entries.insert(entry.canonical.sandbox_key, entry);
        }
        self.digest = digest;
        self.cursor = delta.to_seq;
        Ok(RosterOutcome::Applied { upserted, removed })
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
