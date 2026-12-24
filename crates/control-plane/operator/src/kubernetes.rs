//! The Kubernetes side: status and finalizer writes over `kube`, and the controllers that run each
//! resource's reconcile at the rate its outcome asks for.

use std::fmt;
use std::future::Future;
use std::hash::{BuildHasher, RandomState};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use k8s_openapi::api::core::v1::ObjectReference;
use kube::Client;
use kube::api::{Api, Patch, PatchParams};
use kube::runtime::controller::{self, Action, Controller};
use kube::runtime::events::{Event, EventType, Recorder, Reporter};
use kube::runtime::reflector::Store;
use kube::runtime::watcher;
use serde::Serialize;
use serde_json::{Value, json};
use snafu::ResultExt;
use tokio::sync::watch;
use tokio_stream::StreamExt;

use crate::api::SandboxApi;
use crate::crd::{Sandbox, SandboxBatch};
use crate::error::{EncodeSnafu, KubeSnafu, OperatorError, Result};
use crate::metrics::{
    Kind, METRICS, OperatorMetrics, PassLabels, PassResult, ReadyLabel, ResourceLabels,
};
use crate::reconcile::{Operator, Outcome, Owned, Place, Reason, STABLE, Writer};

/// The field manager of every write.
pub const MANAGER: &str = "agentrun-operator";

/// The wait after an error the reconcile could not judge (a Kubernetes or finalizer error).
pub const ERROR_REQUEUE: Duration = Duration::from_secs(10);

/// The wait after a write to a copy that was out of date: the newer one comes by itself.
const CONFLICT_REQUEUE: Duration = Duration::from_secs(1);

/// The passes at once: a create holds one for as long as its guest starts.
const SANDBOX_PASSES: u16 = 256;
const BATCH_PASSES: u16 = 32;

/// Between two counts of the resources.
const COUNT_EVERY: Duration = Duration::from_secs(5);

/// The operator does its work while passes end at least this often: a resource at rest is looked at
/// once a minute, and the longest pass waits for a guest's start.
const STUCK_AFTER: Duration = Duration::from_secs(300);

/// The largest note of an event that Kubernetes takes.
const NOTE_BYTES: usize = 1_024;

/// Writes through the Kubernetes API.
#[derive(Clone)]
pub struct KubeWriter {
    client: Client,
    events: Recorder,
}

impl fmt::Debug for KubeWriter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("KubeWriter")
    }
}

impl KubeWriter {
    /// Writes over `client`; the events name `instance`.
    pub fn new(client: Client, instance: Option<String>) -> Self {
        let reporter = Reporter {
            controller: MANAGER.to_owned(),
            instance,
        };
        KubeWriter {
            events: Recorder::new(client.clone(), reporter),
            client,
        }
    }
}

/// The patch that makes `next` of `was`: a member that `next` leaves out is taken away.
pub(crate) fn patch_of<S: Serialize>(was: &S, next: &S) -> Result<Value> {
    fn take_away(was: &Value, next: &mut Value) {
        let (Some(was), Some(next)) = (was.as_object(), next.as_object_mut()) else {
            return;
        };
        for (name, before) in was {
            match next.get_mut(name) {
                Some(member) => take_away(before, member),
                None => {
                    next.insert(name.clone(), Value::Null);
                }
            }
        }
    }
    let encode = |status: &S| {
        serde_json::to_value(status).map_err(|e| {
            let reason = e.to_string();
            EncodeSnafu { reason }.build()
        })
    };
    let mut patch = encode(next)?;
    take_away(&encode(was)?, &mut patch);
    Ok(patch)
}

impl Writer for KubeWriter {
    async fn status<K: Owned>(
        &self,
        place: &Place,
        was: &K::Status,
        status: &K::Status,
        version: Option<&str>,
    ) -> Result<Option<String>> {
        let api: Api<K> = Api::namespaced(self.client.clone(), &place.namespace);
        let mut body = json!({ "status": patch_of(was, status)? });
        if let Some(version) = version {
            body["metadata"] = json!({ "resourceVersion": version });
        }
        let made = api
            .patch_status(
                &place.name,
                &PatchParams::apply(MANAGER),
                &Patch::Merge(body),
            )
            .await
            .context(KubeSnafu {
                what: "a resource's status",
            })?;
        Ok(made.meta().resource_version.clone())
    }

