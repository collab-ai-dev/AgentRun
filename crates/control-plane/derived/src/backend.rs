//! The client of the derived state, behind a trait: Redis where `[redis]` is configured, and a
//! replica's memory otherwise (and in tests). Every directory and quota change runs as one script
//! on one key; every deadline write is a single-key compare-and-set on the hash's `__fence` field.

use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};

use ahash::AHashMap;
use parking_lot::Mutex;

use crate::directory::{Answer, Entry, Version, decide_publish, decide_remove};
use crate::error::{Result, UnavailableSnafu};

/// The field of a deadline hash that holds its writer's fence.
pub const FENCE_FIELD: &str = "__fence";

/// One write of a deadline hash: the difference from what the writer wrote before, or (on a
/// roster reset) the whole hash.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeadlineWrite {
    /// The reap tenure's fence; a write with a lower fence than the hash holds changes nothing.
    pub fence: u64,
    /// Replace the whole hash.
    pub replace: bool,
    /// Fields to set.
    pub set: Vec<(String, String)>,
    /// Fields to remove.
    pub remove: Vec<String>,
}

/// One tenant's approximate quota counter: what it holds now, and the fence of the reconcile that
/// wrote it last.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct QuotaRecord {
    /// Sandboxes charged.
    pub used: u64,
    /// The reap tenure's fence that last overwrote `used`; 0 before any reconcile.
    pub fence: u64,
}

/// What the derived state asks of its store.
pub trait DerivedBackend: Send + Sync + 'static {
    /// Publishes a directory entry under `key`, renewing the key's life for `ttl_secs`.
    fn publish(
        &self,
        key: &str,
        entry: &Entry,
        ttl_secs: u64,
    ) -> impl Future<Output = Result<Answer>> + Send;

    /// Removes the directory entry under `key` by version.
    fn remove(&self, key: &str, version: &Version) -> impl Future<Output = Result<Answer>> + Send;

    /// Reads the directory entry under `key`.
    fn read(
        &self,
        key: &str,
        sandbox_id: &str,
    ) -> impl Future<Output = Result<Option<Entry>>> + Send;

    /// Writes a deadline hash by compare-and-set on its fence; whether it applied.
    fn write_deadlines(
        &self,
        key: &str,
        write: &DeadlineWrite,
    ) -> impl Future<Output = Result<bool>> + Send;

    /// Reads a whole deadline hash, its fence included, from the primary.
    fn read_deadlines(
        &self,
        key: &str,
    ) -> impl Future<Output = Result<Vec<(String, String)>>> + Send;

    /// Charges one sandbox to the quota counter under `key` while it holds fewer than
    /// `ceiling`; answers the count after the charge, or `None` when the counter is full.
    fn quota_acquire(
        &self,
        key: &str,
        ceiling: u64,
    ) -> impl Future<Output = Result<Option<u64>>> + Send;

    /// Moves the counter under `key` by `delta`, never below zero; answers the count after.
    fn quota_adjust(&self, key: &str, delta: i64) -> impl Future<Output = Result<u64>> + Send;

    /// Overwrites the counter under `key` with `used` under `fence`: refused (`false`) when the
    /// counter holds a newer fence, or the store's clock is within `margin_ms` of
    /// `lease_until_ms`.
    fn quota_reconcile(
        &self,
        key: &str,
        used: u64,
        fence: u64,
        lease_until_ms: i64,
        margin_ms: i64,
    ) -> impl Future<Output = Result<bool>> + Send;

    /// The store's clock in Unix milliseconds.
    fn now_ms(&self) -> impl Future<Output = Result<i64>> + Send;
}

#[derive(Debug, Default)]
struct Stored {
    entries: AHashMap<String, (Entry, i64)>,
    deadlines: AHashMap<String, AHashMap<String, String>>,
    quotas: AHashMap<String, QuotaRecord>,
}

/// The derived state in one replica's memory: the same rules as the Redis scripts.
#[derive(Clone, Debug)]
pub struct MemoryBackend {
    stored: Arc<Mutex<Stored>>,
    clock: Arc<AtomicI64>,
    failures: Arc<AtomicUsize>,
}

impl Default for MemoryBackend {
    fn default() -> Self {
        MemoryBackend::new(0)
    }
}

impl MemoryBackend {
    /// An empty store whose clock starts at `now_ms`.
    pub fn new(now_ms: i64) -> Self {
        MemoryBackend {
            stored: Arc::new(Mutex::new(Stored::default())),
            clock: Arc::new(AtomicI64::new(now_ms)),
            failures: Arc::new(AtomicUsize::new(0)),
        }
    }

    /// Moves the store's clock forward.
    pub fn advance(&self, ms: i64) {
        self.clock.fetch_add(ms, Ordering::SeqCst);
    }

    /// Makes the next `n` calls fail as unavailable.
    pub fn fail_next(&self, n: usize) {
        self.failures.store(n, Ordering::SeqCst);
    }

    /// The live directory keys.
    pub fn keys(&self) -> Vec<String> {
        let now = self.clock.load(Ordering::SeqCst);
        let mut keys: Vec<String> = self
            .stored
            .lock()
            .entries
            .iter()
            .filter(|(_, (_, until))| *until > now)
            .map(|(k, _)| k.clone())
            .collect();
        keys.sort();
        keys
    }

