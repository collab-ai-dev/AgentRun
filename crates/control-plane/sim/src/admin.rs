//! The admin worker of a run: the production worker (its tenure claims, operation
//! reconciliation, master round and warm controller) over in-process ports. Its store calls run
//! the store's logic at once; its calls to nodes and API servers, and its probes, wait on
//! [`Slot`]s the simulation answers after the call's simulated delay, so a probe of a silent node
//! waits its whole timeout in simulated time.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use agentrun_cp_admin::CallError;
use agentrun_cp_admin::CallResult;
use agentrun_cp_admin::api::{MigratorApi, WarmApi};
use agentrun_cp_admin::config::Settings;
use agentrun_cp_admin::context::{Context, Ports};
use agentrun_cp_admin::directory::DirectoryReader;
use agentrun_cp_admin::facts::{
    Dialled, Drain, FactView, NodeIdentity, NodeView, Probe, RosterSandbox, WarmHolding,
};
use agentrun_cp_admin::metrics::METRICS;
use agentrun_cp_admin::nodes::{EncodedPush, NodeApi, NodeTarget};
use agentrun_cp_admin::registry::RegistryFeed;
use agentrun_cp_admin::tenure::{Held, Tenure};
use agentrun_cp_admin::worker::Worker;
use agentrun_cp_derived::{DeadlineMirror, DerivedConfig, QuotaCounter};
use agentrun_identity::ProcessEpoch;
use agentrun_internal_api::models::{
    InternalErrorCode, MigrationRequest, MigrationView, NodeArtifactReleaseRequest,
    NodeArtifactReleaseResult, NodeCancelCreateAnswer, NodeCancelCreateRequest, NodeContactQuery,
    NodeForkSourceRequest, NodeMaterializeRequest, NodeMaterializeResult, NodeOperationAccepted,
    NodeOperationDisposition, NodePublicationRequest, NodePublicationStatus, NodeRecord,
    NodeRestoreAttempt, NodeRestoreFence, NodeRestoreFenceAnswer, NodeRestoreStatus,
    NodeTemplatePrepareRequest, NodeToolkitBuild, NodeToolkitBuildRequest, NodesHeard,
    TemplateTargetAck, TemplateTargetPush, WarmCreateRequest, WarmCreated, WarmResolution,
    WarmResolveRequest, WarmStockKillRequest, WarmStockKilled, WarmStockList, WarmStockListRequest,
};
use parking_lot::Mutex;
use snafu::ResultExt;

use crate::derived::SimDerived;
use crate::error::{DerivedSnafu, Result};
use crate::exec::{Executor, Slot};
use crate::quota::{QuotaLog, SimQuotaSink};
use crate::store::SimStore;
use crate::time::SimClock;

/// A call the admin worker made that the simulation answers.
#[derive(Debug)]
pub enum AdminRequest {
    /// A probe on a held stream.
    Probe {
        /// The incarnation.
        node: NodeIdentity,
        /// How long it waits for a frame.
        timeout: Duration,
        /// Its answer.
        slot: Slot<Probe>,
    },
    /// A dial of a node that has no stream.
    Dial {
        /// The incarnation.
        node: NodeIdentity,
        /// How long it waits.
        within: Duration,
        /// What it found.
        slot: Slot<Dialled>,
    },
    /// The question to every API server when it heard some nodes.
    Heard {
        /// The incarnations.
        query: NodeContactQuery,
        /// How long it waits.
        within: Duration,
        /// Each server's answer.
        slot: Slot<Vec<CallResult<NodesHeard>>>,
    },
    /// A template target push.
    PushTargets {
        /// The node.
        node: NodeTarget,
        /// The push.
        push: Box<TemplateTargetPush>,
        /// Its answer.
        slot: Slot<CallResult<TemplateTargetAck>>,
    },
    /// The cancel of an unborn create.
    CancelCreate {
        /// The node.
        node: NodeTarget,
        /// The sandbox.
        sandbox_id: String,
        /// Its answer.
        slot: Slot<CallResult<NodeCancelCreateAnswer>>,
    },
    /// A warm profile's resolution.
    WarmResolve {
        /// The request.
        request: WarmResolveRequest,
        /// Its answer.
        slot: Slot<CallResult<WarmResolution>>,
    },
    /// A warm stock create.
    WarmCreate {
        /// The request.
        request: WarmCreateRequest,
        /// Its answer.
        slot: Slot<CallResult<WarmCreated>>,
    },
    /// A warm stock listing.
    WarmList {
        /// The request.
        request: WarmStockListRequest,
        /// Its answer.
        slot: Slot<CallResult<WarmStockList>>,
    },
    /// A warm stock kill.
    WarmKill {
        /// The request.
        request: WarmStockKillRequest,
        /// Its answer.
        slot: Slot<CallResult<WarmStockKilled>>,
    },
}

