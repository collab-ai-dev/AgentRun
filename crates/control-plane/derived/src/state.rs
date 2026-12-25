//! The derived state one process holds: its local view of the directory, the directory writer and
//! the deadline mirror over one backend. A loss of any of it costs availability or freshness, and
//! never decides ownership, termination or authorization.

use std::sync::Arc;
use std::time::Duration;

use agentrun_identity::SandboxId;

use crate::backend::DerivedBackend;
use crate::config::DerivedConfig;
use crate::deadlines::DeadlineMirror;
use crate::directory::{Answer, Change, Entry, Owner, Version};
use crate::error::Result;
use crate::local_view::{LocalView, Write};
use crate::metrics::{DERIVED_METRICS, HintSourceLabel};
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

    /// Says that the API server `replica` lives, or with `stays` false that it leaves, and counts
    /// the replicas that said so within `alive`.
    pub async fn beat(&self, replica: &str, stays: bool, alive: Duration) -> Result<u32> {
        let alive_ms = i64::try_from(alive.as_millis()).unwrap_or(i64::MAX);
        self.backend
            .beat(&self.config.replicas_key(), replica, stays, alive_ms)
            .await
    }

    /// Tells the other processes that the template generation reached `revision` of the history
    /// `epoch`; whether it was news to the store.
    pub async fn announce_generation(&self, epoch: &str, revision: u64) -> Result<bool> {
        let key = self.config.generation_key();
        self.backend.announce(&key, epoch, revision).await
    }

    /// Calls `heard` with the template generation the store keeps and with each one announced from
    /// then on, as `<epoch>.<revision>`; answers when the subscription ends.
    pub async fn hear_generations(&self, heard: &(dyn Fn(&str) + Send + Sync)) -> Result<()> {
        self.backend
            .hear(&self.config.generation_key(), heard)
            .await
    }

    /// Whether other processes read the store of this state.
    pub fn is_shared(&self) -> bool {
        self.backend.is_shared()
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

    /// Looks a sandbox up: the local view, then the shared directory. `known` says whether an owner
    /// is a node the caller may ask. A local row of one that is not hides no newer shared one: it
    /// leaves the local view, and only that, because the caller may merely be behind. A shared
    /// entry of one that is not is no hint and is not kept. A shared read that fails is skipped,
    /// and resolution goes on to the tag node. Only a routable entry is a hint.
    pub async fn lookup(&self, sandbox: &SandboxId, known: impl Fn(&Owner) -> bool) -> Hint {
        let snapshot = self.view.snapshot();
        if let Some(held) = snapshot.find(sandbox) {
            if known(held.owner()) {
                return if held.routable() {
                    Hint::Local(held.entry())
                } else {
                    Hint::None
                };
            }
            unusable(HintSourceLabel::Local);
            self.view.write(&[Write {
                sandbox: *sandbox,
                owner: held.owner(),
                tenancy: held.tenancy(),
                seq: held.seq(),
                put: None,
            }]);
        }
        drop(snapshot);
        if !self.backend.is_shared() {
            return Hint::None;
        }
        let sandbox_id = &sandbox.to_string();
        let key = self.config.sandbox_key(sandbox_id);
        match self.backend.read(&key, sandbox_id).await {
            Ok(Some(entry)) if !known(&entry.version.owner) => {
                unusable(HintSourceLabel::Shared);
                Hint::None
            }
            Ok(Some(entry)) if entry.routable() => {
                self.view
                    .apply(std::slice::from_ref(&Change::Publish(entry.clone())));
                Hint::Shared(entry)
            }
            _ => Hint::None,
        }
    }
}

fn unusable(source: HintSourceLabel) {
    DERIVED_METRICS
        .directory_hints_unusable_total
        .with(source)
        .inc();
}

#[cfg(test)]
#[path = "state.test.rs"]
mod tests;
