//! The directory writer: sends the directory's changes from a queue that keeps the newest change
//! per sandbox. It sends a batch as soon as one waits (at most `directory_batch_max`), in rounds of
//! 256 changes, one round trip each. The store answers each change alone: one that it refuses is
//! counted and given up, and holds nothing up. Where the store does not answer, the rounds not
//! confirmed wait again at their age, retried from 10 ms doubling to 1 s. Past
//! `directory_pending_max` the oldest change is dropped. No request waits for any of it.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use ahash::AHashMap;
use parking_lot::Mutex;
use tokio::sync::Notify;
use tokio::time::Instant;

use crate::backend::{DIRECTORY_ROUND, DerivedBackend};
use crate::config::DerivedConfig;
use crate::directory::{Answer, Change};
use crate::error::Result;
use crate::metrics::{ChangeLabel, DERIVED_METRICS, DerivedMetrics};

/// The first retry's wait.
pub const RETRY_FIRST: Duration = Duration::from_millis(10);
/// The longest retry wait.
pub const RETRY_MAX: Duration = Duration::from_secs(1);
/// How long a stopping process goes on sending what waits.
pub const STOP_FLUSH: Duration = Duration::from_secs(2);
/// The shortest time between two warnings of refused changes.
const REFUSED_WARN_EVERY: Duration = Duration::from_secs(60);

/// A change that waits, and its place in the order of age.
#[derive(Debug)]
struct Waiting {
    change: Change,
    age: u64,
    since: Instant,
}

#[derive(Debug, Default)]
struct Queue {
    changes: AHashMap<String, Waiting>,
    by_age: BTreeMap<u64, String>,
    next_age: u64,
}

impl Queue {
    /// Keeps `new` at its age unless what waits for its sandbox is as good; what it replaces
    /// leaves.
    fn keep(&mut self, new: Waiting) {
        let id = new.change.sandbox_id();
        if let Some(waiting) = self.changes.get(id) {
            if !new.change.supersedes(&waiting.change) {
                return;
            }
            self.by_age.remove(&waiting.age);
        }
        self.by_age.insert(new.age, id.to_owned());
        self.changes.insert(id.to_owned(), new);
    }

    /// How long the oldest change has waited.
    fn oldest(&self) -> Duration {
        let oldest = self.by_age.values().next();
        let oldest = oldest.and_then(|id| self.changes.get(id));
        oldest.map_or(Duration::ZERO, |waiting| waiting.since.elapsed())
    }

    fn pop_oldest(&mut self) -> Option<Waiting> {
        let (_, id) = self.by_age.pop_first()?;
        self.changes.remove(&id)
    }
}

/// The directory writer of one replica.
#[derive(Debug)]
pub struct DirectoryWriter<B: DerivedBackend> {
    backend: Arc<B>,
    config: DerivedConfig,
    queue: Mutex<Queue>,
    wake: Notify,
    refused_warned: Mutex<Option<Instant>>,
    metrics: &'static DerivedMetrics,
}

impl<B: DerivedBackend> DirectoryWriter<B> {
    /// A writer over a backend.
    pub fn new(backend: Arc<B>, config: DerivedConfig) -> Self {
        DirectoryWriter {
            backend,
            config,
            queue: Mutex::new(Queue::default()),
            wake: Notify::new(),
            refused_warned: Mutex::new(None),
            metrics: &DERIVED_METRICS,
        }
    }

    /// Changes waiting.
    pub fn pending(&self) -> usize {
        self.queue.lock().changes.len()
    }

    /// Queues a change. A sandbox's newest change replaces its older one; past the bound the
    /// oldest waiting change is dropped and counted.
    pub fn enqueue(&self, change: Change) {
        self.enqueue_all([change]);
    }

    /// Queues changes in their order.
    pub fn enqueue_all(&self, changes: impl IntoIterator<Item = Change>) {
        let waiting = {
            let since = Instant::now();
            let mut queue = self.queue.lock();
            for change in changes {
                let age = queue.next_age;
                queue.next_age += 1;
                queue.keep(Waiting { change, age, since });
            }
            self.bound(&mut queue)
        };
        if waiting > 0 {
            self.wake.notify_one();
        }
    }