/// The calls one admin process has made and the simulation has not taken yet. Cloning shares it.
#[derive(Clone, Debug, Default)]
pub struct AdminIo {
    requests: Arc<Mutex<Vec<AdminRequest>>>,
}

impl AdminIo {
    fn push(&self, request: AdminRequest) {
        self.requests.lock().push(request);
    }

    /// Takes every call made since the last take, in the order they were made.
    pub fn take(&self) -> Vec<AdminRequest> {
        std::mem::take(&mut *self.requests.lock())
    }
}

/// One frame a node's fact stream delivered to an admin process.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StreamFrame {
    /// When it arrived.
    pub at_ms: i64,
    /// The node's roster.
    pub roster: Vec<RosterSandbox>,
    /// Its idle warm stock.
    pub warm: Vec<WarmHolding>,
    /// Its drain.
    pub drain: Drain,
    /// Its beat, in milliseconds.
    pub beat_ms: i64,
}

/// The stream of one watched incarnation.
#[derive(Debug)]
struct Followed {
    /// Where it is dialled.
    address: String,
    /// The beat that the node's row states, in milliseconds.
    beat_ms: i64,
    view: NodeView,
}

#[derive(Debug, Default)]
struct FactsInner {
    watched: BTreeMap<NodeIdentity, Followed>,
    /// The streams that spoke, in all.
    streams: u64,
}

/// An admin process's fact streams: one per watched incarnation, fed by the simulation.
#[derive(Clone, Debug)]
pub struct SimFacts {
    inner: Arc<Mutex<FactsInner>>,
    io: AdminIo,
}

impl SimFacts {
    /// The streams of a process whose calls go to `io`.
    pub fn new(io: AdminIo) -> Self {
        SimFacts {
            inner: Arc::new(Mutex::new(FactsInner::default())),
            io,
        }
    }

    /// The incarnations this process watches.
    pub fn watched(&self) -> BTreeSet<NodeIdentity> {
        self.inner.lock().watched.keys().cloned().collect()
    }

    /// A frame of `node`'s stream arrived; dropped when the stream is not held.
    pub fn deliver(&self, node: &NodeIdentity, frame: StreamFrame) {
        let mut inner = self.inner.lock();
        let inner = &mut *inner;
        if let Some(Followed { view, .. }) = inner.watched.get_mut(node) {
            if !view.open {
                inner.streams += 1;
                view.stream = inner.streams;
            }
            view.verified = true;
            view.open = true;
            view.last_frame_ms = Some(frame.at_ms);
            view.report_ms = Some(frame.at_ms);
            view.beat_ms = frame.beat_ms;
            view.drain = frame.drain;
            view.roster = Some(Arc::new(frame.roster));
            view.warm = Arc::new(frame.warm);
        }
    }

    /// A node's stream ended (its host went down): all it said is dropped, but for when it was
    /// heard last.
    pub fn ended(&self, node: &NodeIdentity) {
        if let Some(held) = self.inner.lock().watched.get_mut(node) {
            held.view = NodeView {
                last_frame_ms: held.view.last_frame_ms,
                report_ms: held.view.report_ms,
                ..unheard(node, held.beat_ms)
            };
        }
    }
}

