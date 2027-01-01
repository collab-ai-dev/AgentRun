//! What the rounds of a worker cost by the size of its cell: the calls and the bytes that each
//! peer gets, which no machine changes, and how long a round takes where every call has a fixed
//! price. The peers are the fakes, and the runtime's time is paused: what the worker itself
//! computes takes none of it.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::sync::Arc;
use std::time::Duration;

use agentrun_cp_derived::backend::DeadlineWrite;
use agentrun_cp_derived::{
    Change, DeadlineAnswer, DeadlineMirror, DerivedBackend, DerivedConfig, Entry, MemoryBackend,
    QuotaAnswer, QuotaAsk, QuotaCounter, QuotaRound,
};
use agentrun_identity::{NodeTag, ProcessEpoch, SandboxId, Uuid};
use agentrun_internal_api::feed::FeedMark;
use agentrun_internal_api::models::*;
use parking_lot::Mutex;

use crate::api::{MigratorApi, WarmApi};
use crate::clock::Clock;
use crate::config::Settings;
use crate::context::{Context, Ports};
use crate::directory::DirectoryReader;
use crate::error::CallResult;
use crate::facts::{Dialled, FactView, NodeIdentity, NodeView, Probe, RosterState};
use crate::master::contact::ContactRound;
use crate::master::moves::MoveRound;
use crate::master::{MasterRound, Policies};
use crate::metrics::Step;
use crate::nodes::{EncodedPush, NodeApi, NodeTarget};
use crate::reconcile::Reconciler;
use crate::registry::RegistryFeed;
use crate::store::{PolicyRead, StoreApi};
use crate::testkit::{
    FakeApi, FakeFacts, FakeNodes, FakeStore, Rig, T0, identity, node_record, operation, sandbox,
    sid, view, warm,
};
use crate::warm::WarmController;

/// What a call of each peer takes. The runtime's clock counts whole milliseconds.
const STORE: Duration = Duration::from_millis(1);
const REDIS: Duration = Duration::from_millis(1);
const NODE: Duration = Duration::from_millis(5);
const API_SERVER: Duration = Duration::from_millis(5);

/// How long a node that never answers keeps a caller, which gives up long before.
const NEVER: Duration = Duration::from_secs(3_600);

/// The longest that anything here may last.
const LAST: Duration = Duration::from_secs(600);

/// The size of a cell.
#[derive(Clone, Copy, Debug)]
struct Size {
    nodes: usize,
    sandboxes: usize,
    /// The tenants, each with an approximate quota.
    tenants: usize,
    profiles: usize,
    /// The open operations, and as many resumes that nobody finished.
    operations: usize,
    /// The nodes that never answer.
    silent: usize,
}

const SMALL: Size = Size {
    nodes: 20,
    sandboxes: 1_000,
    tenants: 50,
    profiles: 20,
    operations: 10,
    silent: 0,
};

const LARGE: Size = Size {
    nodes: 2_000,
    sandboxes: 200_000,
    tenants: 10_000,
    profiles: 2_000,
    operations: 2_000,
    silent: 40,
};

/// The calls of one name.
#[derive(Clone, Copy, Debug, Default)]
struct Calls {
    count: usize,
    bytes: usize,
    /// When the first one was sent, after the round began.
    first: Duration,
}

type Tally = BTreeMap<(&'static str, &'static str), Calls>;

#[derive(Debug)]
struct Meter(Mutex<(tokio::time::Instant, Tally)>);

impl Meter {
    async fn pay(&self, peer: &'static str, call: &'static str, bytes: usize, price: Duration) {
        {
            let (began, tally) = &mut *self.0.lock();
            let calls = tally.entry((peer, call)).or_insert_with(|| Calls {
                first: began.elapsed(),
                ..Calls::default()
            });
            calls.count += 1;
            calls.bytes += bytes;
        }
        tokio::time::sleep(price).await;
    }

    /// The calls since the last time; the next round begins.
    fn take(&self) -> Tally {
        let mut meter = self.0.lock();
        meter.0 = tokio::time::Instant::now();
        std::mem::take(&mut meter.1)
    }
}

/// A peer whose every call is counted and has its price.
#[derive(Clone, Debug)]
struct Counted<T> {
    of: T,
    meter: Arc<Meter>,
}

fn bytes_of(body: &impl serde::Serialize) -> usize {
    serde_json::to_vec(body).unwrap().len()
}