    /// The quota counter under `key`, as a reconcile or an acquire left it.
    pub fn quota(&self, key: &str) -> Option<QuotaRecord> {
        self.stored.lock().quotas.get(key).copied()
    }

    fn gate(&self) -> Result<()> {
        let left = self.failures.load(Ordering::SeqCst);
        if left > 0 {
            self.failures.store(left - 1, Ordering::SeqCst);
            return UnavailableSnafu {
                reason: "a failure the test planted",
            }
            .fail();
        }
        Ok(())
    }

    fn live<'a>(stored: &'a Stored, key: &str, now: i64) -> Option<&'a Entry> {
        stored
            .entries
            .get(key)
            .filter(|(_, until)| *until > now)
            .map(|(e, _)| e)
    }
}

impl DerivedBackend for MemoryBackend {
    async fn publish(&self, key: &str, entry: &Entry, ttl_secs: u64) -> Result<Answer> {
        self.gate()?;
        let now = self.clock.load(Ordering::SeqCst);
        let until = now.saturating_add(
            i64::try_from(ttl_secs)
                .unwrap_or(i64::MAX)
                .saturating_mul(1000),
        );
        let mut stored = self.stored.lock();
        let current = Self::live(&stored, key, now).map(|e| e.version.clone());
        let decision = decide_publish(&entry.version, current.as_ref());
        match (decision.answer, decision.refresh) {
            (Answer::Written, _) => {
                stored
                    .entries
                    .insert(key.to_owned(), (entry.clone(), until));
            }
            (_, true) => {
                if let Some(slot) = stored.entries.get_mut(key) {
                    slot.1 = until;
                }
            }
            _ => {}
        }
        Ok(decision.answer)
    }

    async fn remove(&self, key: &str, version: &Version) -> Result<Answer> {
        self.gate()?;
        let now = self.clock.load(Ordering::SeqCst);
        let mut stored = self.stored.lock();
        let current = Self::live(&stored, key, now).map(|e| e.version.clone());
        let answer = decide_remove(version, current.as_ref());
        if answer == Answer::Written {
            stored.entries.remove(key);
        }
        Ok(answer)
    }

    async fn read(&self, key: &str, _sandbox_id: &str) -> Result<Option<Entry>> {
        self.gate()?;
        let now = self.clock.load(Ordering::SeqCst);
        Ok(Self::live(&self.stored.lock(), key, now).cloned())
    }

    async fn write_deadlines(&self, key: &str, write: &DeadlineWrite) -> Result<bool> {
        self.gate()?;
        let mut stored = self.stored.lock();
        let hash = stored.deadlines.entry(key.to_owned()).or_default();
        let held = hash
            .get(FENCE_FIELD)
            .and_then(|f| f.parse::<u64>().ok())
            .unwrap_or(0);
        if write.fence < held {
            return Ok(false);
        }
        if write.replace {
            hash.clear();
        }
        for (k, v) in &write.set {
            hash.insert(k.clone(), v.clone());
        }
        for k in &write.remove {
            hash.remove(k);
        }
        hash.insert(FENCE_FIELD.to_owned(), write.fence.to_string());
        Ok(true)
    }

    async fn read_deadlines(&self, key: &str) -> Result<Vec<(String, String)>> {
        self.gate()?;
        let stored = self.stored.lock();
        let mut out: Vec<(String, String)> = stored
            .deadlines
            .get(key)
            .map(|h| h.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
            .unwrap_or_default();
        out.sort();
        Ok(out)
    }

    async fn quota_acquire(&self, key: &str, ceiling: u64) -> Result<Option<u64>> {
        self.gate()?;
        let mut stored = self.stored.lock();
        let record = stored.quotas.entry(key.to_owned()).or_default();
        if record.used >= ceiling {
            return Ok(None);
        }
        record.used += 1;
        Ok(Some(record.used))
    }

    async fn quota_adjust(&self, key: &str, delta: i64) -> Result<u64> {
        self.gate()?;
        let mut stored = self.stored.lock();
        let record = stored.quotas.entry(key.to_owned()).or_default();
        record.used = record.used.saturating_add_signed(delta);
        Ok(record.used)
    }

    async fn quota_reconcile(
        &self,
        key: &str,
        used: u64,
        fence: u64,
        lease_until_ms: i64,
        margin_ms: i64,
    ) -> Result<bool> {
        self.gate()?;
        let now = self.clock.load(Ordering::SeqCst);
        let mut stored = self.stored.lock();
        let record = stored.quotas.entry(key.to_owned()).or_default();
        if fence < record.fence || lease_until_ms.saturating_sub(now) < margin_ms {
            return Ok(false);
        }
        *record = QuotaRecord { used, fence };
        Ok(true)
    }

    async fn now_ms(&self) -> Result<i64> {
        self.gate()?;
        Ok(self.clock.load(Ordering::SeqCst))
    }
}

#[cfg(test)]
#[path = "backend.test.rs"]
mod tests;