    async fn finalizers<K: Owned>(
        &self,
        place: &Place,
        finalizers: &[String],
        version: Option<&str>,
    ) -> Result<Option<String>> {
        let api: Api<K> = Api::namespaced(self.client.clone(), &place.namespace);
        let mut metadata = json!({ "finalizers": finalizers });
        if let Some(version) = version {
            metadata["resourceVersion"] = json!(version);
        }
        let made = api
            .patch(
                &place.name,
                &PatchParams::apply(MANAGER),
                &Patch::Merge(json!({ "metadata": metadata })),
            )
            .await
            .context(KubeSnafu {
                what: "a resource's finalizers",
            })?;
        Ok(made.meta().resource_version.clone())
    }

    async fn tell<K: Owned>(&self, place: &Place, reason: Reason, mut note: String) {
        tracing::warn!(namespace = %place.namespace, name = %place.name, reason = reason.as_str(), "{note}");
        note.truncate(note.floor_char_boundary(NOTE_BYTES));
        let event = Event {
            type_: EventType::Normal,
            reason: reason.as_str().to_owned(),
            note: Some(note),
            action: "End".to_owned(),
            secondary: None,
        };
        let about = ObjectReference {
            api_version: Some(K::api_version(&()).into_owned()),
            kind: Some(K::kind(&()).into_owned()),
            namespace: Some(place.namespace.clone()),
            name: Some(place.name.clone()),
            uid: Some(place.uid.clone()),
            ..ObjectReference::default()
        };
        if let Err(error) = self.events.publish(&event, &about).await {
            tracing::warn!(%error, "an event was not written");
        }
    }
}

/// Whether the operator does its work, for its readiness.
#[derive(Debug)]
pub struct Health {
    started: Instant,
    /// When a pass last ended, in milliseconds since the start.
    last_pass: AtomicU64,
    /// The resources there, and `u64::MAX` before they were read.
    resources: AtomicU64,
}

impl Default for Health {
    fn default() -> Self {
        Health {
            started: Instant::now(),
            last_pass: AtomicU64::new(0),
            resources: AtomicU64::new(u64::MAX),
        }
    }
}

impl Health {
    fn passed(&self) {
        let now = u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX);
        self.last_pass.store(now, Ordering::Relaxed);
    }

    /// Ready once the resources were read, while passes over them end.
    pub fn ready(&self) -> std::result::Result<(), &'static str> {
        self.ready_at(self.started.elapsed())
    }

    fn ready_at(&self, now: Duration) -> std::result::Result<(), &'static str> {
        let last = Duration::from_millis(self.last_pass.load(Ordering::Relaxed));
        match self.resources.load(Ordering::Relaxed) {
            u64::MAX => Err("the resources were not read yet"),
            0 => Ok(()),
            _ if now.saturating_sub(last) > STUCK_AFTER => {
                Err("no reconcile has ended for five minutes")
            }
            _ => Ok(()),
        }
    }
}

/// What every reconcile shares.
struct Shared<A> {
    operator: Operator<A, KubeWriter>,
    health: Arc<Health>,
}

/// A wait of `base` up to a tenth longer or shorter, so that the resources of one moment spread.
fn spread(base: Duration) -> Duration {
    // Each state of the standard hasher has a key of its own, which is all the chance this needs.
    let part = RandomState::new().hash_one(()) % 201;
    base * (900 + u32::try_from(part).unwrap_or(0)) / 1_000
}

fn action(outcome: Outcome) -> Action {
    match outcome.wait() {
        Some(wait) if wait >= STABLE => Action::requeue(spread(wait)),
        Some(wait) => Action::requeue(wait),
        None => Action::await_change(),
    }
}

fn label(outcome: Outcome) -> PassResult {
    match outcome {
        Outcome::Settled => PassResult::Settled,
        Outcome::Changing(_) => PassResult::Changing,
        Outcome::Refused(_) => PassResult::Refused,
        Outcome::Unknown(_) => PassResult::Unknown,
        Outcome::Ended | Outcome::Released => PassResult::Ended,
    }
}

fn is_conflict(error: &OperatorError) -> bool {
    let OperatorError::Kube { error, .. } = error else {
        return false;
    };
    matches!(error, kube::Error::Api(status) if status.is_conflict())
}

fn on_error<K, A>(_: Arc<K>, error: &OperatorError, _: Arc<Shared<A>>) -> Action {
    if is_conflict(error) {
        tracing::debug!(%error, "a reconcile read an old copy");
        return Action::requeue(CONFLICT_REQUEUE);
    }
    tracing::warn!(%error, "a reconcile failed");
    Action::requeue(ERROR_REQUEUE)
}

