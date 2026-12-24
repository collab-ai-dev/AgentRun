//! The derived state one process holds: its local view of the directory, the directory writer and
//! the deadline mirror over one backend. A loss of any of it costs availability or freshness, and
//! never decides ownership, termination or authorization.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use agentrun_identity::SandboxId;

use crate::backend::DerivedBackend;
use crate::config::DerivedConfig;
use crate::deadlines::DeadlineMirror;
use crate::directory::{Answer, Change, Entry, Version};
use crate::error::Result;
use crate::local_view::{LocalView, Write};
use crate::writer::DirectoryWriter;

/// Where a directory lookup found its hint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Hint {
    /// The replica's own view.
    Local(Entry),
    /// The shared directory; the entry now sits in the local view too.
    Shared(Entry),
    /// No routable hint: resolution asks the tag node.
    None,
}

/// One process's derived state.
#[derive(Debug)]
pub struct DerivedState<B: DerivedBackend> {
    config: DerivedConfig,
    backend: Arc<B>,
    view: LocalView,
    writer: Arc<DirectoryWriter<B>>,
    deadlines: DeadlineMirror<B>,
    read_failures: AtomicU64,
}

impl<B: DerivedBackend> DerivedState<B> {
    /// The derived state over a backend; the configuration must be valid.
    pub fn new(backend: Arc<B>, config: DerivedConfig) -> Result<Self> {
        config.validate()?;
        Ok(DerivedState {
            writer: Arc::new(DirectoryWriter::new(backend.clone(), config.clone())),
            deadlines: DeadlineMirror::new(backend.clone(), config.clone()),
            view: LocalView::new(),
            config,
            backend,
            read_failures: AtomicU64::new(0),
        })
    }

    /// The configuration.
    pub fn config(&self) -> &DerivedConfig {
        &self.config
    }

    /// The local view.
    pub fn view(&self) -> &LocalView {
        &self.view
    }

    /// The directory writer, whose loop the process runs.
    pub fn writer(&self) -> &Arc<DirectoryWriter<B>> {
        &self.writer
    }

    /// The deadline mirror.
    pub fn deadlines(&self) -> &DeadlineMirror<B> {
        &self.deadlines
    }

    /// Directory reads that failed and were skipped.
    pub fn read_failures(&self) -> u64 {
        self.read_failures.load(Ordering::Relaxed)
    }

    /// Publishes a hint: the local view at once, then the shared directory through the writer.
    pub fn publish(&self, entry: Entry) -> Result<Answer> {
        entry.validate()?;
        let change = Change::Publish(entry);
        Ok(self.change(change))
    }

    /// Removes a hint by version, locally at once and then in the shared directory.
    pub fn remove(&self, sandbox: &SandboxId, version: Version) -> Answer {
        self.change(Change::Remove {
            sandbox_id: sandbox.to_string(),
            version,
        })
    }

    /// Applies a batch to the local view at once. With `shared`, the publishes that changed it and
    /// every removal go to the shared directory as well: it may hold a copy that this view lacks.
    pub fn write(&self, writes: &[Write<'_>], shared: bool) -> Vec<Answer> {
        let answers = self.view.write(writes);
        if shared && self.backend.is_shared() {
            let changed = writes
                .iter()
                .zip(&answers)
                .filter(|(write, answer)| write.put.is_none() || **answer == Answer::Written)
                .map(|(write, _)| write.change());
            self.writer.enqueue_all(changed);
        }
        answers
    }

    /// Renews `entries` in the shared directory: each lives there for a bounded time after its
    /// last publish.
    pub fn renew(&self, entries: impl IntoIterator<Item = Entry>) {
        if self.backend.is_shared() {
            self.writer
                .enqueue_all(entries.into_iter().map(Change::Publish));
        }
    }

    fn change(&self, change: Change) -> Answer {
        let answer = self
            .view
            .apply(std::slice::from_ref(&change))
            .first()
            .copied()
            .unwrap_or(Answer::Unchanged);
        if self.backend.is_shared() {
            self.writer.enqueue(change);
        }
        answer
    }

    /// Looks a sandbox up: the local view, then the shared directory. A shared read that fails is
    /// skipped (counted), and resolution goes on to the tag node; only a routable entry is a hint.
    pub async fn lookup(&self, sandbox: &SandboxId) -> Hint {
        if let Some(held) = self.view.snapshot().find(sandbox) {
            if held.routable() {
                return Hint::Local(held.entry());
            }
            return Hint::None;
        }
        if !self.backend.is_shared() {
            return Hint::None;
        }
        let sandbox_id = &sandbox.to_string();
        let key = self.config.sandbox_key(sandbox_id);
        let deadline = Duration::from_millis(self.config.deadline_ms);
        match tokio::time::timeout(deadline, self.backend.read(&key, sandbox_id)).await {
            Ok(Ok(Some(entry))) if entry.routable() => {
                self.view
                    .apply(std::slice::from_ref(&Change::Publish(entry.clone())));
                Hint::Shared(entry)
            }
            Ok(Ok(_)) => Hint::None,
            Ok(Err(_)) | Err(_) => {
                self.read_failures.fetch_add(1, Ordering::Relaxed);
                Hint::None
            }
        }
    }
}

#[cfg(test)]
#[path = "state.test.rs"]
mod tests;