/// The calls of a port, each counted and handed on. `sends` names the body, whose bytes count.
macro_rules! counted {
    ($peer:literal, $price:ident, $port:ident for $of:ty {
        $($name:ident($($arg:ident: $ty:ty),*) $(sends $body:ident)? -> $answer:ty;)*
    } $($more:item)*) => {
        impl $port for Counted<$of> {
            $(async fn $name(&self, $($arg: $ty),*) -> $answer {
                let bytes = 0 $(+ bytes_of($body))?;
                self.meter.pay($peer, stringify!($name), bytes, $price).await;
                $port::$name(&self.of, $($arg),*).await
            })*
            $($more)*
        }
    };
}

counted!("store", STORE, StoreApi for FakeStore {
    claim_tenure(name: &str, claim: &ReapLeaseClaim) sends claim -> CallResult<ReapLease>;
    node_changes(after: &FeedMark, limit: u32) -> CallResult<NodeWatchBatch>;
    record_contacts(contacts: &NodeContacts) sends contacts -> CallResult<NodeContactsRecorded>;
    last_contacts(query: &NodeContactQuery) sends query -> CallResult<NodeContactStates>;
    pending_operations(kinds: &[OperationKind], after: i64, limit: u32)
        -> CallResult<OperationEventBatch>;
    expired_operations(before: i64, after: Option<&str>, limit: u32)
        -> CallResult<ExpiredOperationPage>;
    operation(id: Uuid) -> CallResult<InternalOperationView>;
    update_operation(id: Uuid, update: &OperationUpdateRequest) sends update
        -> CallResult<InternalOperationView>;
    fail_operation(id: Uuid, failure: &OperationFailureRequest) sends failure
        -> CallResult<InternalOperationView>;
    lease_operation(id: Uuid, request: &OperationLeaseRequest) sends request
        -> CallResult<OperationLease>;
    pending_anchors(after: Option<&str>, limit: u32) -> CallResult<SandboxAnchorSnapshot>;
    replicated_anchors(node: &str, instance: Uuid, after: Option<&str>, limit: u32)
        -> CallResult<SandboxAnchorSnapshot>;
    retired_incarnations() -> CallResult<RetiredIncarnations>;
    settle_retired(node: &NodeInstanceKey, cell: &str, fence: u64, after: Option<&str>)
        -> CallResult<RetiredRunsSettled>;
    anchor(sandbox_id: &str) -> CallResult<SandboxAnchor>;
    put_anchor(sandbox_id: &str, command: &AnchorCommand) sends command -> CallResult<AnchorWrite>;
    archived_counts() -> CallResult<ArchivedAnchorCounts>;
    anchor_states(query: &AnchorStateQuery) sends query -> CallResult<AnchorStates>;
    prune(request: &AnchorPruneRequest) sends request -> CallResult<AnchorPruneAnswer>;
    expire_disk_versions(request: &DiskVersionExpiryRequest) sends request
        -> CallResult<DiskVersionExpiryAnswer>;
    handoffs(after: Option<&str>, limit: u32) -> CallResult<HandoffRecoveryPage>;
    evacuations(after: Option<&str>, limit: u32) -> CallResult<EvacuationPage>;
    evacuation_progress(node: &str, progress: &EvacuationProgress) sends progress
        -> CallResult<Evacuation>;
    notices(after: u64, limit: u32) -> CallResult<NodeNoticePage>;
    owe_notices(batch: &NodeNoticeBatch) sends batch -> CallResult<()>;
    forget_notice(notice: &NodeNotice) sends notice -> CallResult<()>;
    artifact(artifact_id: &str) -> CallResult<InternalArtifactRecord>;
    seal_artifact(artifact_id: &str, request: &ArtifactSealRequest) sends request
        -> CallResult<InternalArtifactRecord>;
    ready_artifact(artifact_id: &str, request: &ArtifactReadyRequest) sends request
        -> CallResult<ArtifactReadyAnswer>;
    distributed_templates() -> CallResult<StoreDistributedTemplates>;
    record_startup(record: &StoreTemplateStartupRecord) sends record
        -> CallResult<StoreTemplateRecord>;
    register_template(registration: &StoreTemplateRegistration) sends registration
        -> CallResult<StoreTemplateRecord>;
    pushed_toolkits() -> CallResult<PushedToolkits>;
    toolkit_ready(artifact_id: &str, request: &ToolkitReadyRequest) sends request
        -> CallResult<StoreToolkit>;
    tools_releases() -> CallResult<ToolsReleases>;
    policy_snapshot(held: Option<&FeedMark>) -> CallResult<PolicyRead>;
    put_warm_failure(tenant: &str, profile: &str, record: &StoreWarmFailureRecord) sends record
        -> CallResult<StoreWarmProfile>;
});

