//! The roster a fact stream sends: every sandbox that has not ended, each with its roster
//! sequence, under the set digest, fed by the node store's committed changes.
//!
//! A change enters the published set once the store's roster cursor covers its sequence (a
//! stamp minted and not yet published holds the cursor back), so a delta up to the cursor names
//! every change at or below it and its digest is the set's at that cursor. The journal coalesces
//! changes by sandbox and holds at most [`JOURNAL_CAPACITY`]; a stream whose cursor is below its
//! low-water mark is served a reset.

use std::collections::BTreeMap;
use std::sync::Arc;

use agentrun_fact_wire::digest::{CanonicalRosterEntry, SetDigest};
use agentrun_fact_wire::node::v1 as facts;
use agentrun_identity::NodeTag;
use agentrun_node::FactPlane;
use agentrun_node_store::{
    ExpiryAction, NodeState, NodeStore, RowChange, RowObserver, SandboxEntry,
};
use ahash::AHashMap;
use parking_lot::Mutex;
use tokio::sync::Notify;

use crate::error::Result;
use crate::facts::report::TenantOrdinals;

/// The changes the journal holds.
pub const JOURNAL_CAPACITY: usize = 5_000;

/// The expiry bucket's width, in seconds.
const BUCKET_SECS: i64 = 600;

/// The roster's lifecycle number of a node state; an ended row is not on the roster.
pub(crate) fn state_number(state: NodeState) -> Option<u8> {
    use NodeState as S;
    Some(match state {
        S::Creating => 1,
        S::Restoring => 2,
        S::Running => 3,
        S::Snapshotting => 4,
        S::Pausing => 5,
        S::Paused => 6,
        S::Resuming => 7,
        S::Forking => 8,
        S::RollingBack => 9,
        S::Killing => 10,
        S::Archiving => 11,
        S::Quarantined => 13,
        S::Warm => 14,
        S::Ended => return None,
    })
}

/// The expiry bucket of a row: its running deadline rounded up to 600 s, in Unix seconds; 0 for
/// none, and 0 for a sandbox its node may pause with no caller.
pub(crate) fn expiry_bucket(entry: &SandboxEntry) -> i64 {
    let lifecycle = &entry.record.lifecycle;
    let pauses_alone = lifecycle.on_expiry == ExpiryAction::Pause
        || lifecycle.idle_timeout_secs.is_some_and(|secs| secs > 0);
    bucket_of(entry.record.deadline_ms, pauses_alone)
}

/// The expiry bucket of a running deadline in Unix milliseconds.
pub(crate) fn bucket_of(deadline: i64, pauses_alone: bool) -> i64 {
    if pauses_alone || deadline == i64::MAX || deadline <= 0 {
        return 0;
    }
    let secs = deadline.div_euclid(1_000) + i64::from(deadline.rem_euclid(1_000) > 0);
    let buckets = secs.div_euclid(BUCKET_SECS) + i64::from(secs.rem_euclid(BUCKET_SECS) > 0);
    buckets.saturating_mul(BUCKET_SECS)
}

/// A row as the roster holds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FeedEntry {
    pub(crate) canonical: CanonicalRosterEntry,
    pub(crate) hash: u128,
}

impl FeedEntry {
    /// The roster entry of a row that has not ended and holds a sequence.
    pub(crate) fn of(entry: &SandboxEntry) -> Option<Self> {
        let state = state_number(entry.state)?;
        let seq = entry.seq?.0;
        let canonical = CanonicalRosterEntry {
            sandbox_key: entry.sandbox_id.id(),
            tenant: entry.sandbox_id.tenant(),
            execution: entry
                .record
                .execution_id
                .map_or([0; 16], |execution| *execution.uuid().as_bytes()),
            tenancy: entry.record.tenancy.0,
            roster_seq: seq,
            state,
            expiry_bucket: expiry_bucket(entry),
            birth_tag: entry.sandbox_id.tag(),
        };
        Some(FeedEntry {
            hash: canonical.hash(),
            canonical,
        })
    }

