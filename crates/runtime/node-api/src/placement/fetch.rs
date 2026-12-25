//! What a placed start needs and the node does not hold: a registered template or the closure of
//! a published checkpoint, of an origin, and the network policies it names, of the cell. It is
//! fetched while the start holds no worker and no place of the starts lane, so a source that
//! stalls stops no other start.
//!
//! The starts of one template share one pull, waiting for it with no thread each. The pull is
//! nobody's: it runs to its end within a budget of its own, whichever start gives up, and serves
//! the starts that come after. An origin's pulls take at most the node's places for them; a
//! start past those is busy at once, naming the origin.

use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_domain::BUSY_RETRY_AFTER_MS;
use agentrun_error::{ErrorExt, InternalCode, StatusCode as Closed};
use agentrun_identity::TenantId;
use agentrun_internal_api::models as internal;
use agentrun_launch::{PreAdmissionClass, Refusal, RefusalCode, RefusalSubject};
use agentrun_node::{Engine, EngineError, NetworkBinding, StartSource};
use agentrun_vmm_driver::Driver;
use ahash::AHashMap;
use parking_lot::Mutex;
use tokio::sync::{Semaphore, watch};

use crate::control::{registered_pull, resolve_published};
use crate::distribution::PULL_BUDGET;
use crate::error::NodeApiError;
use crate::server::Shared;
use crate::start::{Registered, WorkloadStart, ensure_policies, network_binding};

/// The checkpoints resolved and laid out at once, each on a blocking thread beside the lanes'.
const CHECKPOINTS: usize = 64;

/// How a fetch went; the starts of one template share the error of their pull.
type Fetched = Result<(), Arc<NodeApiError>>;

/// The fetches of the placed starts.
#[derive(Debug)]
pub(crate) struct Fetches {
    /// The pulls in flight, by template.
    flights: Mutex<AHashMap<String, watch::Receiver<Option<Fetched>>>>,
    /// The pulls of each origin.
    origins: Mutex<AHashMap<String, usize>>,
    /// The checkpoints resolved and laid out at once: a place is the thread's, which a start
    /// that gives up does not stop.
    checkpoints: Arc<Semaphore>,
}

/// One pull in flight, which ends when it is dropped.
struct Flight {
    fetches: Arc<Fetches>,
    template: String,
    origin: String,
    tell: watch::Sender<Option<Fetched>>,
}

impl Drop for Flight {
    fn drop(&mut self) {
        self.fetches.flights.lock().remove(&self.template);
        let mut origins = self.fetches.origins.lock();
        if let Some(pulls) = origins.get_mut(&self.origin) {
            *pulls -= 1;
            if *pulls == 0 {
                origins.remove(&self.origin);
            }
        }
    }
}

/// What a start lacks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Missing {
    /// The registered template it boots.
    Template,
    /// The published checkpoint it restores.
    Checkpoint,
}

/// What `start` lacks that is fetched before a worker runs it. A start that allows no served
/// root is none of a template the node lacks: its worker refuses it.
pub(super) fn missing<D: Driver + 'static>(
    engine: &Engine<D>,
    start: &WorkloadStart,
) -> Option<Missing> {
    match (&start.registered, &start.create.source) {
        (Some(Registered::Template(_)), StartSource::Template { reference })
            if start.options.roots.served && !engine.holds_template(reference) =>
        {
            Some(Missing::Template)
        }
        (Some(Registered::Snapshot(..)), StartSource::Checkpoint { artifact_id })
            if start.closure.is_none() && !engine.holds_artifact(artifact_id) =>
        {
            Some(Missing::Checkpoint)
        }
        _ => None,
    }
}

fn engine_error(error: EngineError) -> Arc<NodeApiError> {
    Arc::new(NodeApiError::from(error))
}

fn refused(refusal: Refusal) -> Arc<NodeApiError> {
    Arc::new(NodeApiError::from(EngineError::Refused {
        refusal,
        location: snafu::location!(),
    }))
}

