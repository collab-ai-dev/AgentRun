//! The production coordinator of forks over the store's own logic. Its nodes refuse children, fail
//! to start them, lose requests and answers, fall silent; the store fails and loses answers; the
//! worker dies and another goes on. Whatever happens, every fork ends, and what it recorded of
//! each child is true of the nodes.
//!
//! `AGENTRUN_TEST_SEEDS=0..2000` runs other seeds than the usual ones.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::sync::Arc;
use std::time::Duration;

use agentrun_cp_admin::config::Settings;
use agentrun_cp_admin::context::{Context, Ports};
use agentrun_cp_admin::directory::DirectoryReader;
use agentrun_cp_admin::metrics::METRICS;
use agentrun_cp_admin::nodes::{EncodedPush, NodeApi, NodeTarget};
use agentrun_cp_admin::reconcile::{Reconciler, internal_error, terminal};
use agentrun_cp_admin::registry::RegistryFeed;
use agentrun_cp_admin::tenure::Tenure;
use agentrun_cp_admin::{CallError, CallResult};
use agentrun_cp_derived::{DeadlineMirror, DerivedConfig, MemoryBackend, QuotaCounter};
use agentrun_cp_sim::admin::{AdminIo, KEY_PREFIX, SimFacts, SimMigrator, SimWarm};
use agentrun_cp_sim::quota::{QuotaLog, SimQuotaSink};
use agentrun_cp_sim::rng::SimRng;
use agentrun_cp_sim::store::{SimStore, StoreFaults};
use agentrun_cp_sim::time::SimClock;
use agentrun_cp_store::backend::Access;
use agentrun_cp_store::logic::{artifacts, notices, operations};
use agentrun_identity::{ArtifactId, ArtifactPurpose, OperationId, TenantId, Uuid};
use agentrun_internal_api::models::*;
use agentrun_scheduling::UnixMs;
use parking_lot::Mutex;

const TENANT: &str = "t0a1b2c3";
const NODES: usize = 4;
const FORKS: u128 = 3;
const CALL_TIMEOUT: Duration = Duration::from_secs(10);
const START_TIMEOUT: Duration = Duration::from_secs(120);
/// How long a fork may take, as the API server asks it.
const LIFETIME_MS: i64 = 2_400_000;
/// Past its deadline an operation is ended by the round, in a few minutes.
const LAST_MS: i64 = 600_000;

/// What goes wrong in a run, in parts per million of the calls or the works it is about.
#[derive(Clone, Copy, Debug, Default)]
struct Faults {
    lost_request: u32,
    lost_reply: u32,
    /// The request for a child arrives long after its sender gave it up.
    held_up: u32,
    /// A node refuses a child before it does anything.
    full: u32,
    /// A child's start fails after it was admitted.
    start: u32,
    capture: u32,
    publication: u32,
    store: StoreFaults,
    /// Nodes that say nothing for a while.
    silences: usize,
    /// Workers that die.
    deaths: usize,
}