/// The view of a stream on which its node has said nothing.
fn unheard(node: &NodeIdentity, beat_ms: i64) -> NodeView {
    NodeView {
        node: node.clone(),
        verified: false,
        open: false,
        stream: 0,
        last_frame_ms: None,
        report_ms: None,
        beat_ms,
        drain: Drain::Open,
        roster: None,
        warm: Arc::default(),
    }
}

impl FactView for SimFacts {
    fn watch(&self, nodes: &[NodeRecord]) {
        let admitted = nodes.iter().filter(|record| record.admitted);
        let wanted: BTreeMap<NodeIdentity, (&str, i64)> = admitted
            .filter_map(|record| {
                let beat_secs = i64::try_from(record.beat_interval_secs.max(1)).unwrap_or(i64::MAX);
                let address = record.fact_address.as_deref()?;
                let stream = (address, beat_secs.saturating_mul(1_000));
                Some((NodeIdentity::of(record), stream))
            })
            .collect();
        let mut inner = self.inner.lock();
        // A node at another address is dialled again.
        inner.watched.retain(|node, held| {
            let address = wanted.get(node).map(|(address, _)| *address);
            address == Some(held.address.as_str())
        });
        for (node, (address, beat_ms)) in wanted {
            let view = unheard(&node, beat_ms);
            inner.watched.entry(node).or_insert(Followed {
                address: address.to_owned(),
                beat_ms,
                view,
            });
        }
    }

    fn views(&self) -> Vec<NodeView> {
        let inner = self.inner.lock();
        inner
            .watched
            .values()
            .map(|held| held.view.clone())
            .collect()
    }

    async fn probe(&self, node: &NodeIdentity, timeout: Duration) -> Probe {
        let held = self
            .inner
            .lock()
            .watched
            .get(node)
            .is_some_and(|held| held.view.verified && held.view.open);
        if !held {
            return Probe::NoStream;
        }
        let slot = Slot::new();
        self.io.push(AdminRequest::Probe {
            node: node.clone(),
            timeout,
            slot: slot.clone(),
        });
        slot.wait().await
    }

    async fn dial(&self, node: &NodeRecord, within: Duration) -> Dialled {
        let slot = Slot::new();
        self.io.push(AdminRequest::Dial {
            node: NodeIdentity::of(node),
            within,
            slot: slot.clone(),
        });
        slot.wait().await
    }

    fn heard_at(&self, node: &NodeIdentity) -> Option<i64> {
        self.inner.lock().watched.get(node)?.view.last_frame_ms
    }

    fn release(&self) {
        self.inner.lock().watched.clear();
    }
}

/// The admin worker's node verbs: the template push and a fork child's cancel reach the
/// simulated node; the verbs of forks, template builds, publications, toolkits and restores
/// have no simulated workload and are refused as unsupported.
#[derive(Clone, Debug)]
pub struct SimNodes {
    io: AdminIo,
}

fn unsupported<T>(what: &'static str) -> CallResult<T> {
    Err(CallError::refused(
        what,
        422,
        InternalErrorCode::UnsupportedCombination,
        "the simulated node has no workload for this verb",
    ))
}

impl NodeApi for SimNodes {
    async fn push_targets(
        &self,
        node: &NodeTarget,
        push: &EncodedPush,
    ) -> CallResult<TemplateTargetAck> {
        const WHAT: &str = "push template targets";
        let push = serde_json::from_slice(&push.body);
        let push = push.map_err(|error| CallError::transport(WHAT, error.to_string()))?;
        let slot = Slot::new();
        self.io.push(AdminRequest::PushTargets {
            node: node.clone(),
            push: Box::new(push),
            slot: slot.clone(),
        });
        slot.wait().await
    }

    async fn restore_status(
        &self,
        _node: &NodeTarget,
        _sandbox_id: &str,
        _attempt: &NodeRestoreAttempt,
    ) -> CallResult<NodeRestoreStatus> {
        unsupported("read a restore's status")
    }

    async fn fence_restore(
        &self,
        _node: &NodeTarget,
        _sandbox_id: &str,
        _fence: &NodeRestoreFence,
    ) -> CallResult<NodeRestoreFenceAnswer> {
        unsupported("fence a restore")
    }

