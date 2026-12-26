//! The client of the derived state, behind a trait: Redis where `[redis]` is configured, and a
//! replica's memory otherwise (and in tests). Every directory and quota change runs as one script
//! on one key; every deadline write is a single-key compare-and-set on the hash's `__fence` field.

use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};

use ahash::AHashMap;
use parking_lot::Mutex;
use tokio::sync::{Semaphore, watch};

use crate::directory::{Answer, Change, Entry, decide_publish, decide_remove};
use crate::error::{CorruptSnafu, Result, UnavailableSnafu};

/// The field of a deadline hash that holds its writer's fence.
pub const FENCE_FIELD: &str = "__fence";

/// The directory changes one round trip carries.
pub const DIRECTORY_ROUND: usize = 256;

/// How long a deadline hash lives after its last write, in seconds. A hash that is gone means "do
/// not reap", so this is far above the time a lost node keeps its sandboxes and their longest life.
pub const DEADLINE_KEY_TTL_SECS: i64 = 30 * 86_400;

/// One write of a deadline hash: the difference from what the writer wrote before, or (on a
/// roster reset) the whole hash.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeadlineWrite {
    /// The reap tenure's fence; a write with a lower fence than the hash holds changes nothing.
    pub fence: u64,
    /// The rows the hash holds before this write, as its writer knows it; `None` replaces the whole
    /// hash.
    pub over: Option<u64>,
    /// Fields to set.
    pub set: Vec<(String, String)>,
    /// Fields to remove.
    pub remove: Vec<String>,
}

/// What a deadline hash answers a write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeadlineAnswer {
    /// It holds what its writer means it to hold.
    Written,
    /// It holds a newer fence: nothing changed.
    Fenced,
    /// It did not hold the rows the difference was made against, and nothing changed: the store
    /// lost it, or an earlier write never arrived.
    NotAsKnown,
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

/// How long a quota counter lives after the last write to it, in seconds. One that nobody has
/// touched for so long counts nothing that runs.
pub const QUOTA_KEY_TTL_SECS: i64 = 3_600;

/// How long a counter that starts with a charge is believed before a reconcile has counted it, in
/// milliseconds.
pub const QUOTA_FIRST_TRUST_MS: i64 = 60_000;

/// What an acquire asks of a quota counter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QuotaAsk {
    /// The most the counter may hold after it.
    pub ceiling: u64,
    /// The charges it takes, all or none.
    pub charges: u64,
    /// The charges the caller still owes the counter, given back first.
    pub returned: u64,
}

/// What a quota counter answers an acquire.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuotaAnswer {
    /// The charges are taken; the counter now holds so many.
    Charged(u64),
    /// The counter has no room for them.
    Full,
    /// The counter has no room by a count nobody has corrected in time, so it may hold sandboxes
    /// that ended long ago.
    Uncounted,
}

/// One round of overwrites of the quota counters, by the holder of the reap tenure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QuotaRound {
    /// The tenure's fence: a counter that holds a newer one is not written.
    pub fence: u64,
    /// The end of the tenure, by the store's clock.
    pub lease_until_ms: i64,
    /// Nothing is written this close to the end of the tenure.
    pub margin_ms: i64,
    /// How long the written counts are believed.
    pub trusted_ms: i64,
}