fn of_origin(refusal: Refusal, origin: &str) -> Arc<NodeApiError> {
    refused(refusal.with_subject(RefusalSubject::Origin(origin.to_owned())))
}

impl Default for Fetches {
    fn default() -> Self {
        Fetches {
            flights: Mutex::default(),
            origins: Mutex::default(),
            checkpoints: Arc::new(Semaphore::new(CHECKPOINTS)),
        }
    }
}

impl Fetches {
    /// Waits for the pull of `template` in flight, or for the one `pull` runs now, where fewer
    /// than `places` pulls of `origin` run.
    async fn join(
        self: &Arc<Self>,
        template: &str,
        origin: &str,
        places: usize,
        pull: impl FnOnce() -> Result<(), NodeApiError> + Send + 'static,
    ) -> Fetched {
        let mut landed = {
            let mut flights = self.flights.lock();
            match flights.get(template) {
                Some(flight) => flight.clone(),
                None => {
                    let mut origins = self.origins.lock();
                    let pulls = origins.entry(origin.to_owned()).or_default();
                    if *pulls >= places.max(1) {
                        let refusal = Refusal::busy(
                            "every pull place of the origin is taken",
                            BUSY_RETRY_AFTER_MS,
                        );
                        return Err(of_origin(refusal, origin));
                    }
                    *pulls += 1;
                    let (tell, landed) = watch::channel(None);
                    flights.insert(template.to_owned(), landed.clone());
                    let flight = Flight {
                        fetches: Arc::clone(self),
                        template: template.to_owned(),
                        origin: origin.to_owned(),
                        tell,
                    };
                    tokio::task::spawn_blocking(move || {
                        let pulled = pull().map_err(Arc::new);
                        // The flight ends before its starts hear of it: one that comes after a
                        // failure pulls again.
                        let tell = flight.tell.clone();
                        drop(flight);
                        tell.send_replace(Some(pulled));
                    });
                    landed
                }
            }
        };
        match landed.wait_for(Option::is_some).await {
            Ok(outcome) => outcome.clone().unwrap_or(Ok(())),
            Err(_) => Err(of_origin(
                Refusal::new(RefusalCode::NodeFault, "the template's pull panicked"),
                origin,
            )),
        }
    }
}

/// Fetches what `start` is `missing`, within `left`.
pub(super) async fn fetch<D: Driver + 'static>(
    shared: &Arc<Shared<D>>,
    start: &mut WorkloadStart,
    missing: Missing,
    left: Duration,
) -> Fetched {
    let fetched = async {
        match missing {
            Missing::Template => boot(shared, start).await,
            Missing::Checkpoint => checkpoint(shared, start, left).await,
        }
    };
    tokio::time::timeout(left, fetched)
        .await
        .unwrap_or_else(|_| {
            Err(refused(Refusal::classify(
                PreAdmissionClass::Expired,
                "the create's deadline passed while it waited for its origin",
            )))
        })
}

/// The binding of `network`, once the policies it names are read of the cell, within `left`. A
/// cell that does not answer is a fault of that path for the tenant, not of the node.
pub(super) async fn network<D: Driver + 'static>(
    shared: &Shared<D>,
    tenant: &TenantId,
    network: &internal::NodeNetworkInput,
    left: Duration,
) -> Result<Option<NetworkBinding>, Arc<NodeApiError>> {
    let native = shared.settings.native();
    let sync = shared.settings.policy_sync.as_ref();
    let unanswered = |why: String| {
        let fault = Refusal::new(RefusalCode::NodeFault, why);
        refused(fault.with_subject(RefusalSubject::NetworkPolicy(tenant.to_string())))
    };
    let read = ensure_policies(&native, sync, tenant, network, left);
    match tokio::time::timeout(left, read).await {
        Ok(Ok(())) => network_binding(network, tenant, &native).map_err(Arc::new),
        Ok(Err(error)) if network_is_unavailable(&error) => Err(unanswered(error.to_string())),
        Ok(Err(error)) => Err(Arc::new(error)),
        Err(_) => Err(unanswered(format!(
            "the policies of tenant {tenant} were not read within the create's budget"
        ))),
    }
}