counted!("nodes", NODE, NodeApi for FakeNodes {
    restore_status(node: &NodeTarget, sandbox_id: &str, attempt: &NodeRestoreAttempt) sends attempt
        -> CallResult<NodeRestoreStatus>;
    fence_restore(node: &NodeTarget, sandbox_id: &str, fence: &NodeRestoreFence) sends fence
        -> CallResult<NodeRestoreFenceAnswer>;
    release_artifact(node: &NodeTarget, artifact_id: &str, request: &NodeArtifactReleaseRequest)
        sends request -> CallResult<NodeArtifactReleaseResult>;
    cancel_create(node: &NodeTarget, sandbox_id: &str, request: &NodeCancelCreateRequest)
        sends request -> CallResult<NodeCancelCreateAnswer>;
    fork_source(node: &NodeTarget, sandbox_id: &str, request: &NodeForkSourceRequest)
        sends request -> CallResult<NodeOperationAccepted>;
    prepare_startup(node: &NodeTarget, request: &NodeTemplatePrepareRequest) sends request
        -> CallResult<NodeOperationAccepted>;
    disposition(node: &NodeTarget, operation: Uuid) -> CallResult<NodeOperationDisposition>;
    publish_template(node: &NodeTarget, sandbox_id: &str, request: &NodeTemplatePublishRequest)
        sends request -> CallResult<NodeOperationAccepted>;
    materialize(node: &NodeTarget, request: &NodeMaterializeRequest) sends request
        -> CallResult<NodeMaterializeResult>;
    start_publication(node: &NodeTarget, artifact_id: &str, request: &NodePublicationRequest)
        sends request -> CallResult<NodePublicationStatus>;
    publication(node: &NodeTarget, artifact_id: &str) -> CallResult<NodePublicationStatus>;
    toolkit_build(node: &NodeTarget, operation: Uuid) -> CallResult<NodeToolkitBuild>;
    send_toolkit_build(node: &NodeTarget, request: &NodeToolkitBuildRequest) sends request
        -> CallResult<NodeToolkitBuild>;
}
    async fn push_targets(
        &self,
        node: &NodeTarget,
        push: &EncodedPush,
    ) -> CallResult<TemplateTargetAck> {
        let bytes = push.body.len();
        self.meter.pay("nodes", "push_targets", bytes, NODE).await;
        self.of.push_targets(node, push).await
    }
);

counted!("API servers", API_SERVER, WarmApi for FakeApi {
    resolve(request: &WarmResolveRequest, pin: u64) sends request -> CallResult<WarmResolution>;
    create(request: &WarmCreateRequest) sends request -> CallResult<WarmCreated>;
    list(request: &WarmStockListRequest) sends request -> CallResult<WarmStockList>;
    kill(request: &WarmStockKillRequest) sends request -> CallResult<WarmStockKilled>;
});

counted!("API servers", API_SERVER, MigratorApi for FakeApi {
    advance(migration: Uuid) -> CallResult<MigrationView>;
    migrate(request: &MigrationRequest, key: &str) sends request -> CallResult<MigrationView>;
    migration(migration: Uuid) -> CallResult<MigrationView>;
    recover(sandbox_id: &str) -> CallResult<()>;
    heard(nodes: &NodeContactQuery, within: Duration) sends nodes -> Vec<CallResult<NodesHeard>>;
});

type Derived<T> = agentrun_cp_derived::Result<T>;

counted!("Redis", REDIS, DerivedBackend for MemoryBackend {
    write_directory(changes: &[(String, Change)], ttl_secs: u64)
        -> Derived<Vec<Derived<agentrun_cp_derived::Answer>>>;
    read(key: &str, sandbox_id: &str) -> Derived<Option<Entry>>;
    write_deadlines(key: &str, write: &DeadlineWrite) -> Derived<DeadlineAnswer>;
    deadline_rows(keys: &[String]) -> Derived<Vec<u64>>;
    drop_deadlines(key: &str, fence: u64) -> Derived<bool>;
    read_deadlines(key: &str) -> Derived<Vec<(String, String)>>;
    quota_acquire(key: &str, ask: QuotaAsk) -> Derived<QuotaAnswer>;
    quota_return(key: &str, charges: u64) -> Derived<u64>;
    quota_overwrite(counts: &[(String, u64)], round: QuotaRound) -> Derived<bool>;
    beat(key: &str, replica: &str, stays: bool, alive_ms: i64) -> Derived<u32>;
    announce(key: &str, epoch: &str, revision: u64) -> Derived<bool>;
    hear(key: &str, heard: &(dyn Fn(&str) + Send + Sync)) -> Derived<()>;
    now_ms() -> Derived<i64>;
});