/// What the derived state asks of its store. Every call ends in a bounded time: a store that does
/// not answer is an error.
pub trait DerivedBackend: Send + Sync + 'static {
    /// Whether other processes read this store. Where none does, a replica's own view is the
    /// whole directory, and nothing is kept a second time.
    fn is_shared(&self) -> bool {
        true
    }

    /// Applies at most [`DIRECTORY_ROUND`] directory changes, each under its key, in one round
    /// trip; a publish renews its key's life for `ttl_secs`. The answers are in the changes' order.
    /// An error of one key is its own; the outer error says that nobody knows what arrived.
    fn write_directory(
        &self,
        changes: &[(String, Change)],
        ttl_secs: u64,
    ) -> impl Future<Output = Result<Vec<Result<Answer>>>> + Send;

    /// Reads the directory entry under `key`.
    fn read(
        &self,
        key: &str,
        sandbox_id: &str,
    ) -> impl Future<Output = Result<Option<Entry>>> + Send;

    /// Writes a deadline hash by compare-and-set on its fence and on the rows it holds.
    fn write_deadlines(
        &self,
        key: &str,
        write: &DeadlineWrite,
    ) -> impl Future<Output = Result<DeadlineAnswer>> + Send;

    /// The rows each deadline hash of `keys` holds, its fence not counted; 0 for one that is gone.
    fn deadline_rows(&self, keys: &[String]) -> impl Future<Output = Result<Vec<u64>>> + Send;

    /// Deletes a deadline hash, unless it holds a newer fence than `fence`; whether it is gone.
    fn drop_deadlines(&self, key: &str, fence: u64) -> impl Future<Output = Result<bool>> + Send;

    /// Reads a whole deadline hash, its fence included, from the primary.
    fn read_deadlines(
        &self,
        key: &str,
    ) -> impl Future<Output = Result<Vec<(String, String)>>> + Send;

    /// Takes charges from the quota counter under `key`, or tells why it has none.
    fn quota_acquire(
        &self,
        key: &str,
        ask: QuotaAsk,
    ) -> impl Future<Output = Result<QuotaAnswer>> + Send;

    /// Gives `charges` back to the counter under `key`, never below zero; answers the count after.
    fn quota_return(&self, key: &str, charges: u64) -> impl Future<Output = Result<u64>> + Send;

    /// Overwrites each counter of `counts` (a key and its count) as `round` says, in one round
    /// trip. `false` when one was refused: the counter holds a newer fence, or the tenure is too
    /// near its end.
    fn quota_overwrite(
        &self,
        counts: &[(String, u64)],
        round: QuotaRound,
    ) -> impl Future<Output = Result<bool>> + Send;

    /// Notes under `key` that `replica` lives, or with `stays` false that it leaves, by the store's
    /// clock; answers how many replicas said within `alive_ms` that they live.
    fn beat(
        &self,
        key: &str,
        replica: &str,
        stays: bool,
        alive_ms: i64,
    ) -> impl Future<Output = Result<u32>> + Send;

    /// Raises the generation under `key` to `revision` of the history `epoch` and tells everyone
    /// who hears `key`; whether it was news. A generation of another history is replaced.
    fn announce(
        &self,
        key: &str,
        epoch: &str,
        revision: u64,
    ) -> impl Future<Output = Result<bool>> + Send;

    /// Calls `heard` with the generation under `key` and with each one announced from then on, as
    /// `<epoch>.<revision>`; answers when the store ends the subscription.
    fn hear(
        &self,
        key: &str,
        heard: &(dyn Fn(&str) + Send + Sync),
    ) -> impl Future<Output = Result<()>> + Send;

    /// The store's clock in Unix milliseconds.
    fn now_ms(&self) -> impl Future<Output = Result<i64>> + Send;
}

#[derive(Debug, Default)]
struct Stored {
    entries: AHashMap<String, (Entry, i64)>,
    deadlines: AHashMap<String, AHashMap<String, String>>,
    quotas: AHashMap<String, Counter>,
    /// Under each key, when each replica last said that it lives.
    beats: AHashMap<String, AHashMap<String, i64>>,
    /// Under each key, the generation announced last: its history and its revision.
    generations: AHashMap<String, watch::Sender<Option<(String, u64)>>>,
}

/// A quota counter as the store holds it.
#[derive(Clone, Copy, Debug, Default)]
struct Counter {
    record: QuotaRecord,
    /// Its count is believed until then.
    trusted_until_ms: i64,
    /// It leaves the store then.
    expires_at_ms: i64,
}

impl Stored {
    fn write(&mut self, key: &str, change: &Change, now: i64, until: i64) -> Answer {
        let current = MemoryBackend::live(self, key, now).map(|e| e.version.clone());
        match change {
            Change::Publish(entry) => {
                let decision = decide_publish(&entry.version, current.as_ref());
                if decision.answer == Answer::Written {
                    self.entries.insert(key.to_owned(), (entry.clone(), until));
                } else if decision.refresh
                    && let Some(slot) = self.entries.get_mut(key)
                {
                    slot.1 = until;
                }
                decision.answer
            }
            Change::Remove { version, .. } => {
                let answer = decide_remove(version, current.as_ref());
                if answer == Answer::Written {
                    self.entries.remove(key);
                }
                answer
            }
        }
    }