    /// Drops the oldest changes past the bound; answers how many wait.
    fn bound(&self, queue: &mut Queue) -> usize {
        while queue.changes.len() > self.config.directory_pending_max {
            queue.pop_oldest();
            self.count(ChangeLabel::Dropped, 1);
        }
        let waiting = queue.changes.len();
        self.metrics
            .directory_pending
            .set(i64::try_from(waiting).unwrap_or(i64::MAX));
        self.metrics
            .directory_oldest_pending_seconds
            .set(i64::try_from(queue.oldest().as_secs()).unwrap_or(i64::MAX));
        waiting
    }

    fn count(&self, result: ChangeLabel, changes: usize) {
        self.metrics
            .directory_changes_total
            .with(result)
            .add(changes as u64);
    }

    fn take_round(&self) -> Vec<Waiting> {
        let mut queue = self.queue.lock();
        let most = DIRECTORY_ROUND.min(self.config.directory_batch_max);
        let round = std::iter::from_fn(|| queue.pop_oldest())
            .take(most)
            .collect();
        self.bound(&mut queue);
        round
    }

    /// Sends one round. Where the store does not answer, the round waits again at its age and the
    /// error answers; a change that the store refuses is given up.
    pub async fn flush_once(&self) -> Result<usize> {
        let round = self.take_round();
        if round.is_empty() {
            return Ok(0);
        }
        let ages: Vec<_> = round.iter().map(|w| (w.age, w.since)).collect();
        let changes: Vec<(String, Change)> = round
            .into_iter()
            .map(|waiting| {
                let key = self.config.sandbox_key(waiting.change.sandbox_id());
                (key, waiting.change)
            })
            .collect();
        let sent = self
            .backend
            .write_directory(&changes, self.config.directory_ttl_secs)
            .await;
        let answers = match sent {
            Ok(answers) => answers,
            Err(error) => {
                self.count(ChangeLabel::Failed, changes.len());
                let mut queue = self.queue.lock();
                for ((_, change), (age, since)) in changes.into_iter().zip(ages) {
                    queue.keep(Waiting { change, age, since });
                }
                self.bound(&mut queue);
                return Err(error);
            }
        };
        for ((key, change), answer) in changes.iter().zip(answers) {
            let result = match answer {
                Ok(Answer::Written) => ChangeLabel::Written,
                Ok(Answer::Unchanged) => ChangeLabel::Unchanged,
                Ok(Answer::Conflict) => {
                    tracing::warn!(
                        key,
                        owner = %change.version().owner.text(),
                        "another owner at the same tenancy stands in the shared directory"
                    );
                    ChangeLabel::Conflict
                }
                Err(error) => {
                    self.warn_refused(key, &error);
                    ChangeLabel::Refused
                }
            };
            self.count(result, 1);
        }
        Ok(changes.len())
    }

    fn warn_refused(&self, key: &str, error: &crate::error::DerivedError) {
        let mut warned = self.refused_warned.lock();
        if warned.is_none_or(|at| at.elapsed() >= REFUSED_WARN_EVERY) {
            *warned = Some(Instant::now());
            tracing::warn!(key, %error, "the shared directory refused a change; it is given up");
        }
    }

    /// Sends what waits, backing off from 10 ms to 1 s while the store does not answer, until
    /// `stop` resolves; then sends the rest, for [`STOP_FLUSH`] at most.
    pub async fn run(self: Arc<Self>, stop: impl std::future::Future<Output = ()>) {
        tokio::pin!(stop);
        let mut backoff = RETRY_FIRST;
        loop {
            // A round that is under way is never cut: its changes are in nobody's queue.
            let sent = self.flush_once().await;
            let next = async {
                match sent {
                    Ok(_) => {
                        backoff = RETRY_FIRST;
                        if self.pending() == 0 {
                            self.wake.notified().await;
                        }
                    }
                    Err(error) => {
                        tracing::debug!(error = ?error, "a directory round failed; it is kept for the next");
                        tokio::time::sleep(backoff).await;
                        backoff = (backoff * 2).min(RETRY_MAX);
                    }
                }
            };
            tokio::select! {
                biased;
                () = &mut stop => break,
                () = next => {}
            }
        }
        let rest = async {
            while self.pending() > 0 {
                if self.flush_once().await.is_err() {
                    tokio::time::sleep(RETRY_FIRST).await;
                }
            }
        };
        if tokio::time::timeout(STOP_FLUSH, rest).await.is_err() {
            tracing::warn!(left = self.pending(), "directory changes were left unsent");
        }
    }
}

#[cfg(test)]
#[path = "writer.test.rs"]
mod tests;