impl FactView for Counted<FakeFacts> {
    fn watch(&self, nodes: &[NodeRecord]) {
        self.of.watch(nodes);
    }

    fn views(&self) -> Vec<NodeView> {
        self.of.views()
    }

    async fn probe(&self, node: &NodeIdentity, timeout: Duration) -> Probe {
        let answer = self.of.probe(node, timeout).await;
        let price = if answer == Probe::Unreachable {
            timeout
        } else {
            NODE
        };
        self.meter.pay("nodes", "probe", 0, price).await;
        answer
    }

    async fn dial(&self, node: &NodeRecord, within: Duration) -> Dialled {
        self.meter.pay("nodes", "dial", 0, within).await;
        self.of.dial(node, within).await
    }

    fn heard_at(&self, node: &NodeIdentity) -> Option<i64> {
        self.of.heard_at(node)
    }

    fn release(&self) {
        self.of.release();
    }
}

#[derive(Debug)]
struct Priced;

impl Ports for Priced {
    type Store = Counted<FakeStore>;
    type Nodes = Counted<FakeNodes>;
    type Warm = Counted<FakeApi>;
    type Migrator = Counted<FakeApi>;
    type Facts = Counted<FakeFacts>;
    type Quota = QuotaCounter<Counted<MemoryBackend>>;
    type Derived = Counted<MemoryBackend>;
}

/// A cell of a size, and one worker that holds its tenure.
struct Cell {
    size: Size,
    rig: Rig,
    ctx: Arc<Context<Priced>>,
    meter: Arc<Meter>,
    policies: Arc<Policies>,
}

fn node_name(at: usize) -> String {
    format!("node-{at:05}")
}

fn tenant_name(at: usize) -> String {
    format!("t{at:07}")
}

/// One round of a cell.
struct Round {
    name: &'static str,
    took: Duration,
    /// What this machine worked for it: the worker's part and that of its peers in memory, for a
    /// paused clock lets nobody wait.
    work: Duration,
    /// How long each step of it took.
    steps: Vec<(&'static str, Duration)>,
    calls: Tally,
}

impl Round {
    fn sent_to(&self, peer: &str) -> (usize, usize) {
        let of_peer = self.calls.iter().filter(|((of, _), _)| *of == peer);
        of_peer.fold((0, 0), |sum, (_, calls)| {
            (sum.0 + calls.count, sum.1 + calls.bytes)
        })
    }

    /// When the first call of this name was sent, after the round began.
    fn first(&self, call: &str) -> Duration {
        let mut named = self.calls.iter().filter(|((_, name), _)| *name == call);
        named.next().unwrap().1.first
    }
}

const STEPS: [(Step, &str); 13] = [
    (Step::Contacts, "contacts"),
    (Step::Deadlines, "deadlines"),
    (Step::Reap, "reap"),
    (Step::Settle, "settle"),
    (Step::Targets, "targets"),
    (Step::Quota, "quota"),
    (Step::Prune, "prune"),
    (Step::Expire, "expire"),
    (Step::Retired, "retired"),
    (Step::Notices, "notices"),
    (Step::Replicas, "replicas"),
    (Step::Handoffs, "handoffs"),
    (Step::Evacuations, "evacuations"),
];

impl Cell {
    async fn new(size: Size) -> Self {
        let rig = Rig::live(Settings::default());
        let of = &rig.ctx;
        let began = tokio::time::Instant::now();
        let meter = Arc::new(Meter(Mutex::new((began, Tally::new()))));
        let counted = |api: &FakeApi| Counted {
            of: api.clone(),
            meter: meter.clone(),
        };
        let derived = Arc::new(Counted {
            of: MemoryBackend::new(T0),
            meter: meter.clone(),
        });
        let config = || DerivedConfig::admin_worker("cp");
        let ctx = Arc::new(Context {
            settings: of.settings.clone(),
            store: Counted {
                of: rig.store.clone(),
                meter: meter.clone(),
            },
            registry: RegistryFeed::default(),
            nodes: Counted {
                of: rig.nodes.clone(),
                meter: meter.clone(),
            },
            warm: Some(counted(&rig.api)),
            migrator: Some(counted(&rig.api)),
            facts: Counted {
                of: rig.facts.clone(),
                meter: meter.clone(),
            },
            quota: QuotaCounter::new(derived.clone(), config()).unwrap(),
            deadlines: DeadlineMirror::new(derived.clone(), config()),
            directory: DirectoryReader::new(derived, config()),
            clock: of.clock.clone(),
            tenure: crate::tenure::Tenure::new(
                of.settings.cell_id.clone(),
                "admin-a".to_owned(),
                of.settings.lease_ttl,
                of.clock.clone(),
            ),
            metrics: of.metrics,
            toolkit_seal: of.toolkit_seal.clone(),
        });
        let cell = Cell {
            size,
            rig,
            ctx,
            meter,
            policies: Arc::default(),
        };
        cell.fill();
        cell.speak(&BTreeMap::new());
        cell.claim().await;
        cell
    }