    /// The counter under `key`; one that is absent or past its life starts at zero, believed for
    /// the first while.
    fn counter(&mut self, key: &str, now: i64) -> &mut Counter {
        let new = Counter {
            trusted_until_ms: now + QUOTA_FIRST_TRUST_MS,
            expires_at_ms: now + QUOTA_KEY_TTL_SECS * 1_000,
            ..Counter::default()
        };
        let counter = self.quotas.entry(key.to_owned()).or_insert(new);
        if counter.expires_at_ms <= now {
            *counter = new;
        }
        counter
    }
}

/// No store at all: a replica without Redis. Its local view is its whole directory, and what only
/// a shared store can answer is unavailable.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoBackend;

/// The answer to what needs a shared store.
fn no_store<T>() -> Result<T> {
    UnavailableSnafu {
        reason: "this replica has no shared store",
    }
    .fail()
}

impl DerivedBackend for NoBackend {
    fn is_shared(&self) -> bool {
        false
    }

    async fn write_directory(
        &self,
        changes: &[(String, Change)],
        _: u64,
    ) -> Result<Vec<Result<Answer>>> {
        Ok(changes.iter().map(|_| Ok(Answer::Unchanged)).collect())
    }

    async fn read(&self, _: &str, _: &str) -> Result<Option<Entry>> {
        Ok(None)
    }

    async fn write_deadlines(&self, _: &str, _: &DeadlineWrite) -> Result<DeadlineAnswer> {
        no_store()
    }

    async fn deadline_rows(&self, _: &[String]) -> Result<Vec<u64>> {
        no_store()
    }

    async fn drop_deadlines(&self, _: &str, _: u64) -> Result<bool> {
        no_store()
    }

    async fn read_deadlines(&self, _: &str) -> Result<Vec<(String, String)>> {
        no_store()
    }

    async fn quota_acquire(&self, _: &str, _: QuotaAsk) -> Result<QuotaAnswer> {
        no_store()
    }

    async fn quota_return(&self, _: &str, _: u64) -> Result<u64> {
        no_store()
    }

    async fn quota_overwrite(&self, _: &[(String, u64)], _: QuotaRound) -> Result<bool> {
        no_store()
    }

    async fn beat(&self, _: &str, _: &str, _: bool, _: i64) -> Result<u32> {
        no_store()
    }

    async fn announce(&self, _: &str, _: &str, _: u64) -> Result<bool> {
        no_store()
    }

    async fn hear(&self, _: &str, _: &(dyn Fn(&str) + Send + Sync)) -> Result<()> {
        no_store()
    }

    async fn now_ms(&self) -> Result<i64> {
        no_store()
    }
}

/// The fence of a deadline hash, and the rows beside it.
fn fence_and_rows(hash: &AHashMap<String, String>) -> (u64, u64) {
    let fence = hash.get(FENCE_FIELD);
    let rows = hash.len() - usize::from(fence.is_some());
    (fence.and_then(|f| f.parse().ok()).unwrap_or(0), rows as u64)
}

/// The derived state in one process's memory, for tests: the same rules as the Redis scripts, and
/// a clock that only [`MemoryBackend::advance`] and [`MemoryBackend::set_now`] move.
#[derive(Clone, Debug)]
pub struct MemoryBackend {
    stored: Arc<Mutex<Stored>>,
    clock: Arc<AtomicI64>,
    failures: Arc<AtomicUsize>,
    calls: Arc<AtomicUsize>,
    /// Keys whose writes are refused, as one that holds another type is.
    refused: Arc<Mutex<Vec<String>>>,
    /// The rounds that may be answered, where they are held back.
    answers: Arc<Mutex<Option<Arc<Semaphore>>>>,
}

impl MemoryBackend {
    /// An empty store whose clock starts at `now_ms`.
    pub fn new(now_ms: i64) -> Self {
        MemoryBackend {
            stored: Arc::new(Mutex::new(Stored::default())),
            clock: Arc::new(AtomicI64::new(now_ms)),
            failures: Arc::new(AtomicUsize::new(0)),
            calls: Arc::default(),
            refused: Arc::default(),
            answers: Arc::default(),
        }
    }

    /// Moves the store's clock forward.
    pub fn advance(&self, ms: i64) {
        self.clock.fetch_add(ms, Ordering::SeqCst);
    }