fn network_is_unavailable(error: &NodeApiError) -> bool {
    error.status_code() == Closed::Internal(InternalCode::NetworkUnavailable)
}

async fn boot<D: Driver + 'static>(shared: &Arc<Shared<D>>, start: &WorkloadStart) -> Fetched {
    let Some(Registered::Template(template)) = &start.registered else {
        return Ok(());
    };
    let template = template.clone();
    let (reference, origin) = (template.artifact_id.clone(), template.origin.clone());
    shared.engine.check_origin(&origin).map_err(engine_error)?;
    let task = Arc::clone(shared);
    let pull = move || {
        let resolver = task.settings.resolver.as_deref();
        let (engine, reference) = (&task.engine, &template.artifact_id);
        match registered_pull(engine, resolver, &template, reference, PULL_BUDGET)? {
            Some(pull) => Ok(engine.pull_for_restore(&pull, PULL_BUDGET)?),
            None => Ok(()),
        }
    };
    let places = shared.engine.settings().template_pulls;
    let fetches = &shared.placement.fetches;
    fetches.join(&reference, &origin, places, pull).await
}

/// Runs `work` for a checkpoint on a blocking thread, within the node's places for them.
async fn blocking<T: Send + 'static>(
    fetches: &Fetches,
    work: impl FnOnce() -> Result<T, NodeApiError> + Send + 'static,
) -> Result<T, Arc<NodeApiError>> {
    let place = Arc::clone(&fetches.checkpoints).acquire_owned().await;
    let ran = tokio::task::spawn_blocking(move || {
        let _place = place;
        work()
    });
    ran.await
        .map_err(|_| {
            refused(Refusal::new(
                RefusalCode::NodeFault,
                "fetching the checkpoint panicked",
            ))
        })?
        .map_err(Arc::new)
}

/// Resolves the checkpoint `start` restores, then lays its closure out beside the pull of its
/// template, which reads nothing of it.
async fn checkpoint<D: Driver + 'static>(
    shared: &Arc<Shared<D>>,
    start: &mut WorkloadStart,
    left: Duration,
) -> Fetched {
    let Some(Registered::Snapshot(source, template)) = &start.registered else {
        return Ok(());
    };
    let started = Instant::now();
    if let Some(template) = template {
        let origin = &template.origin;
        shared.engine.check_origin(origin).map_err(engine_error)?;
    }
    let fetches = &shared.placement.fetches;
    let (source, template) = (source.clone(), template.clone());
    let (mut create, options) = (start.create.clone(), start.options.clone());
    let roots = options.roots;
    let task = Arc::clone(shared);
    let asked = create.clone();
    let resolve = move || {
        let resolver = task.settings.resolver.as_deref();
        let template = template.as_deref();
        resolve_published(
            &task.engine,
            resolver,
            &source,
            template,
            &asked,
            &options,
            left,
        )
    };
    let (mut closure, pull) = blocking(fetches, resolve).await?;
    create.budget = left.saturating_sub(started.elapsed());
    let task = Arc::clone(shared);
    let (remote, disks) = (closure.remote.clone(), closure.disks.clone());
    let lay_out = blocking(fetches, move || {
        let cancel = agentrun_node::subsystems::CancelFlag::new();
        Ok(task
            .engine
            .fetch_unheld(&create, &remote, &disks, roots, &cancel)?)
    });
    let pulled = async {
        let Some(pull) = pull else {
            return Ok(());
        };
        let (reference, origin) = (pull.template.reference.clone(), pull.origin.clone());
        let task = Arc::clone(shared);
        let pull = move || Ok(task.engine.pull_for_restore(&pull, PULL_BUDGET)?);
        let places = shared.engine.settings().template_pulls;
        fetches.join(&reference, &origin, places, pull).await
    };
    let (held, ()) = tokio::try_join!(lay_out, pulled)?;
    closure.held = held.map(Arc::new);
    start.closure = Some(closure);
    Ok(())
}

#[cfg(test)]
#[path = "fetch.test.rs"]
mod tests;