impl Faults {
    fn all() -> Self {
        Faults {
            lost_request: 50_000,
            lost_reply: 50_000,
            held_up: 100_000,
            full: 200_000,
            start: 100_000,
            capture: 100_000,
            publication: 200_000,
            store: StoreFaults {
                error_ppm: 20_000,
                lost_reply_ppm: 20_000,
                ..StoreFaults::default()
            },
            silences: 2,
            deaths: 3,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Run {
    Starting { until: i64, fails: bool },
    Ready,
    Ended,
}

#[derive(Clone, Debug)]
struct Child {
    fork: Uuid,
    slot: u32,
    run: Run,
}

/// A capture or an upload: done at an instant, well or not.
#[derive(Clone, Copy, Debug)]
struct Work {
    until: i64,
    fails: bool,
}

/// How often each thing happened that a run is for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Seen {
    lost: u64,
    silent: u64,
    full: u64,
    failed_starts: u64,
    failed_captures: u64,
    failed_publications: u64,
    asked_again: u64,
    cancelled: u64,
    late: u64,
}

/// What the nodes of the cell hold.
struct World {
    clock: SimClock,
    rng: SimRng,
    faults: Faults,
    children: BTreeMap<(String, String), Child>,
    /// Told to end before they were heard of: they start no more.
    cancelled: BTreeSet<(String, String)>,
    /// The requests on their way, with when they arrive.
    held_up: Vec<(i64, String, NodeMaterializeRequest)>,
    captures: BTreeMap<Uuid, Work>,
    uploads: BTreeMap<String, Work>,
    silent: Vec<(String, Range<i64>)>,
    seen: Seen,
}

impl World {
    fn now(&self) -> i64 {
        self.clock.now_i64()
    }

    fn is_silent(&self, node: &str) -> bool {
        let now = self.now();
        let mut silences = self.silent.iter();
        silences.any(|(name, when)| name == node && when.contains(&now))
    }

    fn work(&mut self, longest_ms: u64, fails_ppm: u32) -> Work {
        Work {
            until: self.now() + self.rng.between(50, longest_ms) as i64,
            fails: self.rng.chance(fails_ppm),
        }
    }

    /// Lets what is over by now end, and what was held up until now arrive.
    fn settle(&mut self) {
        let now = self.now();
        let held_up = std::mem::take(&mut self.held_up);
        let (arrived, held_up) = held_up.into_iter().partition(|(at, ..)| *at <= now);
        self.held_up = held_up;
        let arrived: Vec<(i64, String, NodeMaterializeRequest)> = arrived;
        for (_, node, asked) in arrived {
            let _ = self.materialize(&node, &asked);
        }
        for child in self.children.values_mut() {
            if let Run::Starting { until, fails } = child.run
                && until <= now
            {
                child.run = if fails { Run::Ended } else { Run::Ready };
            }
        }
    }

    /// Admits a child, or says why not; none where it is under way.
    fn materialize(
        &mut self,
        node: &str,
        asked: &NodeMaterializeRequest,
    ) -> Option<CallResult<NodeMaterializeResult>> {
        self.settle();
        let at = (node.to_owned(), asked.sandbox_id.clone());
        if self.children.contains_key(&at) {
            self.seen.asked_again += 1;
            return self.stands(&at, asked.slot, false);
        }
        if self.cancelled.contains(&at) {
            self.seen.late += 1;
            return Some(rejected(asked.slot, InternalErrorCode::Gone));
        }
        if self.rng.chance(self.faults.full) {
            self.seen.full += 1;
            return Some(rejected(asked.slot, InternalErrorCode::CapacityUnavailable));
        }
        let work = self.work(20_000, self.faults.start);
        self.seen.failed_starts += u64::from(work.fails);
        let run = Run::Starting {
            until: work.until,
            fails: work.fails,
        };
        self.children.insert(
            at,
            Child {
                fork: asked.operation_id,
                slot: asked.slot,
                run,
            },
        );
        None
    }

    /// How a child stands; none while it starts. The caller that `waited` for its start hears that
    /// the start failed, and a later one that the child is gone.
    fn stands(
        &mut self,
        at: &(String, String),
        slot: u32,
        waited: bool,
    ) -> Option<CallResult<NodeMaterializeResult>> {
        self.settle();
        match self.children[at].run {
            Run::Starting { .. } => None,
            Run::Ready => Some(Ok(NodeMaterializeResult {
                outcome: NodeMaterializeOutcome::Ready,
                slot,
                sandbox: Some(NodeSandboxRecord::default()),
                error: None,
            })),
            Run::Ended if waited => Some(Err(CallError::refused(
                "start a child",
                503,
                InternalErrorCode::CapacityUnavailable,
                "the start failed",
            ))),
            Run::Ended => Some(rejected(slot, InternalErrorCode::Gone)),
        }
    }

    fn cancel(&mut self, node: &str, sandbox: &str) -> NodeCancelCreateOutcome {
        self.settle();
        let at = (node.to_owned(), sandbox.to_owned());
        if let Some(child) = self.children.get_mut(&at) {
            if child.run == Run::Ready {
                return NodeCancelCreateOutcome::Ready;
            }
            child.run = Run::Ended;
        }
        self.seen.cancelled += 1;
        self.cancelled.insert(at);
        NodeCancelCreateOutcome::Ended
    }

    fn disposition(
        &mut self,
        node: &NodeTarget,
        operation: Uuid,
    ) -> CallResult<NodeOperationDisposition> {
        let Some(work) = self.captures.get(&operation) else {
            return Err(CallError::refused(
                "read a disposition",
                404,
                InternalErrorCode::NotFound,
                "no such operation",
            ));
        };
        let mut answer = NodeOperationDisposition {
            operation_id: operation,
            disposition: Disposition::Indeterminate,
            phase: NodeOperationPhase::Checkpointing,
            ..NodeOperationDisposition::default()
        };
        if work.until > self.now() {
            return Ok(answer);
        }
        if work.fails {
            answer.disposition = Disposition::NotApplied;
            answer.phase = NodeOperationPhase::Failed;
            let code = InternalErrorCode::NotCapturable;
            answer.error = Some(internal_error(code, "its disk is full", false));
            return Ok(answer);
        }
        answer.disposition = Disposition::Applied;
        answer.phase = NodeOperationPhase::Applied;
        answer.sandbox = Some(NodeSandboxRecord::default());
        answer.fork_source_sealed = Some(NodeForkSourceSealed {
            artifact: SealedArtifactDescriptor {
                artifact_id: checkpoint(operation),
                tenant_id: TENANT.to_owned(),
                compatibility_fingerprint: "fp".to_owned(),
                cpu_template: "t1".to_owned(),
                agent_wire: "1.0".to_owned(),
                boot_fingerprint: digest(1),
                origin: NodeInstanceKey {
                    node_id: node.node_id.clone(),
                    instance_uid: node.instance_uid,
                },
                operation_id: operation,
                ..SealedArtifactDescriptor::default()
            },
            ..NodeForkSourceSealed::default()
        });
        Ok(answer)
    }

    fn publish(
        &mut self,
        artifact: &str,
        asked: &NodePublicationRequest,
    ) -> CallResult<NodePublicationStatus> {
        if !self.uploads.contains_key(artifact) {
            let work = self.work(60_000, self.faults.publication);
            self.seen.failed_publications += u64::from(work.fails);
            self.uploads.insert(artifact.to_owned(), work);
        }
        let work = self.uploads[artifact];
        let mut status = NodePublicationStatus {
            artifact_id: artifact.to_owned(),
            operation_id: asked.operation_id,
            fence: asked.fence,
            phase: NodePublicationPhase::Uploading,
            ..NodePublicationStatus::default()
        };
        if work.until > self.now() {
            return Ok(status);
        }
        if work.fails {
            status.phase = NodePublicationPhase::Failed;
            return Ok(status);
        }
        let manifest = ArtifactManifest {
            version: 1,
            artifact_id: artifact.to_owned(),
            kind: ArtifactKind::Snapshot,
            tenant_id: TENANT.to_owned(),
            parent: None,
            blobs: vec![ArtifactBlob {
                name: "state".to_owned(),
                digest: digest(2).trim_start_matches("sha256:").to_owned(),
                size: 4096,
                media_type: "application/octet-stream".to_owned(),
            }],
        };
        let root = digest(3);
        status.phase = NodePublicationPhase::Published;
        status.manifest_digest = Some(artifacts::manifest_digest(&manifest).unwrap());
        status.manifest = Some(manifest);
        status.durable_location = Some(format!("origin://o1/roots/{root}.{COPY}"));
        status.object_digests = vec![digest(2)];
        status.copies = Some(vec![ObjectCopyRef {
            name: digest(2),
            copy: COPY.to_owned(),
            new: Some(true),
        }]);
        status.object_count = Some(1);
        (status.vcpus, status.mem_mib, status.disk_mib) = (Some(1), Some(512), Some(1024));
        Ok(status)
    }
}

/// The name of an uploaded copy.
const COPY: &str = "01900000000070008000000000000001";

fn digest(n: u64) -> String {
    format!("sha256:{n:064x}")
}

fn rejected(slot: u32, code: InternalErrorCode) -> CallResult<NodeMaterializeResult> {
    Ok(NodeMaterializeResult {
        outcome: NodeMaterializeOutcome::Rejected,
        slot,
        sandbox: None,
        error: Some(internal_error(code, "no", false)),
    })
}

/// The cell's nodes, each call of which takes a while and may be lost on either way.
#[derive(Clone)]
struct Nodes(Arc<Mutex<World>>);

impl Nodes {
    async fn call<T>(
        &self,
        node: &NodeTarget,
        within: Duration,
        act: impl FnOnce(&mut World) -> T,
    ) -> CallResult<T> {
        let (request, reply, wait) = {
            let world = &mut *self.0.lock();
            let faults = world.faults;
            (
                world.rng.chance(faults.lost_request),
                world.rng.chance(faults.lost_reply),
                Duration::from_millis(world.rng.between(1, 30)),
            )
        };
        tokio::time::sleep(wait).await;
        let lost = {
            let world = &mut *self.0.lock();
            let silent = world.is_silent(&node.node_id);
            world.seen.lost += u64::from(request || reply);
            world.seen.silent += u64::from(silent);
            request || silent
        };
        let answer = (!lost).then(|| act(&mut self.0.lock()));
        match answer {
            Some(answer) if !reply => Ok(answer),
            _ => {
                tokio::time::sleep(within).await;
                Err(CallError::transport("call a node", "it did not answer"))
            }
        }
    }
}

fn no_such<T>(what: &'static str) -> CallResult<T> {
    let code = InternalErrorCode::UnsupportedCombination;
    Err(CallError::refused(what, 501, code, "not in this workload"))
}

impl NodeApi for Nodes {
    async fn push_targets(
        &self,
        _node: &NodeTarget,
        _push: &EncodedPush,
    ) -> CallResult<TemplateTargetAck> {
        no_such("push the template targets")
    }

    async fn restore_status(
        &self,
        _node: &NodeTarget,
        _sandbox: &str,
        _attempt: &NodeRestoreAttempt,
    ) -> CallResult<NodeRestoreStatus> {
        no_such("read a restore's status")
    }

    async fn fence_restore(
        &self,
        _node: &NodeTarget,
        _sandbox: &str,
        _fence: &NodeRestoreFence,
    ) -> CallResult<NodeRestoreFenceAnswer> {
        no_such("fence a restore")
    }

    async fn release_artifact(
        &self,
        node: &NodeTarget,
        artifact: &str,
        _request: &NodeArtifactReleaseRequest,
    ) -> CallResult<NodeArtifactReleaseResult> {
        self.call(node, CALL_TIMEOUT, |_| NodeArtifactReleaseResult {
            artifact_id: artifact.to_owned(),
            dropped: true,
        })
        .await
    }

    async fn cancel_create(
        &self,
        node: &NodeTarget,
        sandbox: &str,
        _request: &NodeCancelCreateRequest,
    ) -> CallResult<NodeCancelCreateAnswer> {
        self.call(node, CALL_TIMEOUT, |world| NodeCancelCreateAnswer {
            outcome: world.cancel(&node.node_id, sandbox),
            sandbox: None,
        })
        .await
    }

    async fn fork_source(
        &self,
        node: &NodeTarget,
        _sandbox: &str,
        request: &NodeForkSourceRequest,
    ) -> CallResult<NodeOperationAccepted> {
        let operation = request.mutation.operation_id;
        self.call(node, CALL_TIMEOUT, |world| {
            if !world.captures.contains_key(&operation) {
                let work = world.work(8_000, world.faults.capture);
                world.seen.failed_captures += u64::from(work.fails);
                world.captures.insert(operation, work);
            }
            NodeOperationAccepted {
                operation_id: operation,
                disposition_url: String::new(),
                current_phase: NodeOperationPhase::Checkpointing,
            }
        })
        .await
    }

    async fn prepare_startup(
        &self,
        _node: &NodeTarget,
        _request: &NodeTemplatePrepareRequest,
    ) -> CallResult<NodeOperationAccepted> {
        no_such("build a startup checkpoint")
    }

    async fn disposition(
        &self,
        node: &NodeTarget,
        operation: Uuid,
    ) -> CallResult<NodeOperationDisposition> {
        self.call(node, CALL_TIMEOUT, |world| {
            world.disposition(node, operation)
        })
        .await?
    }

    async fn materialize(
        &self,
        node: &NodeTarget,
        request: &NodeMaterializeRequest,
    ) -> CallResult<NodeMaterializeResult> {
        let name = &node.node_id;
        let at = (name.clone(), request.sandbox_id.clone());
        let held_up = {
            let world = &mut *self.0.lock();
            let held_up = world.rng.chance(world.faults.held_up);
            if held_up {
                let arrives = world.now() + world.rng.between(1_000, 900_000) as i64;
                let request = (arrives, name.clone(), request.clone());
                world.held_up.push(request);
            }
            held_up
        };
        if held_up {
            tokio::time::sleep(START_TIMEOUT).await;
            let why = "it did not answer";
            return Err(CallError::transport("call a node", why));
        }
        let mut answer = self
            .call(node, START_TIMEOUT, |world| {
                world.materialize(name, request)
            })
            .await?;
        loop {
            if let Some(answer) = answer {
                return answer;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
            answer = self.0.lock().stands(&at, request.slot, true);
        }
    }

    async fn start_publication(
        &self,
        node: &NodeTarget,
        artifact: &str,
        request: &NodePublicationRequest,
    ) -> CallResult<NodePublicationStatus> {
        self.call(node, CALL_TIMEOUT, |world| world.publish(artifact, request))
            .await?
    }

    async fn publication(
        &self,
        _node: &NodeTarget,
        _artifact: &str,
    ) -> CallResult<NodePublicationStatus> {
        no_such("read a publication")
    }

    async fn toolkit_build(
        &self,
        _node: &NodeTarget,
        _operation: Uuid,
    ) -> CallResult<NodeToolkitBuild> {
        no_such("read a toolkit build")
    }

    async fn send_toolkit_build(
        &self,
        _node: &NodeTarget,
        _request: &NodeToolkitBuildRequest,
    ) -> CallResult<NodeToolkitBuild> {
        no_such("send a toolkit build")
    }
}

struct ForkPorts;

impl Ports for ForkPorts {
    type Store = SimStore;
    type Nodes = Nodes;
    type Warm = SimWarm;
    type Migrator = SimMigrator;
    type Facts = SimFacts;
    type Quota = SimQuotaSink;
    type Derived = MemoryBackend;
}

fn uuid(n: u128) -> Uuid {
    Uuid::from_bytes((0x0190_0000_0000_7000_8000_0000_0000_0000 + n).to_be_bytes())
}

fn node(n: usize) -> NodeRecord {
    NodeRecord {
        instance: NodeInstanceKey {
            node_id: format!("node-{n}"),
            instance_uid: uuid(100 + n as u128),
        },
        node_tag: format!("node000{n}"),
        control_address: format!("https://node-{n}.internal:2670"),
        admitted: true,
        beat_interval_secs: 5,
        ..NodeRecord::default()
    }
}

/// The checkpoint that a fork makes of its parent.
fn checkpoint(fork: Uuid) -> String {
    let tenant = TenantId::parse(TENANT).unwrap();
    let operation = OperationId::from_uuid(fork);
    ArtifactId::of_operation(false, tenant, operation, ArtifactPurpose::ForkSource).to_string()
}

/// A fork of up to eight children, or of none: a snapshot. Each child may go to some of the nodes,
/// and only to its parent's where the checkpoint is not published.
fn fork(n: u128, now: i64, rng: &mut SimRng) -> OperationCreateRequest {
    let id = uuid(n);
    let parent = node(rng.below(NODES as u64) as usize).instance;
    let publish = rng.chance(600_000);
    let children = (0..rng.below(9) as u32).map(|slot| {
        let first = rng.below(NODES as u64) as usize;
        let many = 1 + rng.below(NODES as u64) as usize;
        let candidates = (first..first + many).map(|at| node(at % NODES).instance);
        InternalOperationChild {
            slot,
            state: OperationChildState::Pending,
            nodes: if publish {
                candidates.collect()
            } else {
                vec![parent.clone()]
            },
            ..InternalOperationChild::default()
        }
    });
    let children = children.collect();
    let mut source = NodeForkSourceRequest {
        artifact_id: checkpoint(id),
        ..NodeForkSourceRequest::default()
    };
    source.mutation.operation_id = id;
    source.mutation.tenant_id = TENANT.to_owned();
    OperationCreateRequest {
        operation_id: id,
        tenant_id: TENANT.to_owned(),
        idempotency_key: format!("fork-{n}"),
        request_digest: digest(n as u64),
        sandbox_id: Some(format!("ar1-{TENANT}-{n:025}-tagaaaaa")),
        kind: OperationKind::Fork,
        requested_completion: if publish {
            RequestedCompletion::ChildrenTerminalAndArtifactReady
        } else {
            RequestedCompletion::ChildrenTerminal
        },
        coordinator_plan: Some(CoordinatorPlan {
            source_node: Some(parent),
            fork_source_request: Some(source),
            fork_network_authority: Some(NodeNetworkAuthority::default()),
            fork_virt: Some(TenantVirt::Pvm),
            accepted_at: now as u64,
            ..CoordinatorPlan::default()
        }),
        artifact_stage: Some(ArtifactStageRequest {
            artifact_id: checkpoint(id),
            tenant_id: TENANT.to_owned(),
            created_by: TENANT.to_owned(),
            kind: ArtifactKind::Snapshot,
            parent_id: None,
            operation_id: id,
            ..ArtifactStageRequest::default()
        }),
        children,
        deadline: now + LIFETIME_MS,
    }
}

/// A run's cell, which outlives its workers.
struct Cell {
    clock: SimClock,
    store: SimStore,
    nodes: Nodes,
    due: Vec<(i64, OperationCreateRequest)>,
}

impl Cell {
    fn view(&self, n: u128) -> InternalOperationView {
        let id = uuid(n);
        let read = |tx: &mut dyn agentrun_cp_store::backend::Tx| operations::get(tx, &id);
        self.store.direct(Access::Read, &read).unwrap()
    }

    fn context(&self) -> Arc<Context<ForkPorts>> {
        let derived = Arc::new(MemoryBackend::new(self.clock.now_i64()));
        let config = DerivedConfig::admin_worker(KEY_PREFIX);
        let quota = QuotaCounter::new(Arc::clone(&derived), config.clone()).unwrap();
        let settings = Settings::default();
        let clock: Arc<dyn agentrun_cp_admin::clock::Clock> = Arc::new(self.clock.clone());
        Arc::new(Context {
            registry: RegistryFeed::default(),
            tenure: Tenure::new(
                settings.cell_id.clone(),
                "worker".to_owned(),
                settings.lease_ttl,
                Arc::clone(&clock),
            ),
            settings,
            store: self.store.clone(),
            nodes: self.nodes.clone(),
            warm: None,
            migrator: None,
            facts: SimFacts::new(AdminIo::default()),
            quota: SimQuotaSink::new(quota, QuotaLog::default(), self.clock.clone()),
            deadlines: DeadlineMirror::new(Arc::clone(&derived), config.clone()),
            directory: DirectoryReader::new(derived, config),
            clock,
            metrics: &METRICS,
            toolkit_seal: Arc::default(),
        })
    }

    /// One worker's life: until every fork ended, or for `lives_ms`. Its runtime dies with it, in
    /// the middle of whatever it does. Answers whether every fork ended.
    fn work(&mut self, name: &str, lives_ms: Option<i64>) -> bool {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .start_paused(true)
            .build()
            .unwrap();
        runtime.block_on(async {
            let (clock, from) = (self.clock.clone(), self.clock.now().0);
            tokio::spawn(async move {
                let start = tokio::time::Instant::now();
                loop {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                    clock.advance_to(UnixMs(from + start.elapsed().as_millis() as u64));
                }
            });
            let reconciler = Arc::new(Reconciler::new(self.context(), name.to_owned()));
            let (_stop, stopped) = tokio::sync::watch::channel(false);
            let passes = Arc::clone(&reconciler);
            tokio::spawn(async move { passes.dispatch(stopped).await });
            tokio::spawn(async move {
                loop {
                    let _ = reconciler.round().await;
                    tokio::time::sleep(Duration::from_secs(5)).await;
                }
            });
            let end = lives_ms.map(|ms| self.clock.now_i64() + ms);
            loop {
                let now = self.clock.now_i64();
                while self.due.last().is_some_and(|(at, _)| *at <= now) {
                    let (_, request) = self.due.pop().unwrap();
                    let created = self
                        .store
                        .direct(Access::Write, &|tx| operations::create(tx, &request, 100));
                    created.unwrap();
                }
                let done =
                    self.due.is_empty() && (1..=FORKS).all(|n| terminal(self.view(n).status));
                if done || end.is_some_and(|end| now >= end) {
                    return done;
                }
                assert!(
                    now < self.clock_limit(),
                    "a fork never ends: {:#?}",
                    (1..=FORKS).map(|n| self.view(n)).collect::<Vec<_>>()
                );
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
        })
    }

    fn clock_limit(&self) -> i64 {
        let last = (1..=FORKS)
            .filter(|_| self.due.is_empty())
            .filter_map(|n| self.view(n).deadline)
            .max();
        last.map_or(i64::MAX, |deadline| deadline + LAST_MS)
    }

    /// Checks what the forks recorded against what the nodes hold, once everything came to rest.
    fn check(&self) {
        let owed = self
            .store
            .direct(Access::Read, &|tx| notices::page(tx, 0, 1_000))
            .unwrap();
        let world = &mut *self.nodes.0.lock();
        // A node is told what it is owed when it speaks again.
        for notice in owed.notices {
            if notice.notice.kind == NodeNoticeKind::CancelForkChild {
                world.cancel(&notice.notice.node_id, &notice.notice.subject);
            }
        }
        // The last request arrives, and what it started comes to its end.
        for _ in 0..2 {
            self.clock.advance_to(UnixMs(self.clock.now().0 + 900_000));
            world.settle();
        }
        for n in 1..=FORKS {
            let view = self.view(n);
            let holds = |slot: u32| -> Vec<&(String, String)> {
                let mut of_fork = world.children.iter();
                let of_slot = of_fork.by_ref().filter(|(_, child)| {
                    child.fork == view.operation_id && child.slot == slot && child.run == Run::Ready
                });
                of_slot.map(|(at, _)| at).collect()
            };
            for child in &view.children {
                let (alive, slot) = (holds(child.slot), child.slot);
                let why = format!("slot {slot} of {view:#?}, and its sandboxes {alive:?}");
                match child.state {
                    OperationChildState::Ready => {
                        assert_eq!(alive.len(), 1, "{why}");
                        assert_eq!(Some(&alive[0].1), child.sandbox_id.as_ref(), "{why}");
                    }
                    OperationChildState::Rejected => assert!(alive.is_empty(), "{why}"),
                    // Nobody could tell. It says so, and there is no second one.
                    OperationChildState::Indeterminate => assert!(alive.len() <= 1, "{why}"),
                    OperationChildState::Pending => {
                        assert_eq!(view.status, OperationStatus::Failed, "{why}");
                        assert!(alive.is_empty(), "{why}");
                    }
                }
            }
            let ready = |c: &InternalOperationChild| c.state == OperationChildState::Ready;
            if view.status == OperationStatus::Failed {
                assert!(view.error.is_some(), "{view:#?}");
                assert!(!view.children.iter().any(ready), "{view:#?}");
            } else {
                assert!(
                    view.children.is_empty() || view.children.iter().any(ready),
                    "{view:#?}"
                );
            }
        }
        // The coordinator writes no step that the store's rules forbid. A conflict is a step of a
        // pass that lost its lease, or that did not hear the answer to its last one.
        for ((what, code), times) in self.store.log().refusals {
            let step = what == "update an operation" && code == InternalErrorCode::InvalidRequest;
            assert!(!step, "{times} steps were refused as invalid");
        }
    }
}

/// One seed's run; answers what happened in it and how long each fork took.
fn run(seed: u64, faults: Faults) -> (Seen, Vec<i64>) {
    let clock = SimClock::new();
    let mut rng = SimRng::new(seed);
    let store = SimStore::open(clock.clone(), rng.fork(1)).unwrap();
    for n in 0..NODES {
        store.register_node(&node(n)).unwrap();
    }
    let now = clock.now_i64();
    let mut due: Vec<_> = (1..=FORKS)
        .map(|n| {
            let at = now + rng.below(30_000) as i64;
            (at, fork(n, at, &mut rng))
        })
        .collect();
    due.sort_by_key(|(at, _)| -at);
    let silent = (0..faults.silences).map(|_| {
        let from = now + rng.below(120_000) as i64;
        let node = node(rng.below(NODES as u64) as usize).instance.node_id;
        // Seconds, or longer than a child may take.
        let longest = if rng.chance(300_000) { 900_000 } else { 60_000 };
        (node, from..from + rng.between(1_000, longest) as i64)
    });
    let silent = silent.collect();
    store.set_faults(faults.store);
    let nodes = Nodes(Arc::new(Mutex::new(World {
        clock: clock.clone(),
        rng: rng.fork(2),
        faults,
        children: BTreeMap::new(),
        cancelled: BTreeSet::new(),
        held_up: Vec::new(),
        captures: BTreeMap::new(),
        uploads: BTreeMap::new(),
        silent,
        seen: Seen::default(),
    })));
    let mut cell = Cell {
        clock,
        store,
        nodes,
        due,
    };
    let mut life = 0;
    loop {
        let lives = (life < faults.deaths).then(|| rng.between(200, 60_000) as i64);
        if cell.work(&format!("worker/{life}"), lives) {
            break;
        }
        life += 1;
        let down = rng.below(20_000);
        cell.clock.advance_to(UnixMs(cell.clock.now().0 + down));
    }
    cell.check();
    let took = (1..=FORKS).map(|n| {
        let view = cell.view(n);
        view.updated_at - view.created_at
    });
    let took = took.collect();
    let seen = cell.nodes.0.lock().seen.clone();
    (seen, took)
}

fn seeds(usual: Range<u64>) -> Range<u64> {
    let asked = std::env::var("AGENTRUN_TEST_SEEDS").ok();
    let range = asked.as_deref().and_then(|asked| {
        let (from, to) = asked.split_once("..")?;
        Some(from.parse().ok()?..to.parse().ok()?)
    });
    range.unwrap_or(usual)
}

#[test]
fn what_a_fork_recorded_is_true_of_the_nodes_whatever_fails() {
    let mut all = Seen::default();
    for seed in seeds(0..40) {
        eprintln!("seed {seed}");
        let (seen, took) = run(seed, Faults::all());
        eprintln!("  {took:?} ms, {seen:?}");
        all.lost += seen.lost;
        all.silent += seen.silent;
        all.full += seen.full;
        all.failed_starts += seen.failed_starts;
        all.failed_captures += seen.failed_captures;
        all.failed_publications += seen.failed_publications;
        all.asked_again += seen.asked_again;
        all.cancelled += seen.cancelled;
        all.late += seen.late;
    }
    let Seen {
        lost,
        silent,
        full,
        failed_starts,
        failed_captures,
        failed_publications,
        asked_again,
        cancelled,
        late,
    } = all;
    for (what, times) in [
        ("lost", lost),
        ("silent", silent),
        ("full", full),
        ("failed starts", failed_starts),
        ("failed captures", failed_captures),
        ("failed publications", failed_publications),
        ("asked again", asked_again),
        ("cancelled", cancelled),
        ("late", late),
    ] {
        assert!(times > 0, "no run met this: {what}");
    }
}

/// Without a fault every child starts, and a fork takes as long as its capture, its upload and its
/// starts.
#[test]
fn a_fork_in_a_sound_cell_ends_with_every_child_within_its_own_work() {
    for seed in seeds(0..20) {
        let (_, took) = run(seed, Faults::default());
        for ms in took {
            assert!(
                ms <= 8_000 + 60_000 + 20_000 + 15_000,
                "seed {seed}: {ms} ms"
            );
        }
    }
}