    /// Sets the store's clock.
    pub fn set_now(&self, now_ms: i64) {
        self.clock.store(now_ms, Ordering::SeqCst);
    }

    /// Makes the next `n` calls fail as unavailable.
    pub fn fail_next(&self, n: usize) {
        self.failures.store(n, Ordering::SeqCst);
    }

    /// The calls made so far, those that failed among them.
    pub fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    /// Refuses every directory change under `key`, as a store does where the key holds another
    /// type.
    pub fn refuse(&self, key: String) {
        self.refused.lock().push(key);
    }

    /// Takes directory rounds and writes of deadlines and answers none, as a store that hangs does:
    /// one for each permit that is added to the semaphore it answers.
    pub fn hold_rounds(&self) -> Arc<Semaphore> {
        let answers = Arc::new(Semaphore::new(0));
        *self.answers.lock() = Some(Arc::clone(&answers));
        answers
    }

    /// Loses everything, as a store that restarts without its data does.
    pub fn flush(&self) {
        *self.stored.lock() = Stored::default();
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
        let now = self.clock.load(Ordering::SeqCst);
        self.stored
            .lock()
            .quotas
            .get(key)
            .filter(|counter| counter.expires_at_ms > now)
            .map(|counter| counter.record)
    }

    /// Until when the count of the quota counter under `key` is believed.
    pub fn trusted_until(&self, key: &str) -> Option<i64> {
        let now = self.clock.load(Ordering::SeqCst);
        let stored = self.stored.lock();
        let counter = stored.quotas.get(key);
        counter
            .filter(|counter| counter.expires_at_ms > now)
            .map(|counter| counter.trusted_until_ms)
    }