    async fn release_artifact(
        &self,
        _node: &NodeTarget,
        _artifact_id: &str,
        _request: &NodeArtifactReleaseRequest,
    ) -> CallResult<NodeArtifactReleaseResult> {
        unsupported("release an artifact")
    }

    async fn cancel_create(
        &self,
        node: &NodeTarget,
        sandbox_id: &str,
        _request: &NodeCancelCreateRequest,
    ) -> CallResult<NodeCancelCreateAnswer> {
        let slot = Slot::new();
        self.io.push(AdminRequest::CancelCreate {
            node: node.clone(),
            sandbox_id: sandbox_id.to_owned(),
            slot: slot.clone(),
        });
        slot.wait().await
    }

    async fn fork_source(
        &self,
        _node: &NodeTarget,
        _sandbox_id: &str,
        _request: &NodeForkSourceRequest,
    ) -> CallResult<NodeOperationAccepted> {
        unsupported("capture a fork's parent")
    }

    async fn prepare_startup(
        &self,
        _node: &NodeTarget,
        _request: &NodeTemplatePrepareRequest,
    ) -> CallResult<NodeOperationAccepted> {
        unsupported("build a startup checkpoint")
    }

    async fn disposition(
        &self,
        _node: &NodeTarget,
        _operation_id: agentrun_identity::Uuid,
    ) -> CallResult<NodeOperationDisposition> {
        unsupported("read an operation's disposition")
    }

    async fn materialize(
        &self,
        _node: &NodeTarget,
        _request: &NodeMaterializeRequest,
    ) -> CallResult<NodeMaterializeResult> {
        unsupported("materialize a fork child")
    }

    async fn start_publication(
        &self,
        _node: &NodeTarget,
        _artifact_id: &str,
        _request: &NodePublicationRequest,
    ) -> CallResult<NodePublicationStatus> {
        unsupported("start a publication")
    }

    async fn publication(
        &self,
        _node: &NodeTarget,
        _artifact_id: &str,
    ) -> CallResult<NodePublicationStatus> {
        unsupported("read a publication")
    }

    async fn toolkit_build(
        &self,
        _node: &NodeTarget,
        _operation_id: agentrun_identity::Uuid,
    ) -> CallResult<NodeToolkitBuild> {
        unsupported("read a toolkit build")
    }

    async fn send_toolkit_build(
        &self,
        _node: &NodeTarget,
        _request: &NodeToolkitBuildRequest,
    ) -> CallResult<NodeToolkitBuild> {
        unsupported("send a toolkit build")
    }
}

/// The warm controller's API server routes, answered by the simulation's API server role.
#[derive(Clone, Debug)]
pub struct SimWarm {
    io: AdminIo,
}

impl WarmApi for SimWarm {
    async fn resolve(&self, request: &WarmResolveRequest, _pin: u64) -> CallResult<WarmResolution> {
        let slot = Slot::new();
        self.io.push(AdminRequest::WarmResolve {
            request: request.clone(),
            slot: slot.clone(),
        });
        slot.wait().await
    }

    async fn create(&self, request: &WarmCreateRequest) -> CallResult<WarmCreated> {
        let slot = Slot::new();
        self.io.push(AdminRequest::WarmCreate {
            request: request.clone(),
            slot: slot.clone(),
        });
        slot.wait().await
    }

    async fn list(&self, request: &WarmStockListRequest) -> CallResult<WarmStockList> {
        let slot = Slot::new();
        self.io.push(AdminRequest::WarmList {
            request: request.clone(),
            slot: slot.clone(),
        });
        slot.wait().await
    }

    async fn kill(&self, request: &WarmStockKillRequest) -> CallResult<WarmStockKilled> {
        let slot = Slot::new();
        self.io.push(AdminRequest::WarmKill {
            request: request.clone(),
            slot: slot.clone(),
        });
        slot.wait().await
    }
}

