//! The remote process's side of a publication job: each step run under the job's fence, its
//! outcome recorded before it answers.
//!
//! - A request for the step already running (same fence, same step) attaches to it.
//! - A request below the fence is refused; one above it stops the running step first.
//! - A request whose fence and step match the recorded outcome is answered that outcome, so a
//!   lost answer costs nothing and an outcome reached while the control process was down is not
//!   lost.
//! - A restart loses the step in flight; the job issues it again, and the step resumes from what
//!   the store and the journal kept.
//!
//! A running handoff's `round` and `stop` steps belong to no job: each runs at once, outside any
//! fence, and keeps no record. What they encode is named by its content, so the same step asked
//! again answers the same chain. A cancel of the checkpoint ends it as it ends a job's step.
//!
//! **What a stop leaves.** A step that is stopped ends the transfers on its way and names the
//! uploads that they left open. The step that takes its place goes on with them; a cancel aborts
//! them, once the step has ended.
//!
//! **Where a step runs.** A handoff's steps run on the runtime they are asked on, at most
//! [`HANDOFF_STEPS`] at once, and what they encode is compressed on the threads of a pool: a
//! stopped guest waits for them. Its rounds take at most [`ROUNDS_AT_ONCE`] of those places,
//! since the guest runs meanwhile, so no stop waits for the round of another guest. Every other
//! step runs on the background runtime and compresses on its own thread.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::Duration;

use agentrun_identity::ArtifactId;
use agentrun_layer_codec::FramePool;
use parking_lot::Mutex;
use snafu::ResultExt;
use tokio::runtime::Handle;
use tokio::sync::{Semaphore, watch};

use crate::encode::encode;
use crate::error::{FencedSnafu, PublicationError, Result, StoppedSnafu, TaskSnafu};
use crate::journal::StepJournal;
use crate::metrics::METRICS;
use crate::record::{PublicationOutcome, PublicationStep, StepClass, StepKind, StepRecord};
use crate::send::{SendContext, SendFailed, give_up, hold_for_peers, send};
use crate::stop::Stop;
use crate::store::PublicationStore;
use crate::target::{CopyRegistry, PublicationOrigin};

/// How long a cancel waits for the running step before it answers a retryable refusal.
pub const CANCEL_WAIT: Duration = Duration::from_secs(20);

/// The steps of handoffs that run at once.
pub const HANDOFF_STEPS: usize = 4;
/// The rounds of running handoffs among them.
pub const ROUNDS_AT_ONCE: usize = 2;

const _: () = assert!(ROUNDS_AT_ONCE < HANDOFF_STEPS, "a stop finds a place");

/// What a publisher runs its steps on.
#[derive(Clone, Debug, Default)]
pub struct StepLanes {
    /// The runtime of every step but a handoff's; none leaves them on the one they are asked on.
    pub background: Option<Handle>,
    /// The threads that compress what a handoff's steps encode; none leaves it to each step.
    pub frames: Option<Arc<FramePool>>,
}

struct Running {
    id: u64,
    fence: u64,
    kind: StepKind,
    stop: Stop,
    done: watch::Receiver<Option<StepRecord>>,
}

struct Inner<O, R> {
    store: PublicationStore,
    /// The store as a handoff's steps write to it.
    handoffs: PublicationStore,
    background: Option<Handle>,
    handoff_steps: Arc<Semaphore>,
    rounds: Arc<Semaphore>,
    journal: StepJournal,
    origin: Arc<O>,
    registry: R,
    producer: String,
    running: Mutex<HashMap<ArtifactId, Running>>,
    /// The rounds and stops of running handoffs that are encoded now.
    generations: Mutex<Vec<(u64, ArtifactId, Stop)>>,
    next_id: Mutex<u64>,
}

/// Runs publication steps for one remote process. Clones share the running steps.
pub struct Publisher<O, R> {
    inner: Arc<Inner<O, R>>,
}

impl<O, R> Clone for Publisher<O, R> {
    fn clone(&self) -> Self {
        Publisher {
            inner: Arc::clone(&self.inner),
        }
    }
}

impl<O, R> std::fmt::Debug for Publisher<O, R> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Publisher")
            .field("store", &self.inner.store.root())
            .field("journal", &self.inner.journal.dir())
            .finish_non_exhaustive()
    }
}

enum Next {
    Attach(watch::Receiver<Option<StepRecord>>),
    Supersede(watch::Receiver<Option<StepRecord>>),
    Run(
        u64,
        Stop,
        watch::Sender<Option<StepRecord>>,
        BTreeMap<String, String>,
    ),
    Replay(StepRecord),
}