    fn gate(&self) -> Result<()> {
        self.calls.fetch_add(1, Ordering::SeqCst);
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

    /// Waits for the permit of a round, where rounds are held back.
    async fn may_answer(&self) {
        let answers = self.answers.lock().clone();
        if let Some(answers) = answers
            && let Ok(answer) = answers.acquire().await
        {
            answer.forget();
        }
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
    async fn write_directory(
        &self,
        changes: &[(String, Change)],
        ttl_secs: u64,
    ) -> Result<Vec<Result<Answer>>> {
        self.gate()?;
        self.may_answer().await;
        let now = self.clock.load(Ordering::SeqCst);
        let ttl_ms = i64::try_from(ttl_secs)
            .unwrap_or(i64::MAX)
            .saturating_mul(1000);
        let mut stored = self.stored.lock();
        let refused = self.refused.lock();
        Ok(changes
            .iter()
            .map(|(key, change)| {
                if refused.contains(key) {
                    return CorruptSnafu {
                        what: "directory entry",
                        detail: "the key holds another type",
                    }
                    .fail();
                }
                Ok(stored.write(key, change, now, now.saturating_add(ttl_ms)))
            })
            .collect())
    }

    async fn read(&self, key: &str, _sandbox_id: &str) -> Result<Option<Entry>> {
        self.gate()?;
        let now = self.clock.load(Ordering::SeqCst);
        Ok(Self::live(&self.stored.lock(), key, now).cloned())
    }

    async fn write_deadlines(&self, key: &str, write: &DeadlineWrite) -> Result<DeadlineAnswer> {
        self.gate()?;
        self.may_answer().await;
        let mut stored = self.stored.lock();
        let (held, rows) = stored.deadlines.get(key).map_or((0, 0), fence_and_rows);
        if write.fence < held {
            return Ok(DeadlineAnswer::Fenced);
        }
        if write.over.is_some_and(|over| over != rows) {
            return Ok(DeadlineAnswer::NotAsKnown);
        }
        let hash = stored.deadlines.entry(key.to_owned()).or_default();
        if write.over.is_none() {
            hash.clear();
        }
        for (k, v) in &write.set {
            hash.insert(k.clone(), v.clone());
        }
        for k in &write.remove {
            hash.remove(k);
        }
        hash.insert(FENCE_FIELD.to_owned(), write.fence.to_string());
        Ok(DeadlineAnswer::Written)
    }

    async fn deadline_rows(&self, keys: &[String]) -> Result<Vec<u64>> {
        self.gate()?;
        let stored = self.stored.lock();
        Ok(keys
            .iter()
            .map(|key| stored.deadlines.get(key).map_or(0, |h| fence_and_rows(h).1))
            .collect())
    }

    async fn drop_deadlines(&self, key: &str, fence: u64) -> Result<bool> {
        self.gate()?;
        let mut stored = self.stored.lock();
        if stored
            .deadlines
            .get(key)
            .is_some_and(|h| fence_and_rows(h).0 > fence)
        {
            return Ok(false);
        }
        stored.deadlines.remove(key);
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

    async fn quota_acquire(&self, key: &str, ask: QuotaAsk) -> Result<QuotaAnswer> {
        self.gate()?;
        let now = self.clock.load(Ordering::SeqCst);
        let mut stored = self.stored.lock();
        let counter = stored.counter(key, now);
        let used = counter.record.used.saturating_sub(ask.returned);
        counter.record.used = used;
        counter.expires_at_ms = now + QUOTA_KEY_TTL_SECS * 1_000;
        if used + ask.charges <= ask.ceiling {
            counter.record.used = used + ask.charges;
            return Ok(QuotaAnswer::Charged(counter.record.used));
        }
        Ok(if now > counter.trusted_until_ms {
            QuotaAnswer::Uncounted
        } else {
            QuotaAnswer::Full
        })
    }

    async fn quota_return(&self, key: &str, charges: u64) -> Result<u64> {
        self.gate()?;
        let now = self.clock.load(Ordering::SeqCst);
        let mut stored = self.stored.lock();
        let Some(counter) = stored
            .quotas
            .get_mut(key)
            .filter(|counter| counter.expires_at_ms > now)
        else {
            return Ok(0);
        };
        counter.record.used = counter.record.used.saturating_sub(charges);
        Ok(counter.record.used)
    }

    async fn quota_overwrite(&self, counts: &[(String, u64)], round: QuotaRound) -> Result<bool> {
        self.gate()?;
        let now = self.clock.load(Ordering::SeqCst);
        if round.lease_until_ms.saturating_sub(now) < round.margin_ms {
            return Ok(false);
        }
        let mut stored = self.stored.lock();
        let mut applied = true;
        for (key, used) in counts {
            let counter = stored.counter(key, now);
            if round.fence < counter.record.fence {
                applied = false;
                continue;
            }
            *counter = Counter {
                record: QuotaRecord {
                    used: *used,
                    fence: round.fence,
                },
                trusted_until_ms: now + round.trusted_ms,
                expires_at_ms: now + QUOTA_KEY_TTL_SECS * 1_000,
            };
        }
        Ok(applied)
    }

    async fn beat(&self, key: &str, replica: &str, stays: bool, alive_ms: i64) -> Result<u32> {
        self.gate()?;
        let now = self.clock.load(Ordering::SeqCst);
        let mut stored = self.stored.lock();
        let beats = stored.beats.entry(key.to_owned()).or_default();
        if stays {
            beats.insert(replica.to_owned(), now);
        } else {
            beats.remove(replica);
        }
        beats.retain(|_, at| *at > now - alive_ms);
        Ok(u32::try_from(beats.len()).unwrap_or(u32::MAX))
    }

    async fn announce(&self, key: &str, epoch: &str, revision: u64) -> Result<bool> {
        self.gate()?;
        let mut stored = self.stored.lock();
        let generation = stored.generations.entry(key.to_owned()).or_default();
        Ok(generation.send_if_modified(|held| {
            let known = held
                .as_ref()
                .is_some_and(|(of, at)| of == epoch && *at >= revision);
            if !known {
                *held = Some((epoch.to_owned(), revision));
            }
            !known
        }))
    }

    async fn hear(&self, key: &str, heard: &(dyn Fn(&str) + Send + Sync)) -> Result<()> {
        self.gate()?;
        let mut generation = {
            let mut stored = self.stored.lock();
            let generation = stored.generations.entry(key.to_owned()).or_default();
            generation.subscribe()
        };
        loop {
            let held = generation.borrow_and_update().clone();
            if let Some((epoch, revision)) = held {
                heard(&format!("{epoch}.{revision}"));
            }
            if generation.changed().await.is_err() {
                return Ok(());
            }
        }
    }

    async fn now_ms(&self) -> Result<i64> {
        self.gate()?;
        Ok(self.clock.load(Ordering::SeqCst))
    }
}

#[cfg(test)]
#[path = "backend.test.rs"]
mod tests;