/// The migrator's routes: when each API server heard a node. A run has no migration workload.
#[derive(Clone, Debug)]
pub struct SimMigrator {
    io: AdminIo,
}

impl MigratorApi for SimMigrator {
    async fn advance(&self, _migration_id: agentrun_identity::Uuid) -> CallResult<MigrationView> {
        unsupported("advance a migration")
    }

    async fn migrate(
        &self,
        _request: &MigrationRequest,
        _idempotency_key: &str,
    ) -> CallResult<MigrationView> {
        unsupported("start a migration")
    }

    async fn migration(&self, _migration_id: agentrun_identity::Uuid) -> CallResult<MigrationView> {
        unsupported("read a migration")
    }

    async fn recover(&self, _sandbox_id: &str) -> CallResult<()> {
        unsupported("recover a replica")
    }

    async fn heard(
        &self,
        query: &NodeContactQuery,
        within: Duration,
    ) -> Vec<CallResult<NodesHeard>> {
        let slot = Slot::new();
        self.io.push(AdminRequest::Heard {
            query: query.clone(),
            within,
            slot: slot.clone(),
        });
        slot.wait().await
    }
}

/// The ports of an admin worker in a run.
#[derive(Debug)]
pub struct SimPorts;

impl Ports for SimPorts {
    type Store = SimStore;
    type Nodes = SimNodes;
    type Warm = SimWarm;
    type Migrator = SimMigrator;
    type Facts = SimFacts;
    type Quota = SimQuotaSink;
    type Derived = SimDerived;
}

/// A loop of the worker.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AdminLoop {
    /// Tenure renewal.
    Tenure,
    /// Operation reconciliation.
    Reconcile,
    /// Contacts and deadlines.
    Contacts,
    /// The judgement of nodes and resumes.
    Master,
    /// Replica restores, handoffs and evacuations.
    Moves,
    /// The warm controller.
    Warm,
}

impl AdminLoop {
    /// Every loop.
    pub const ALL: [AdminLoop; 6] = [
        AdminLoop::Tenure,
        AdminLoop::Reconcile,
        AdminLoop::Contacts,
        AdminLoop::Master,
        AdminLoop::Moves,
        AdminLoop::Warm,
    ];

    /// The loop's period under `settings`.
    pub fn period(self, settings: &Settings) -> Duration {
        match self {
            AdminLoop::Tenure => (settings.lease_ttl / 3).max(Duration::from_millis(100)),
            AdminLoop::Warm => settings.warm.interval,
            _ => settings.interval,
        }
    }

    fn index(self) -> usize {
        match self {
            AdminLoop::Tenure => 0,
            AdminLoop::Reconcile => 1,
            AdminLoop::Contacts => 2,
            AdminLoop::Master => 3,
            AdminLoop::Moves => 4,
            AdminLoop::Warm => 5,
        }
    }
}

/// One admin worker process.
pub struct AdminProcess {
    /// Its index in the run.
    pub index: usize,
    /// Its process's start.
    pub generation: u64,
    /// Whether it runs.
    pub up: bool,
    /// Its epoch.
    pub epoch: ProcessEpoch,
    ctx: Arc<Context<SimPorts>>,
    worker: Arc<Worker<SimPorts>>,
    executor: Executor,
    io: AdminIo,
    facts: SimFacts,
    loops: [Option<u64>; 6],
}

impl std::fmt::Debug for AdminProcess {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AdminProcess")
            .field("index", &self.index)
            .field("generation", &self.generation)
            .field("up", &self.up)
            .field("executor", &self.executor)
            .finish_non_exhaustive()
    }
}

/// What an admin process starts with.
#[derive(Debug)]
pub struct AdminParts {
    /// The worker's settings.
    pub settings: Settings,
    /// The control store.
    pub store: SimStore,
    /// The derived state every process shares.
    pub derived: Arc<SimDerived>,
    /// The run's clock.
    pub clock: SimClock,
    /// Whether the warm controller has an API server to call.
    pub warm: bool,
    /// Where the reconciles it sends are recorded.
    pub quota_log: QuotaLog,
}