impl<O: PublicationOrigin, R: CopyRegistry> Publisher<O, R> {
    /// A publisher over `store` and `journal`, storing into `origin` and asking `registry` which
    /// copies are present; chain documents name `producer`. Its steps run on `lanes`.
    pub fn new(
        store: PublicationStore,
        journal: StepJournal,
        origin: Arc<O>,
        registry: R,
        producer: &str,
        lanes: StepLanes,
    ) -> Self {
        let handoffs = lanes
            .frames
            .as_ref()
            .map_or_else(|| store.clone(), |frames| store.compressing_on(frames));
        Publisher {
            inner: Arc::new(Inner {
                store,
                handoffs,
                background: lanes.background,
                handoff_steps: Arc::new(Semaphore::new(HANDOFF_STEPS)),
                rounds: Arc::new(Semaphore::new(ROUNDS_AT_ONCE)),
                journal,
                origin,
                registry,
                producer: producer.to_owned(),
                running: Mutex::new(HashMap::new()),
                generations: Mutex::new(Vec::new()),
                next_id: Mutex::new(0),
            }),
        }
    }

    /// The publication store.
    pub fn store(&self) -> &PublicationStore {
        &self.inner.store
    }

    /// The journal.
    pub fn journal(&self) -> &StepJournal {
        &self.inner.journal
    }

    /// Carries out `step` under `fence` and answers its recorded outcome.
    pub async fn publish(&self, fence: u64, mut step: PublicationStep) -> Result<StepRecord> {
        let artifact = step.artifact_id();
        let kind = step.kind();
        if matches!(kind, StepKind::Round | StepKind::Stop) {
            return self.generation(fence, step).await;
        }
        loop {
            match self.next(artifact, fence, kind)? {
                Next::Attach(done) => return wait(done).await,
                Next::Supersede(done) => {
                    // The running step was told to stop; its end frees the artifact.
                    let _ = wait(done).await;
                }
                Next::Replay(record) => {
                    METRICS.outcomes_replayed_total.inc();
                    return Ok(record);
                }
                Next::Run(id, stop, done, left) => {
                    let receiver = done.subscribe();
                    if let PublicationStep::Send(order) = &mut step {
                        for (key, upload) in left {
                            order.uploads.entry(key).or_insert(upload);
                        }
                    }
                    let this = self.clone();
                    let background = (self.inner.background.as_ref())
                        .filter(|_| step.class() == StepClass::Background);
                    let step = async move {
                        let record = this.run(fence, step, stop).await;
                        done.send_replace(Some(record));
                        let mut running = this.inner.running.lock();
                        if running.get(&artifact).is_some_and(|r| r.id == id) {
                            running.remove(&artifact);
                        }
                    };
                    match background {
                        Some(background) => background.spawn(step),
                        None => tokio::spawn(step),
                    };
                    return wait(receiver).await;
                }
            }
        }
    }