    fn wire(&self, own: NodeTag, ordinals: &mut TenantOrdinals) -> Result<facts::RosterEntry> {
        let canonical = &self.canonical;
        Ok(facts::RosterEntry {
            sandbox_key: canonical.sandbox_key.to_be_bytes().to_vec(),
            tenant_ordinal: ordinals.ordinal(canonical.tenant)?,
            execution: if canonical.execution == [0; 16] {
                Vec::new()
            } else {
                canonical.execution.to_vec()
            },
            state: i32::from(canonical.state),
            expires_at_bucket: canonical.expiry_bucket,
            node_tag: if canonical.birth_tag == own {
                String::new()
            } else {
                canonical.birth_tag.to_string()
            },
            tenancy: canonical.tenancy,
            seq: canonical.roster_seq,
        })
    }
}

/// A change waiting for the cursor: the row's entry after it, or `None` for a removal.
#[derive(Clone, Copy, Debug)]
struct Pending {
    key: u128,
    entry: Option<FeedEntry>,
}

#[derive(Debug, Default)]
struct FeedState {
    entries: BTreeMap<u128, FeedEntry>,
    digest: SetDigest,
    cursor: u64,
    journal: BTreeMap<u64, u128>,
    latest: AHashMap<u128, u64>,
    low_water: u64,
    pending: BTreeMap<u64, Pending>,
}

impl FeedState {
    fn apply(&mut self, seq: u64, change: Pending) {
        if self
            .latest
            .get(&change.key)
            .is_some_and(|held| *held >= seq)
        {
            return;
        }
        if let Some(previous) = self.latest.insert(change.key, seq) {
            self.journal.remove(&previous);
        }
        self.journal.insert(seq, change.key);
        match (self.entries.remove(&change.key), change.entry) {
            (Some(old), Some(new)) => {
                self.digest.replace(old.hash, new.hash);
                self.entries.insert(change.key, new);
            }
            (None, Some(new)) => {
                self.digest.insert(new.hash);
                self.entries.insert(change.key, new);
            }
            (Some(old), None) => self.digest.remove(old.hash),
            (None, None) => {}
        }
        while self.journal.len() > JOURNAL_CAPACITY {
            let Some((dropped, key)) = self.journal.pop_first() else {
                break;
            };
            self.low_water = self.low_water.max(dropped);
            if !self.entries.contains_key(&key) && self.latest.get(&key) == Some(&dropped) {
                self.latest.remove(&key);
            }
        }
    }

    fn advance(&mut self, cursor: u64) {
        while let Some(entry) = self.pending.first_entry() {
            if *entry.key() > cursor {
                break;
            }
            let (seq, change) = entry.remove_entry();
            self.apply(seq, change);
        }
        self.cursor = self.cursor.max(cursor);
    }
}

/// The roster a node's fact streams send.
pub struct RosterFeed {
    state: Mutex<FeedState>,
    changed: Notify,
}

impl std::fmt::Debug for RosterFeed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let state = self.state.lock();
        f.debug_struct("RosterFeed")
            .field("entries", &state.entries.len())
            .field("cursor", &state.cursor)
            .field("low_water", &state.low_water)
            .finish_non_exhaustive()
    }
}

impl RowObserver for RosterFeed {
    fn committed(&self, change: &RowChange) {
        let after = change.after.as_deref();
        let seq = after
            .and_then(|entry| entry.seq)
            .or_else(|| change.before.as_deref().and_then(|entry| entry.seq))
            .map(|seq| seq.0);
        let Some(seq) = seq else {
            return;
        };
        let pending = Pending {
            key: change.sandbox_id.id(),
            entry: after.and_then(FeedEntry::of),
        };
        self.state.lock().pending.insert(seq, pending);
        self.changed.notify_waiters();
    }
}