    fn fill(&self) {
        let size = self.size;
        let record = |at: usize| NodeRecord {
            node_tag: format!("n{at:07}"),
            ..node_record(&node_name(at), at as u128 + 1, true)
        };
        let policy = |at: usize| TenantPolicy {
            tenant_id: tenant_name(at),
            quota_mode: QuotaMode::Approx,
            quota_limit: 100,
            ..TenantPolicy::default()
        };
        let profile = |at: usize| StoreWarmProfile {
            tenant_id: tenant_name(at % size.tenants),
            id: format!("p{at}"),
            source: WarmSource::BootStart(BootStart {
                template: format!("tpl{at}"),
                ..BootStart::default()
            }),
            count: 2,
            ..StoreWarmProfile::default()
        };
        let mut store = self.rig.store.state.lock();
        store.registry = (0..size.nodes).map(record).collect();
        store.policy = TenantPolicySnapshot {
            revision: 1,
            policies: (0..size.tenants).map(policy).collect(),
            warm_profiles: (0..size.profiles).map(profile).collect(),
            ..TenantPolicySnapshot::default()
        };
        let resolution = |at: usize| {
            let ready = WarmResolution {
                state: WarmResolutionState::Ready,
                key: Some(format!("key{at}")),
                message: String::new(),
            };
            (format!("tpl{at}"), ready)
        };
        let mut api = self.rig.api.state.lock();
        api.resolutions = (0..size.profiles).map(resolution).collect();
        let tag = |at| NodeTag::parse(&format!("n{at:07}")).unwrap();
        api.makers = (size.silent..size.nodes).map(tag).collect();
        // No API server heard the silent nodes for two hours.
        let heard = |at| {
            let ago = if at < size.silent { 7_200_000 } else { 1_000 };
            (node_name(at), ago)
        };
        api.heard = vec![Some((0..size.nodes).map(heard).collect()); 2];
        let mut nodes = self.rig.nodes.state.lock();
        nodes.answers_take = (0..size.silent).map(|at| (node_name(at), NEVER)).collect();
        let mut facts = self.rig.facts.state.lock();
        facts.probes = (0..size.silent)
            .map(|at| (identity(&node_name(at), at as u128 + 1), Probe::Unreachable))
            .collect();
        facts.dials = (0..size.silent)
            .map(|at| {
                let node = identity(&node_name(at), at as u128 + 1);
                (node, Dialled::Silent)
            })
            .collect();
    }

    /// Every node but the silent ones reports now what it runs, and the stock of each tenant and
    /// key that `stock` puts on it. One sandbox in ten moved once.
    fn speak(&self, stock: &BTreeMap<usize, Vec<(String, String)>>) {
        let Size {
            nodes,
            sandboxes,
            tenants,
            silent,
            ..
        } = self.size;
        let now = self.rig.clock.now_ms();
        let mut facts = self.rig.facts.state.lock();
        let is_first = facts.views.is_empty();
        if is_first {
            facts.views = (0..nodes)
                .map(|at| {
                    let mut view = view(&node_name(at), at as u128 + 1, now);
                    let ids = (at..sandboxes).step_by(nodes);
                    let roster = ids.map(|n| {
                        let tenant = tenant_name(n % tenants);
                        let id = sid(&tenant, n as u128 + 1);
                        let ends = Some(T0 + 86_400_000);
                        let mut s = sandbox(&id, &tenant, RosterState::Running, ends);
                        s.tenancy = u64::from(n % 10 == 0);
                        s
                    });
                    let mut roster: Vec<_> = roster.collect();
                    roster.sort_by(|a, b| a.sandbox_id.cmp(&b.sandbox_id));
                    view.roster = Some(Arc::new(roster));
                    view
                })
                .collect();
        }
        for (at, view) in facts.views.iter_mut().enumerate().skip(silent) {
            view.last_frame_ms = Some(now);
            view.report_ms = Some(now);
            let mut held: BTreeMap<&(String, String), u64> = BTreeMap::new();
            for of in stock.get(&at).into_iter().flatten() {
                *held.entry(of).or_default() += 1;
            }
            let holdings = held
                .iter()
                .map(|((tenant, key), ready)| warm(tenant, key, *ready, 0, Some(10)));
            view.warm = Arc::new(holdings.collect());
        }
    }