    /// Runs `work` of a step of `class` on a blocking thread, a handoff's once one of its places
    /// is free, over the store that such a step writes to.
    async fn blocking<T: Send + 'static>(
        &self,
        class: StepClass,
        work: impl FnOnce(&Inner<O, R>, &PublicationStore) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let place = match class {
            // The places are never closed.
            StepClass::Handoff => (Arc::clone(&self.inner.handoff_steps).acquire_owned())
                .await
                .ok(),
            StepClass::Background => None,
        };
        let this = self.clone();
        tokio::task::spawn_blocking(move || {
            let _place = place;
            let store = match class {
                StepClass::Handoff => &this.inner.handoffs,
                StepClass::Background => &this.inner.store,
            };
            work(&this.inner, store)
        })
        .await
        .context(TaskSnafu)?
    }

    /// Runs a running handoff's `round` or `stop` step at once: no fence holds it and no record
    /// keeps its outcome.
    async fn generation(&self, fence: u64, step: PublicationStep) -> Result<StepRecord> {
        let kind = step.kind();
        let stop = Stop::new();
        let _running = GenerationRuns::new(&self.inner, step.artifact_id(), stop.clone());
        let _round = match kind {
            StepKind::Round => self.inner.rounds.acquire().await.ok(),
            _ => None,
        };
        let encoded = self.blocking(StepClass::Handoff, move |inner, store| {
            let producer = &inner.producer;
            stop.check()?;
            match step {
                PublicationStep::Round(order) => {
                    crate::rounds::encode_round(store, &order, producer, &stop).map(|round| {
                        PublicationOutcome::Generation {
                            memory_chain: round.memory_chain,
                            rootfs_chain: round.rootfs_chain,
                            rootfs_base: round.rootfs_base,
                        }
                    })
                }
                PublicationStep::Stop(order) => {
                    crate::rounds::encode_stop(store, &order, producer, &stop).map(|chain| {
                        PublicationOutcome::Generation {
                            memory_chain: chain,
                            rootfs_chain: None,
                            rootfs_base: None,
                        }
                    })
                }
                PublicationStep::Encode(_) | PublicationStep::Send(_) => {
                    crate::error::refused("a job's step run as a handoff's generation")
                }
            }
        });
        let outcome = match encoded.await {
            Ok(outcome) => outcome,
            Err(error) => failed(&error, BTreeMap::new()),
        };
        Ok(StepRecord {
            kind,
            fence,
            outcome,
        })
    }

    fn next(&self, artifact: ArtifactId, fence: u64, kind: StepKind) -> Result<Next> {
        let mut running = self.inner.running.lock();
        if let Some(current) = running.get(&artifact) {
            if current.fence == fence && current.kind == kind {
                return Ok(Next::Attach(current.done.clone()));
            }
            if current.fence >= fence {
                return FencedSnafu {
                    fence,
                    current: current.fence,
                }
                .fail();
            }
            current.stop.stop();
            return Ok(Next::Supersede(current.done.clone()));
        }
        // What a send before this one left open, whoever was told of it.
        let mut left = BTreeMap::new();
        if let Some(record) = self.inner.journal.read(&artifact)? {
            if record.fence > fence {
                return FencedSnafu {
                    fence,
                    current: record.fence,
                }
                .fail();
            }
            if record.fence == fence && record.kind == kind {
                return Ok(Next::Replay(record));
            }
            if let PublicationOutcome::Failed { open, .. } = record.outcome {
                left = open;
            }
        }
        let id = self.inner.next_id();
        let stop = Stop::new();
        let (sender, receiver) = watch::channel(None);
        running.insert(
            artifact,
            Running {
                id,
                fence,
                kind,
                stop: stop.clone(),
                done: receiver,
            },
        );
        Ok(Next::Run(id, stop, sender, left))
    }

    /// Runs the step and records its outcome; answers what it recorded.
    async fn run(&self, fence: u64, step: PublicationStep, stop: Stop) -> StepRecord {
        let artifact = step.artifact_id();
        let kind = step.kind();
        let outcome = match step {
            PublicationStep::Encode(order) => {
                let stop = stop.clone();
                let encoded = self.blocking(order.class, move |inner, store| {
                    encode(store, &order, &inner.producer, &stop)
                });
                match encoded.await {
                    Ok(encoded) => PublicationOutcome::Encoded {
                        content: encoded.content(),
                    },
                    Err(error) => failed(&error, BTreeMap::new()),
                }
            }
            PublicationStep::Send(order) if order.peers_only => {
                let held = self.blocking(StepClass::Handoff, move |inner, store| {
                    hold_for_peers(store, &inner.journal, &order)
                });
                match held.await {
                    Ok((root, objects)) => PublicationOutcome::Held {
                        root: root.to_string(),
                        objects,
                    },
                    Err(error) => failed(&error, BTreeMap::new()),
                }
            }
            PublicationStep::Send(order) => {
                let ctx = SendContext {
                    store: &self.inner.store,
                    journal: &self.inner.journal,
                    origin: &self.inner.origin,
                    registry: &self.inner.registry,
                    stop: &stop,
                };
                match send(&ctx, &order).await {
                    Ok(sent) => PublicationOutcome::Sent {
                        location: sent.location.to_string(),
                        objects: sent.objects,
                        sent_bytes: sent.sent_bytes,
                        present_bytes: sent.present_bytes,
                    },
                    Err(SendFailed { error, open }) => failed(&error, open),
                }
            }
            PublicationStep::Round(_) | PublicationStep::Stop(_) => failed(
                &crate::error::RefusedSnafu {
                    reason: "a handoff's generation run as a job's step",
                }
                .build(),
                BTreeMap::new(),
            ),
        };
        let record = StepRecord {
            kind,
            fence,
            outcome,
        };
        if let Err(error) = self.inner.journal.write(&artifact, &record) {
            tracing::warn!(%artifact, fence, %error, "a publication outcome could not be recorded");
            return StepRecord {
                kind,
                fence,
                outcome: failed(&error, BTreeMap::new()),
            };
        }
        record
    }

    /// Stops whatever step of `artifact`'s job runs under `fence` or below, waiting for it up to
    /// [`CANCEL_WAIT`], and aborts the uploads that it left open. The job ends with it: no send
    /// follows that its plan is kept for. A round or a stop of its handoff is told to stop and not
    /// waited for.
    pub async fn cancel(&self, artifact: ArtifactId, fence: u64) -> Result<()> {
        self.cancel_within(artifact, fence, CANCEL_WAIT).await?;
        self.inner.journal.forget_plan(&artifact)
    }

    /// [`Publisher::cancel`] with its wait given.
    pub async fn cancel_within(
        &self,
        artifact: ArtifactId,
        fence: u64,
        wait_for: Duration,
    ) -> Result<()> {
        for (_, of, stop) in self.inner.generations.lock().iter() {
            if *of == artifact {
                stop.stop();
            }
        }
        let done = {
            let running = self.inner.running.lock();
            match running.get(&artifact) {
                None => return Ok(()),
                Some(current) if current.fence > fence => {
                    return FencedSnafu {
                        fence,
                        current: current.fence,
                    }
                    .fail();
                }
                Some(current) => {
                    current.stop.stop();
                    current.done.clone()
                }
            }
        };
        // An upload is aborted only once nothing sends parts to it: the origin would keep a part
        // that came after its abort.
        let Ok(ended) = tokio::time::timeout(wait_for, wait(done)).await else {
            return StoppedSnafu.fail();
        };
        if let Ok(StepRecord {
            outcome: PublicationOutcome::Failed { open, .. },
            ..
        }) = ended
        {
            self.abort_uploads(&open).await;
        }
        Ok(())
    }

    /// Forgets the outcome of `artifact`'s last step: the control process recorded it.
    pub fn acknowledge(&self, artifact: ArtifactId, fence: u64) -> Result<()> {
        self.inner.journal.forget(&artifact, fence)
    }

    /// Releases what the job held of `artifact` once it ended: its laid-out closure, its record
    /// and its send's plan. The objects stay while anything names them.
    pub fn release(&self, artifact: ArtifactId) -> Result<()> {
        self.inner.journal.forget_plan(&artifact)?;
        self.inner.store.release(&artifact)
    }

    /// Gives up the uploads a job left open, by key; answers those that could not be aborted.
    pub async fn abort_uploads(
        &self,
        uploads: &BTreeMap<String, String>,
    ) -> BTreeMap<String, String> {
        give_up(self.inner.origin.as_ref(), uploads).await
    }
}