impl RosterFeed {
    /// The roster of `store`: its live rows now, then every change it commits.
    pub fn attach(store: &NodeStore) -> Arc<Self> {
        let feed = Arc::new(RosterFeed {
            state: Mutex::new(FeedState::default()),
            changed: Notify::new(),
        });
        store.observe(Arc::clone(&feed) as Arc<dyn RowObserver>);
        let rows = store.live_rows();
        let cursor = store.roster_cursor().0;
        {
            let mut state = feed.state.lock();
            for row in &rows {
                let Some(seq) = row.seq.map(|seq| seq.0) else {
                    continue;
                };
                state.apply(
                    seq,
                    Pending {
                        key: row.sandbox_id.id(),
                        entry: FeedEntry::of(row),
                    },
                );
            }
            // What the open read holds is where every stream starts: older changes stay out of
            // the journal.
            state.low_water = state.journal.keys().next_back().copied().unwrap_or(0);
            state.journal.clear();
            state.advance(cursor);
        }
        feed
    }

    /// Moves the published set up to the store's roster cursor.
    pub fn advance(&self, cursor: u64) {
        self.state.lock().advance(cursor);
    }

    /// Whether changes wait for the cursor.
    pub(crate) fn has_pending(&self) -> bool {
        !self.state.lock().pending.is_empty()
    }

    /// Whether the published set moved past a stream at `since`.
    pub(crate) fn newer_than(&self, since: Option<u64>) -> bool {
        let state = self.state.lock();
        since.is_none_or(|since| state.cursor > since)
    }

    /// Woken by every committed change.
    pub(crate) fn changed(&self) -> &Notify {
        &self.changed
    }

    /// The published set's cursor, count and digest.
    pub fn digest(&self) -> (u64, SetDigest) {
        let state = self.state.lock();
        (state.cursor, state.digest)
    }

    /// The delta a stream at `since` needs: a reset for a new stream or one below the journal's
    /// low-water mark, the changes up to the cursor otherwise, or `None` when the stream is at
    /// the cursor. Changes that find no tenant ordinal left go as a reset too, which starts the
    /// stream's dictionary again.
    pub(crate) fn delta(
        &self,
        since: Option<u64>,
        own: NodeTag,
        ordinals: &mut TenantOrdinals,
    ) -> Result<Option<facts::RosterDelta>> {
        let state = self.state.lock();
        let reset = match since {
            None => true,
            Some(cursor) if cursor < state.low_water => true,
            Some(cursor) if cursor >= state.cursor => return Ok(None),
            Some(_) => false,
        };
        if !reset && let Ok(delta) = state.delta(since, own, ordinals) {
            return Ok(Some(delta));
        }
        if !reset {
            super::restarted(FactPlane::Facts);
        }
        state.delta(None, own, ordinals).map(Some)
    }
}

impl FeedState {
    /// The changes after `since`, or a reset where it names nothing.
    fn delta(
        &self,
        since: Option<u64>,
        own: NodeTag,
        ordinals: &mut TenantOrdinals,
    ) -> Result<facts::RosterDelta> {
        let mut delta = facts::RosterDelta {
            from_seq: since.unwrap_or(0),
            to_seq: self.cursor,
            reset: since.is_none(),
            count: self.digest.count,
            digest: self.digest.sum_bytes().to_vec(),
            ..facts::RosterDelta::default()
        };
        if let Some(from) = since {
            for (_, key) in self.journal.range(from + 1..=self.cursor) {
                match self.entries.get(key) {
                    Some(entry) => delta.upserts.push(entry.wire(own, ordinals)?),
                    None => delta.removed.push(key.to_be_bytes().to_vec()),
                }
            }
        } else {
            ordinals.clear();
            for entry in self.entries.values() {
                delta.upserts.push(entry.wire(own, ordinals)?);
            }
        }
        delta.tenants = ordinals.take_additions();
        Ok(delta)
    }
}

#[cfg(test)]
#[path = "roster.test.rs"]
mod tests;