impl AdminProcess {
    /// Starts process `index` (its `generation`-th start) with `epoch`.
    pub fn start(
        index: usize,
        generation: u64,
        epoch: ProcessEpoch,
        parts: AdminParts,
    ) -> Result<Self> {
        let io = AdminIo::default();
        let facts = SimFacts::new(io.clone());
        let config = DerivedConfig::admin_worker(parts.derived.prefix());
        let quota = QuotaCounter::new(Arc::clone(&parts.derived), config.clone()).context(
            DerivedSnafu {
                what: "the quota counter",
            },
        )?;
        let quota = SimQuotaSink::new(quota, parts.quota_log, parts.clock.clone());
        let deadlines = DeadlineMirror::new(Arc::clone(&parts.derived), config.clone());
        let directory = DirectoryReader::new(Arc::clone(&parts.derived), config);
        let clock: Arc<dyn agentrun_cp_admin::clock::Clock> = Arc::new(parts.clock.clone());
        let tenure = Tenure::new(
            parts.settings.cell_id.clone(),
            format!("{}/{}", parts.settings.worker_id, epoch),
            parts.settings.lease_ttl,
            Arc::clone(&clock),
        );
        let ctx = Arc::new(Context {
            registry: RegistryFeed::default(),
            settings: parts.settings,
            store: parts.store,
            nodes: SimNodes { io: io.clone() },
            warm: parts.warm.then(|| SimWarm { io: io.clone() }),
            migrator: Some(SimMigrator { io: io.clone() }),
            facts: facts.clone(),
            quota,
            deadlines,
            directory,
            clock,
            tenure,
            metrics: &METRICS,
            toolkit_seal: Arc::default(),
        });
        let worker = Arc::new(Worker::new(Arc::clone(&ctx), epoch));
        Ok(AdminProcess {
            index,
            generation,
            up: true,
            epoch,
            ctx,
            worker,
            executor: Executor::new(),
            io,
            facts,
            loops: [None; 6],
        })
    }

    /// The worker's settings.
    pub fn settings(&self) -> &Settings {
        &self.ctx.settings
    }

    /// The process's fact streams.
    pub fn facts(&self) -> &SimFacts {
        &self.facts
    }

    /// The calls it made that wait for the simulation.
    pub fn io(&self) -> &AdminIo {
        &self.io
    }

    /// The tenure it holds now, by its own clock.
    pub fn tenure(&self) -> Option<Held> {
        self.ctx.tenure.current()
    }

    /// A loop's tick: its body starts unless its last one still runs.
    pub fn tick(&mut self, which: AdminLoop) -> bool {
        let slot = &mut self.loops[which.index()];
        if slot.is_some_and(|id| self.executor.running(id)) {
            return false;
        }
        let worker = Arc::clone(&self.worker);
        let id = match which {
            AdminLoop::Tenure => self.executor.spawn("tenure", async move {
                worker.claim().await;
            }),
            AdminLoop::Reconcile => self.executor.spawn("reconcile", async move {
                worker.reconcile().await;
            }),
            AdminLoop::Contacts => self.executor.spawn("contacts", async move {
                worker.contacts().await;
            }),
            AdminLoop::Moves => self.executor.spawn("moves", async move {
                worker.moves().await;
            }),
            AdminLoop::Master => self.executor.spawn("master", async move {
                worker.master().await;
            }),
            AdminLoop::Warm => self.executor.spawn("warm", async move {
                worker.warm().await;
            }),
        };
        *slot = Some(id);
        true
    }

    /// Polls every woken task; answers whether the poll budget held.
    pub fn run(&mut self) -> bool {
        self.executor.run()
    }

    /// Polls made since the process started.
    pub fn polls(&self) -> u64 {
        self.executor.polls()
    }

    /// The process dies: every task stops where it waits, and nothing it held is released.
    pub fn crash(&mut self) {
        self.up = false;
        self.executor.abort_all();
        self.io.take();
        self.loops = [None; 6];
    }
}

#[cfg(test)]
#[path = "admin.test.rs"]
mod tests;