impl<O, R> Inner<O, R> {
    fn next_id(&self) -> u64 {
        let mut next = self.next_id.lock();
        *next += 1;
        *next
    }
}

/// A handoff's generation that is encoded, for as long as its step is asked.
struct GenerationRuns<'a, O, R> {
    inner: &'a Inner<O, R>,
    id: u64,
}

impl<'a, O, R> GenerationRuns<'a, O, R> {
    fn new(inner: &'a Inner<O, R>, artifact: ArtifactId, stop: Stop) -> Self {
        let id = inner.next_id();
        inner.generations.lock().push((id, artifact, stop));
        GenerationRuns { inner, id }
    }
}

impl<O, R> Drop for GenerationRuns<'_, O, R> {
    fn drop(&mut self) {
        self.inner
            .generations
            .lock()
            .retain(|(id, ..)| *id != self.id);
    }
}

fn failed(error: &PublicationError, open: BTreeMap<String, String>) -> PublicationOutcome {
    METRICS.steps_failed_total.inc();
    if matches!(error, PublicationError::Gone { .. }) {
        return PublicationOutcome::Gone;
    }
    if let PublicationError::Unreferenced { names, .. } = error {
        return PublicationOutcome::Unreferenced {
            names: names.clone(),
        };
    }
    PublicationOutcome::failed(error, open)
}

async fn wait(mut done: watch::Receiver<Option<StepRecord>>) -> Result<StepRecord> {
    loop {
        if let Some(record) = done.borrow_and_update().clone() {
            return Ok(record);
        }
        if done.changed().await.is_err() {
            // The step's task ended without an answer: it was lost with its runtime.
            return StoppedSnafu.fail();
        }
    }
}

#[cfg(test)]
#[path = "runner.test.rs"]
mod tests;