    async fn claim(&self) {
        self.ctx.tenure.claim(&self.rig.store).await;
        assert!(self.ctx.tenure.current().is_some());
    }

    /// Lets `secs` go by while the worker keeps its tenure and the nodes speak.
    async fn wait(&self, secs: u64, stock: &BTreeMap<usize, Vec<(String, String)>>) {
        for _ in 0..secs.div_ceil(5) {
            tokio::time::sleep(Duration::from_secs(5)).await;
            self.claim().await;
        }
        self.speak(stock);
    }

    async fn measure(&self, name: &'static str, round: impl Future<Output = ()>) -> Round {
        let seconds = &self.ctx.metrics.step_seconds;
        let before = STEPS.map(|(step, _)| seconds.sum_of(step));
        self.meter.take();
        let started = tokio::time::Instant::now();
        let began = std::time::Instant::now();
        // The worker claims beside its rounds.
        let claims = async {
            loop {
                tokio::time::sleep(Duration::from_secs(5)).await;
                self.claim().await;
            }
        };
        tokio::select! {
            () = round => {}
            () = claims => {}
        }
        let work = began.elapsed();
        let took = started.elapsed();
        let step = |((step, name), before): ((Step, &'static str), u64)| {
            let nanos = seconds.sum_of(step) - before;
            (name, Duration::from_nanos(nanos))
        };
        let steps = STEPS.into_iter().zip(before).map(step);
        Round {
            name,
            took,
            work,
            steps: steps.filter(|(_, took)| !took.is_zero()).collect(),
            calls: self.meter.take(),
        }
    }

    /// The resumes whose replica died, each at the node of its number: those of the silent nodes
    /// are read first.
    fn leave_resumes(&self) {
        let size = self.size;
        let now = self.rig.clock.now_ms();
        let pending = |n: usize| {
            let at = n % size.nodes;
            SandboxAnchor::ActiveAnchor(ActiveAnchor {
                sandbox_id: sid(&tenant_name(n % size.tenants), (1_000_000 + n) as u128),
                tenancy: "2".to_owned(),
                owner: node_record(&node_name(at), at as u128 + 1, true).instance,
                pending: Some(PendingRestore {
                    operation_id: Uuid::from_bytes((n as u128 + 1).to_be_bytes()),
                    assigned_at: now - 60_000,
                    lease_until: now + 600_000,
                    ..PendingRestore::default()
                }),
                ..ActiveAnchor::default()
            })
        };
        let mut anchors: Vec<_> = (0..size.operations).map(pending).collect();
        anchors.sort_by_key(crate::testkit::id_of);
        let ids = anchors.iter().map(crate::testkit::id_of);
        let running = ids.map(|id| (id, NodeRestoreState::Running)).collect();
        self.rig.nodes.state.lock().restore_status = running;
        self.rig.store.state.lock().pending_anchors = anchors;
    }

    /// The accepted startup builds, each at the node of its number, and what comes of them.
    fn accept_builds(&self) {
        let size = self.size;
        let format = || RestoreFormat {
            family: "fc".to_owned(),
            revision: 1,
            virt: None,
            guest_link: None,
        };
        for n in 0..size.operations {
            let at = size.silent + n % (size.nodes - size.silent);
            let mut request = NodeTemplatePrepareRequest {
                // The fake nodes give every build the one checkpoint.
                artifact_id: "ck".to_owned(),
                sandbox_id: format!("build{n}"),
                ..NodeTemplatePrepareRequest::default()
            };
            request.workload.start = NodeStart::NodeBootRegistered(NodeBootRegistered {
                registered: RegisteredTemplateRef {
                    artifact_id: format!("version{n}"),
                    ..RegisteredTemplateRef::default()
                },
                ..NodeBootRegistered::default()
            });
            let mut op = operation(OperationKind::TemplatePrepare, n as u128 + 1);
            op.tenant_id = tenant_name(n % size.tenants);
            request.mutation.operation_id = op.operation_id;
            op.coordinator_plan = Some(CoordinatorPlan {
                target_node: Some(node_record(&node_name(at), at as u128 + 1, true).instance),
                template_prepare_request: Some(request),
                ..CoordinatorPlan::default()
            });
            self.rig.store.add_operation(op);
        }
        let mut nodes = self.rig.nodes.state.lock();
        nodes.made = Some(NodeOperationDisposition {
            disposition: Disposition::Applied,
            phase: NodeOperationPhase::Applied,
            pause_sealed: Some(NodePauseSealed {
                artifact: SealedArtifactDescriptor {
                    artifact_id: "ck".to_owned(),
                    cpu_template: "intel-v1".to_owned(),
                    restore_format: format(),
                    ..SealedArtifactDescriptor::default()
                },
                ..NodePauseSealed::default()
            }),
            ..NodeOperationDisposition::default()
        });
        nodes.publication = Some(NodePublicationStatus {
            phase: NodePublicationPhase::Published,
            manifest: Some(ArtifactManifest::default()),
            manifest_digest: Some("sha256:00".to_owned()),
            durable_location: Some("origin://o/roots/x".to_owned()),
            copies: Some(Vec::new()),
            object_count: Some(0),
            ..NodePublicationStatus::default()
        });
        let mut store = self.rig.store.state.lock();
        store.ready_record.restore_format = Some(format());
        store.ready_record.cpu_template = Some("intel-v1".to_owned());
    }

    fn open_builds(&self) -> usize {
        let store = self.rig.store.state.lock();
        let open = |view: &&InternalOperationView| view.status != OperationStatus::Completed;
        store.operations.values().filter(open).count()
    }

    /// The first open build, for a run that has no end.
    fn told(&self) -> String {
        let store = self.rig.store.state.lock();
        let open = |view: &&InternalOperationView| view.status != OperationStatus::Completed;
        let first = store.operations.values().find(open);
        format!(
            "{:?}",
            first.map(|view| (view.status, view.phase, &view.error))
        )
    }

    /// The stock that the warm controller made, by node.
    fn stock(&self) -> BTreeMap<usize, Vec<(String, String)>> {
        let mut stock: BTreeMap<usize, Vec<_>> = BTreeMap::new();
        for (id, tenant, key) in &self.rig.api.state.lock().made {
            let tag = SandboxId::parse(id).unwrap().tag();
            let at = tag.as_str()[1..].parse().unwrap();
            let on_node = stock.entry(at).or_default();
            on_node.push((tenant.clone(), key.clone()));
        }
        stock
    }
}

/// Every round of a cell of `size`, each first as a new holder runs it, and then with nothing
/// changed since.
async fn rounds(size: Size) -> Vec<Round> {
    let cell = Cell::new(size).await;
    let ctx = &cell.ctx;
    let nothing = BTreeMap::new();
    let mut rounds = Vec::new();

    let contacts = ContactRound::new(Arc::clone(ctx));
    let judgement = MasterRound::new(Arc::clone(ctx), Arc::clone(&cell.policies));
    let moves = MoveRound::new(Arc::clone(ctx));
    let warm = WarmController::new(
        Arc::clone(ctx),
        Arc::clone(&cell.policies),
        ProcessEpoch::new_v7(),
    );
    let round = async || contacts.round().await.unwrap();
    rounds.push(cell.measure("contacts, first", round()).await);
    cell.wait(30, &nothing).await;
    rounds.push(cell.measure("contacts, later", round()).await);

    cell.leave_resumes();
    let round = async || judgement.round().await.unwrap();
    rounds.push(cell.measure("judgement, takeover", round()).await);
    cell.rig.store.state.lock().pending_anchors.clear();
    cell.wait(30, &nothing).await;
    rounds.push(cell.measure("judgement, at rest", round()).await);

    let round = async || moves.round().await.unwrap();
    rounds.push(cell.measure("moves, at rest", round()).await);

    let round = async || {
        let report = warm.round().await.unwrap();
        assert!(!report.cut && !report.blind, "{report:?}");
    };
    cell.speak(&nothing);
    rounds.push(cell.measure("warm, first", round()).await);
    // A shortage counts once it was seen twice.
    cell.wait(10, &nothing).await;
    rounds.push(cell.measure("warm, stocking", round()).await);
    let stock = cell.stock();
    assert_eq!(
        stock.values().map(Vec::len).sum::<usize>(),
        2 * size.profiles
    );
    cell.wait(10, &stock).await;
    rounds.push(cell.measure("warm, at rest", round()).await);

    // For longer than a node may be silent.
    cell.wait(3_700, &stock).await;
    let round = async || judgement.round().await.unwrap();
    rounds.push(
        cell.measure("judgement, nodes silent for an hour", round())
            .await,
    );

    cell.accept_builds();
    let builds = async {
        let reconciler = Arc::new(Reconciler::new(Arc::clone(ctx), "w/1".to_owned()));
        let (_stop, stopped) = tokio::sync::watch::channel(false);
        let mut sweep = tokio::time::interval(Duration::from_secs(5));
        let dispatch = reconciler.dispatch(stopped);
        tokio::pin!(dispatch);
        loop {
            tokio::select! {
                () = &mut dispatch => {}
                _ = sweep.tick() => reconciler.round().await.map(drop).unwrap(),
                () = tokio::time::sleep(Duration::from_millis(100)) => {
                    if cell.open_builds() == 0 {
                        return;
                    }
                    let ran = cell.meter.0.lock().0.elapsed();
                    assert!(ran < LAST, "builds are open after {ran:?}: {}", cell.told());
                }
            }
        }
    };
    rounds.push(cell.measure("builds, until all ended", builds).await);
    rounds
}

const PEERS: [&str; 4] = ["store", "Redis", "nodes", "API servers"];

fn table(size: Size, rounds: &[Round]) -> String {
    let mut text = format!("{size:?}\n");
    text += "| Round | Store | Redis | Nodes | API servers | Sent | Time | Longest step | Work |\n";
    text += "|---|---|---|---|---|---|---|---|---|\n";
    for round in rounds {
        let sent = PEERS.map(|peer| round.sent_to(peer));
        let [store, redis, nodes, api] = sent.map(|(calls, _)| calls);
        let kib = sent.map(|(_, bytes)| bytes).iter().sum::<usize>() / 1_024;
        let longest = round.steps.iter().max_by_key(|(_, took)| *took);
        let step = longest.map_or(String::new(), |(name, took)| format!("{name} {took:?}"));
        let (name, took, work) = (round.name, round.took, round.work);
        writeln!(
            text,
            "| {name} | {store} | {redis} | {nodes} | {api} | {kib} KiB | {took:?} | {step} | {work:?} |"
        )
        .unwrap();
    }
    for round in rounds {
        writeln!(text, "{}: {:?}", round.name, round.steps).unwrap();
        for ((peer, call), calls) in &round.calls {
            writeln!(text, "    {peer} {call}: {calls:?}").unwrap();
        }
    }
    text
}

/// A round that costs more than this sends a call for each of something that it sent one call for
/// all of, or sends again what its peer holds.
#[tokio::test(start_paused = true)]
async fn a_round_costs_a_small_cell_no_more_calls_than_this() {
    let rounds = rounds(SMALL).await;
    let table = table(SMALL, &rounds);
    println!("{table}");
    let (nodes, profiles, open) = (SMALL.nodes, SMALL.profiles, SMALL.operations);
    let most = [
        ("contacts, first", [2, nodes, 0, 0]),
        ("contacts, later", [2, 0, 0, 0]),
        ("judgement, takeover", [13 + open, 1, nodes + open, 0]),
        ("judgement, at rest", [10, 1, 0, 0]),
        ("moves, at rest", [4, 0, 0, 0]),
        ("warm, first", [0, 0, 0, profiles]),
        // The names are asked again, and each profile lacks two.
        ("warm, stocking", [0, 0, 0, 3 * profiles]),
        ("warm, at rest", [0, 0, 0, 0]),
        ("judgement, nodes silent for an hour", [12, 1, 0, 0]),
        ("builds, until all ended", [5 + 10 * open, 0, 5 * open, 0]),
    ];
    assert_eq!(rounds.len(), most.len());
    for (round, (name, most)) in rounds.iter().zip(most) {
        assert_eq!(round.name, name);
        for (peer, most) in PEERS.iter().zip(most) {
            let (calls, _) = round.sent_to(peer);
            assert!(calls <= most, "{name}: {calls} calls to {peer}\n{table}");
        }
    }
}

/// The figures of a large cell, and that each round of it ends within its period.
#[tokio::test(start_paused = true)]
#[ignore = "it prints a table and takes a quarter of a minute: run it when a round changes"]
async fn a_large_cell_keeps_its_periods() {
    let rounds = rounds(LARGE).await;
    println!("{}", table(LARGE, &rounds));
    let round = |name: &str| rounds.iter().find(|round| round.name == name).unwrap();
    let settings = Settings::default();
    assert!(round("contacts, first").took < settings.snapshot_interval);
    assert!(round("judgement, at rest").took < settings.interval);
    assert!(round("moves, at rest").took < settings.interval);
    for name in ["warm, first", "warm, stocking", "warm, at rest"] {
        assert!(round(name).took < settings.warm.interval, "{name}");
    }
    let settled = round("judgement, takeover").first("put_anchor");
    assert!(settled < Duration::from_secs(10), "{settled:?}");
}