/// Runs one pass, and counts it.
async fn counted<A>(
    shared: &Shared<A>,
    resource: Kind,
    pass: impl Future<Output = Result<Outcome>>,
) -> Result<Action> {
    let done = pass.await;
    let result = done.as_ref().map_or(PassResult::Failed, |o| label(*o));
    METRICS
        .reconciles_total
        .with(PassLabels { resource, result })
        .inc();
    shared.health.passed();
    done.map(action)
}

async fn drain<T, E: fmt::Display>(
    stream: impl tokio_stream::Stream<Item = std::result::Result<T, E>>,
    what: &'static str,
) {
    let mut stream = std::pin::pin!(stream);
    while let Some(result) = stream.next().await {
        if let Err(error) = result {
            tracing::debug!(error = %error, what, "a reconcile did not run");
        }
    }
}

/// The resources of one kind, by their `Ready` condition.
fn count<K: Owned>(store: &Store<K>, metrics: &OperatorMetrics) -> u64 {
    let mut counts = [0i64; 4];
    let state = store.state();
    for resource in &state {
        let mut status = resource.status().cloned().unwrap_or_default();
        let (_, conditions) = K::heard(&mut status);
        let ready = conditions.iter().find(|c| c.type_ == "Ready");
        let at = match ready.map(|c| c.status.as_str()) {
            Some("True") => 0,
            Some("False") => 1,
            Some(_) => 2,
            None => 3,
        };
        counts[at] += 1;
    }
    let labels = [
        ReadyLabel::True,
        ReadyLabel::False,
        ReadyLabel::Unknown,
        ReadyLabel::Unset,
    ];
    for (ready, count) in labels.into_iter().zip(counts) {
        let resource = K::KIND;
        metrics
            .resources
            .with(ResourceLabels { resource, ready })
            .set(count);
    }
    u64::try_from(state.len()).unwrap_or(u64::MAX - 1)
}

/// Runs both controllers over `namespace` until `stop` says so, then lets the passes on their way
/// end.
pub async fn run<A: SandboxApi>(
    client: Client,
    namespace: &str,
    operator: Operator<A, KubeWriter>,
    health: Arc<Health>,
    stop: watch::Receiver<bool>,
) {
    let shared = Arc::new(Shared {
        operator,
        health: Arc::clone(&health),
    });
    let stopped = |mut stop: watch::Receiver<bool>| async move {
        let _ = stop.wait_for(|told| *told).await;
    };
    let config = |passes| controller::Config::default().concurrency(passes);
    let sandboxes: Api<Sandbox> = Api::namespaced(client.clone(), namespace);
    let batches: Api<SandboxBatch> = Api::namespaced(client, namespace);
    let sandboxes = Controller::new(sandboxes, watcher::Config::default())
        .with_config(config(SANDBOX_PASSES))
        .graceful_shutdown_on(stopped(stop.clone()));
    let batches = Controller::new(batches, watcher::Config::default())
        .with_config(config(BATCH_PASSES))
        .graceful_shutdown_on(stopped(stop.clone()));

    let (sandbox_store, batch_store) = (sandboxes.store(), batches.store());
    let counting = async move {
        // Both fail only once the controllers are gone.
        let _ = sandbox_store.wait_until_ready().await;
        let _ = batch_store.wait_until_ready().await;
        // From here on a pass has to end now and then.
        health.passed();
        loop {
            let there = count(&sandbox_store, &METRICS) + count(&batch_store, &METRICS);
            health.resources.store(there, Ordering::Relaxed);
            tokio::time::sleep(COUNT_EVERY).await;
        }
    };
    let sandbox_loop = sandboxes.run(
        |obj: Arc<Sandbox>, ctx: Arc<Shared<A>>| async move {
            counted(&ctx, Kind::Sandbox, ctx.operator.sandbox(&obj)).await
        },
        on_error,
        Arc::clone(&shared),
    );
    let batch_loop = batches.run(
        |obj: Arc<SandboxBatch>, ctx: Arc<Shared<A>>| async move {
            counted(&ctx, Kind::Batch, ctx.operator.batch(&obj)).await
        },
        on_error,
        shared,
    );
    let work = async { tokio::join!(drain(sandbox_loop, "sandbox"), drain(batch_loop, "batch")) };
    tokio::select! {
        _ = work => {}
        () = counting => {}
    }
}

#[cfg(test)]
#[path = "kubernetes.test.rs"]
mod tests;
