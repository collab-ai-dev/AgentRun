//! The directory writer: sends the directory's changes from a queue that keeps the newest change
//! per sandbox. It sends a batch as soon as one waits (at most `directory_batch_max`), drops the
//! oldest change past `directory_pending_max`, and keeps a change that failed, merged with the next
//! batch, retried from 10 ms doubling to 1 s. No request waits for it.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use ahash::AHashMap;
use parking_lot::Mutex;
use tokio::sync::Notify;

use crate::backend::DerivedBackend;
use crate::config::DerivedConfig;
use crate::directory::{Answer, Change};
use crate::error::Result;

/// The first retry's wait.
pub const RETRY_FIRST: Duration = Duration::from_millis(10);
/// The longest retry wait.
pub const RETRY_MAX: Duration = Duration::from_secs(1);

#[derive(Debug, Default)]
struct Queue {
    order: VecDeque<String>,
    changes: AHashMap<String, Change>,
}

/// What the writer has counted.
#[derive(Debug, Default)]
pub struct WriterCounts {
    pub written: AtomicU64,
    pub unchanged: AtomicU64,
    pub conflicts: AtomicU64,
    pub dropped: AtomicU64,
    pub failures: AtomicU64,
}

/// The directory writer of one replica.
#[derive(Debug)]
pub struct DirectoryWriter<B: DerivedBackend> {
    backend: Arc<B>,
    config: DerivedConfig,
    queue: Mutex<Queue>,
    wake: Notify,
    counts: WriterCounts,
}

impl<B: DerivedBackend> DirectoryWriter<B> {
    /// A writer over a backend.
    pub fn new(backend: Arc<B>, config: DerivedConfig) -> Self {
        DirectoryWriter {
            backend,
            config,
            queue: Mutex::new(Queue::default()),
            wake: Notify::new(),
            counts: WriterCounts::default(),
        }
    }

    /// What the writer has counted.
    pub fn counts(&self) -> &WriterCounts {
        &self.counts
    }

    /// Changes waiting.
    pub fn pending(&self) -> usize {
        self.queue.lock().order.len()
    }

    /// Queues a change. A sandbox's newest change replaces its older one in place; past the bound
    /// the oldest waiting change is dropped and counted.
    pub fn enqueue(&self, change: Change) {
        self.merge(change);
        self.wake.notify_one();
    }

    /// Queues changes in their order.
    pub fn enqueue_all(&self, changes: impl IntoIterator<Item = Change>) {
        let mut any = false;
        {
            let mut queue = self.queue.lock();
            for change in changes {
                self.merge_into(&mut queue, change);
                any = true;
            }
        }
        if any {
            self.wake.notify_one();
        }
    }

    fn merge(&self, change: Change) {
        self.merge_into(&mut self.queue.lock(), change);
    }

    fn merge_into(&self, q: &mut Queue, change: Change) {
        let id = change.sandbox_id().to_owned();
        if let Some(waiting) = q.changes.get_mut(&id) {
            if change.supersedes(waiting) {
                *waiting = change;
            }
            return;
        }
        while q.order.len() >= self.config.directory_pending_max {
            if let Some(oldest) = q.order.pop_front() {
                q.changes.remove(&oldest);
                self.counts.dropped.fetch_add(1, Ordering::Relaxed);
            } else {
                break;
            }
        }
        q.order.push_back(id.clone());
        q.changes.insert(id, change);
    }

    fn take_batch(&self) -> Vec<Change> {
        let mut q = self.queue.lock();
        let mut batch = Vec::new();
        while batch.len() < self.config.directory_batch_max {
            let Some(id) = q.order.pop_front() else { break };
            if let Some(change) = q.changes.remove(&id) {
                batch.push(change);
            }
        }
        batch
    }

    async fn send(&self, change: &Change) -> Result<Answer> {
        let key = self.config.sandbox_key(change.sandbox_id());
        let deadline = Duration::from_millis(self.config.deadline_ms);
        let call = async {
            match change {
                Change::Publish(entry) => {
                    self.backend
                        .publish(&key, entry, self.config.directory_ttl_secs)
                        .await
                }
                Change::Remove { version, .. } => self.backend.remove(&key, version).await,
            }
        };
        match tokio::time::timeout(deadline, call).await {
            Ok(result) => result,
            Err(_) => crate::error::TimedOutSnafu {
                deadline_ms: self.config.deadline_ms,
            }
            .fail(),
        }
    }

    /// Sends one batch. A change that fails, and every change after it, is kept for the next
    /// batch; the error answers.
    pub async fn flush_once(&self) -> Result<usize> {
        let batch = self.take_batch();
        let mut sent = 0;
        let mut iter = batch.into_iter();
        while let Some(change) = iter.next() {
            match self.send(&change).await {
                Ok(answer) => {
                    sent += 1;
                    let counter = match answer {
                        Answer::Written => &self.counts.written,
                        Answer::Unchanged => &self.counts.unchanged,
                        Answer::Conflict => &self.counts.conflicts,
                    };
                    counter.fetch_add(1, Ordering::Relaxed);
                }
                Err(error) => {
                    self.counts.failures.fetch_add(1, Ordering::Relaxed);
                    self.merge(change);
                    for rest in iter {
                        self.merge(rest);
                    }
                    return Err(error);
                }
            }
        }
        Ok(sent)
    }

    /// Sends batches until `stop` resolves: at once while changes wait, backing off from 10 ms to
    /// 1 s after a failure.
    pub async fn run(self: Arc<Self>, stop: impl std::future::Future<Output = ()>) {
        tokio::pin!(stop);
        let mut backoff = RETRY_FIRST;
        loop {
            if self.pending() == 0 {
                tokio::select! {
                    _ = &mut stop => return,
                    _ = self.wake.notified() => {}
                }
            }
            match self.flush_once().await {
                Ok(_) => backoff = RETRY_FIRST,
                Err(error) => {
                    tracing::debug!(error = ?error, "a directory batch failed; it is kept for the next");
                    tokio::select! {
                        _ = &mut stop => return,
                        _ = tokio::time::sleep(backoff) => {}
                    }
                    backoff = (backoff * 2).min(RETRY_MAX);
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "writer.test.rs"]
mod tests;
