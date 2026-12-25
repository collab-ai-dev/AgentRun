//! The simulation: one cell in one process. Simulated nodes, scheduler replicas running the
//! production placement engine, admin workers running the production worker, the production
//! store's logic and the derived state's memory backend, driven by one seeded interleaving.
//! After every step the invariants are checked; at the end the run answers its report.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use agentrun_cp_admin::config::Settings;
use agentrun_cp_derived::{DerivedConfig, MemoryBackend, QuotaCounter};
use agentrun_identity::{
    InstanceId, NodeId, NodeTag, OperationId, ProcessEpoch, SandboxId, SchedulerInstanceId,
    TenantId, Uuid,
};
use agentrun_internal_api::models::{
    self, NodeInstanceKey, NodeRecord, StoreWarmProfileSet, TenantPolicy, WarmSource,
};
use agentrun_scheduling::{
    ApproximateQuota, PlacementSettings, QuotaMode, RedisDegrade, Share, TenantTerms, UnixMs,
    WarmKeyText, Weight,
};
use snafu::ResultExt;

use crate::admin::{AdminLoop, AdminParts, AdminProcess, KEY_PREFIX};
use crate::client::CreateRecord;
use crate::error::{
    DerivedSnafu, EncodeSnafu, IdentitySnafu, Result, RuntimeSnafu, SchedulingSnafu, config,
};
use crate::event::{Event, Fault};
use crate::facts::{ChannelReporter, WireCatalog};
use crate::interleaving::Interleaving;
use crate::invariants::{Violation, ViolationKind};
use crate::net::Call;
use crate::node::{EndReason, FailureClass, NodeSpec, SimNode};
use crate::replica::Replica;
use crate::report::{FairnessSampler, Report, Stats};
use crate::store::{SimStore, StoreFaults};
use crate::time::SimClock;
use crate::workload::{Arrivals, Episodes, Scripted, SimConfig, TenantPlan, Workload};

/// The beat every simulated node states, in seconds: that of a real one.
pub const BEAT_SECS: u64 = agentrun_domain::NODE_BEAT.as_secs();
/// The delay of one message between two processes, at least.
pub const LATENCY_MIN_MS: u64 = 1;
/// The delay of one message between two processes, at most.
pub const LATENCY_MAX_MS: u64 = 4;
/// How long a node waits to report a change, folding what changes meanwhile.
pub const REPORT_DEBOUNCE_MS: u64 = 5;
/// The most violations a report keeps whole; the rest are counted.
pub const MAX_VIOLATIONS_KEPT: usize = 64;

/// One tenant of a run.
#[derive(Clone, Debug, PartialEq)]
pub struct Tenant {
    /// Its ID.
    pub id: TenantId,
    /// What the workload gave it.
    pub plan: TenantPlan,
    /// Its scheduling terms.
    pub terms: TenantTerms,
    /// Its approximate quota.
    pub quota: ApproximateQuota,
    /// The policy the store holds.
    pub policy: TenantPolicy,
    /// The key of its warm profile's stock, where it has one.
    pub warm_key: Option<WarmKeyText>,
    /// Its warm profile's source.
    pub warm_source: Option<WarmSource>,
}

/// What the run knows of one sandbox that ever existed: the ground truth the invariants read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SandboxLife {
    /// The node that held it.
    pub node: usize,
    /// Its tenant.
    pub tenant: TenantId,
    /// The create that made it.
    pub operation: OperationId,
    /// The create that took it, for warm stock.
    pub taken_by: Option<OperationId>,
    /// When it was taken.
    pub taken_at: Option<UnixMs>,
    /// Whether it is warm stock not taken.
    pub warm: bool,
    /// When its node admitted it.
    pub born: UnixMs,
    /// When it became ready.
    pub ready: Option<UnixMs>,
    /// When its node ends it.
    pub expires_at: Option<UnixMs>,
    /// When and why it ended.
    pub ended: Option<(UnixMs, EndReason)>,
}

/// Where a traced run writes its lines: the instant since the start and the line.
pub type Tracer = dyn FnMut(u64, &str);

/// An ordered stream between two processes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stream {
    /// A node's frames to a replica over its placement channel.
    ToReplica {
        /// The node.
        node: usize,
        /// The replica.
        replica: usize,
    },
    /// A replica's messages to a node over its placement channel.
    ToNode {
        /// The replica.
        replica: usize,
        /// The node.
        node: usize,
    },
    /// A node's frames to an admin worker over its fact stream.
    ToAdmin {
        /// The node.
        node: usize,
        /// The admin worker.
        admin: usize,
    },
}

impl Stream {
    /// The node at one end.
    pub fn node(self) -> usize {
        match self {
            Stream::ToReplica { node, .. }
            | Stream::ToNode { node, .. }
            | Stream::ToAdmin { node, .. } => node,
        }
    }

    pub(crate) fn key(self) -> (u8, usize, usize) {
        match self {
            Stream::ToReplica { node, replica } => (0, node, replica),
            Stream::ToNode { replica, node } => (1, replica, node),
            Stream::ToAdmin { node, admin } => (2, node, admin),
        }
    }
}

/// The phase of a run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Creates arrive and faults start.
    Load,
    /// No new create or fault; everything heals.
    Settle,
}

/// A run of the simulator.
pub struct Simulation {
    pub(crate) config: SimConfig,
    pub(crate) q: Interleaving<Event>,
    pub(crate) clock: SimClock,
    pub(crate) runtime: tokio::runtime::Runtime,
    pub(crate) store: SimStore,
    pub(crate) derived: Arc<MemoryBackend>,
    derived_at: UnixMs,
    pub(crate) quota: QuotaCounter<MemoryBackend>,
    pub(crate) catalog: WireCatalog,
    pub(crate) placement: PlacementSettings,
    pub(crate) admin_settings: Settings,
    pub(crate) tenants: Vec<Tenant>,
    pub(crate) terms: BTreeMap<TenantId, TenantTerms>,
    arrival_weights: Vec<(usize, u64)>,
    pub(crate) nodes: Vec<SimNode>,
    pub(crate) reporters: BTreeMap<(usize, usize), (u64, ChannelReporter)>,
    pub(crate) report_due: BTreeSet<usize>,
    pub(crate) replicas: Vec<Replica>,
    pub(crate) admins: Vec<AdminProcess>,
    pub(crate) calls: BTreeMap<u64, Call>,
    pub(crate) next_call: u64,
    pub(crate) creates: BTreeMap<OperationId, CreateRecord>,
    pub(crate) given: BTreeMap<SandboxId, OperationId>,
    pub(crate) strays: BTreeSet<SandboxId>,
    /// The create each unanswered take was made for, by the take's operation: the create goes on
    /// under another.
    pub(crate) lost_takes: BTreeMap<OperationId, OperationId>,
    /// The unanswered takes whose search ended without an answer: their sandboxes live to their
    /// TTL.
    pub(crate) unsettled_takes: BTreeSet<OperationId>,
    pub(crate) killing: BTreeSet<SandboxId>,
    /// Sandboxes whose tenant ends them, until the kill is answered and their charge goes back.
    pub(crate) returning: BTreeSet<SandboxId>,
    pub(crate) lives: BTreeMap<SandboxId, SandboxLife>,
    pub(crate) alive: BTreeSet<SandboxId>,
    pub(crate) unregistered: BTreeSet<usize>,
    pub(crate) faulted: BTreeMap<(usize, usize), (Fault, UnixMs)>,
    /// Every fault of the run so far, drawn or scripted, as a script would name it.
    pub(crate) begun: Vec<Scripted>,
    pub(crate) phase: Phase,
    pub(crate) start: UnixMs,
    pub(crate) load_end: UnixMs,
    pub(crate) end: UnixMs,
    pub(crate) stats: Stats,
    pub(crate) violations: Vec<Violation>,
    pub(crate) violation_count: u64,
    pub(crate) fairness: FairnessSampler,
    pub(crate) next_replica: usize,
    arrivals: Arrivals,
    pub(crate) quota_log: crate::quota::QuotaLog,
    pub(crate) checks: crate::invariants::Checks,
    pub(crate) streams: BTreeMap<(u8, usize, usize), UnixMs>,
    tracer: Option<Box<Tracer>>,
    pub(crate) held: BTreeMap<(u8, usize, usize), (Stream, Vec<Event>)>,
    pub(crate) local_buckets: BTreeMap<(usize, TenantId), agentrun_scheduling::TokenBucket>,
}

impl std::fmt::Debug for Simulation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Simulation")
            .field("workload", &self.config.workload)
            .field("seed", &self.config.seed)
            .field("now", &self.clock.now())
            .finish_non_exhaustive()
    }
}

fn node_record(node: &SimNode) -> Result<NodeRecord> {
    let allocatable: serde_json::Map<String, serde_json::Value> = node
        .spec
        .allocatable()
        .iter()
        .map(|(name, quantity)| (name.as_str().to_owned(), serde_json::Value::from(quantity)))
        .collect();
    let descriptors: Vec<&String> = allocatable.keys().collect();
    let value = serde_json::json!({
        "instance": {
            "node_id": node.node_id.as_str(),
            "instance_uid": node.incarnation.to_string(),
        },
        "node_tag": node.tag.as_str(),
        "control_address": format!("https://{}.sim:7001", node.node_id),
        "data_plane_address": format!("https://{}.sim:7002", node.node_id),
        "fact_address": format!("https://{}.sim:7003", node.node_id),
        "admitted": true,
        "beat_interval_secs": node.spec.beat_secs,
        "updated_at": 0,
        "catalog": {"revision": 1, "descriptors": descriptors},
        "capabilities": ["virt.hardware"],
        "allocatable": allocatable,
        "network": {
            "egress_connect_v4": true, "egress_connect_v6": false, "nat64": false,
            "native_guest_families": ["ipv4"], "dns": true, "mtu": 1500,
            "probe_generation": 1, "observed_at": 0, "valid_until": 0
        },
        "cpu": {
            "vendor": "sim", "family": "6", "model": "1",
            "current_template": "sim", "qualified_templates": ["sim"]
        },
        "restore_format": null,
        "remote_memory": [],
        "rootfs": []
    });
    serde_json::from_value(value).context(EncodeSnafu {
        what: "node record",
    })
}

fn policy_of(tenant: &str, plan: &TenantPlan) -> Result<TenantPolicy> {
    let (mode, limit, margin) = match plan.quota {
        Some((limit, margin)) => ("approx", limit, margin),
        None => ("off", 0, 0),
    };
    let value = serde_json::json!({
        "tenant_id": tenant,
        "auth_epoch": 1,
        "revoked": false,
        "quota_mode": mode,
        "quota_limit": limit,
        "quota_margin": margin,
        "redis_degrade": if plan.fail_closed { "fail_closed" } else { "local_rate_limit" },
        "local_bucket_capacity": 2,
        "local_refill_per_second": 0.5,
        "archive_target": "none",
        "archive_after_secs": 0,
        "artifact_sharing": "none",
        "fork_max": 16,
        "sandbox_vcpus_max": 64,
        "sandbox_mem_mib_max": 262_144,
        "default_class": "best_effort",
        "max_class": "latency_sensitive",
        "remote_memory": [],
        "rootfs": [],
        "virt": "any",
        "updated_at": 0
    });
    serde_json::from_value(value).context(EncodeSnafu {
        what: "tenant policy",
    })
}

impl Simulation {
    /// A run of `config`, set up and not started.
    pub fn new(config: SimConfig) -> Result<Self> {
        config.check()?;
        let clock = SimClock::new();
        let mut q = Interleaving::new(config.seed);
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .context(RuntimeSnafu)?;
        let store = SimStore::open(clock.clone(), q.rng().fork(1))?;
        let derived = Arc::new(MemoryBackend::new(clock.now_i64()));
        let quota = QuotaCounter::new(Arc::clone(&derived), DerivedConfig::api_server(KEY_PREFIX))
            .context(DerivedSnafu {
                what: "the API servers' quota counter",
            })?;
        let catalog = WireCatalog::standard()?;
        let placement = config.placement;
        let admin_settings = admin_settings(config.workload);
        admin_settings.check().context(crate::error::AdminSnafu {
            what: "the admin worker's settings",
        })?;
        let now = clock.now();
        let start = now;
        let load_end = now.plus(millis(config.load));
        let end = load_end.plus(millis(config.settle));
        let arrivals = Arrivals::new(config.rate_per_sec, start, q.rng().fork(2));
        let mut sim = Simulation {
            fairness: FairnessSampler::default(),
            config,
            q,
            clock,
            runtime,
            store,
            derived,
            derived_at: now,
            quota,
            catalog,
            placement,
            admin_settings,
            tenants: Vec::new(),
            terms: BTreeMap::new(),
            arrival_weights: Vec::new(),
            nodes: Vec::new(),
            reporters: BTreeMap::new(),
            report_due: BTreeSet::new(),
            replicas: Vec::new(),
            admins: Vec::new(),
            calls: BTreeMap::new(),
            next_call: 0,
            creates: BTreeMap::new(),
            given: BTreeMap::new(),
            strays: BTreeSet::new(),
            lost_takes: BTreeMap::new(),
            unsettled_takes: BTreeSet::new(),
            killing: BTreeSet::new(),
            returning: BTreeSet::new(),
            lives: BTreeMap::new(),
            alive: BTreeSet::new(),
            unregistered: BTreeSet::new(),
            faulted: BTreeMap::new(),
            begun: Vec::new(),
            phase: Phase::Load,
            start,
            load_end,
            end,
            stats: Stats::default(),
            violations: Vec::new(),
            violation_count: 0,
            next_replica: 0,
            arrivals,
            quota_log: crate::quota::QuotaLog::default(),
            checks: crate::invariants::Checks::default(),
            streams: BTreeMap::new(),
            tracer: None,
            held: BTreeMap::new(),
            local_buckets: BTreeMap::new(),
        };
        sim.set_up_tenants()?;
        sim.set_up_nodes()?;
        sim.set_up_replicas()?;
        sim.set_up_admins()?;
        sim.schedule_start();
        Ok(sim)
    }

    fn set_up_tenants(&mut self) -> Result<()> {
        let plans = self.config.tenants.clone();
        for (i, plan) in plans.iter().enumerate() {
            let drawn = self.q.rng().below(2_821_109_907_456);
            let Some(drawn) = TenantId::from_value(drawn) else {
                return config("a tenant ID out of range");
            };
            let record = self.store.register_tenant(&format!("tenant-{i}"), drawn)?;
            let id =
                TenantId::parse(&record.tenant_id).context(IdentitySnafu { what: "tenant" })?;
            let policy = self
                .store
                .put_policy(&policy_of(&record.tenant_id, plan)?)?;
            let terms = TenantTerms {
                weight: Weight::new(plan.weight).context(SchedulingSnafu {
                    what: "a tenant's weight",
                })?,
                max_queued_operations: plan.max_queued,
                max_admitted_operations: plan.max_admitted,
                max_running_sandboxes: plan.max_running,
                guaranteed_share: None,
                max_share: Share::WHOLE,
            }
            .validate()
            .context(SchedulingSnafu {
                what: "a tenant's terms",
            })?;
            let quota = match plan.quota {
                Some((limit, margin)) => ApproximateQuota {
                    mode: QuotaMode::Approx,
                    limit,
                    margin,
                    degrade: if plan.fail_closed {
                        RedisDegrade::FailClosed
                    } else {
                        RedisDegrade::LocalRateLimit
                    },
                },
                None => ApproximateQuota::default(),
            };
            let (warm_key, warm_source) = if plan.warm_count > 0 {
                let source = WarmSource::BootStart(models::BootStart {
                    kind: models::boot_start::Kind::Boot,
                    template: format!("{}/base", record.tenant_id),
                    vcpus: Some(plan.vcpus),
                    mem_mib: Some(plan.mem_mib),
                    vcpus_resize: None,
                    mem_resize: None,
                });
                self.store.put_profile(
                    &record.tenant_id,
                    "pool",
                    &StoreWarmProfileSet {
                        source: source.clone(),
                        count: plan.warm_count,
                        frozen_count: None,
                        network: None,
                        budget: u64::from(u32::MAX),
                    },
                )?;
                let key = WarmKeyText::parse(&format!(
                    "boot-{}-{}x{}",
                    record.tenant_id, plan.vcpus, plan.mem_mib
                ))
                .context(SchedulingSnafu { what: "a warm key" })?;
                (Some(key), Some(source))
            } else {
                (None, None)
            };
            self.terms.insert(id, terms);
            self.arrival_weights.push((i, u64::from(plan.arrivals)));
            self.tenants.push(Tenant {
                id,
                plan: *plan,
                terms,
                quota,
                policy,
                warm_key,
                warm_source,
            });
        }
        Ok(())
    }

    pub(crate) fn mint_incarnation(&mut self) -> InstanceId {
        let boot = Uuid::from_bytes(self.q.rng().bytes16());
        InstanceId::from_boot(self.clock.now().0 / 1_000, boot)
    }

    fn set_up_nodes(&mut self) -> Result<()> {
        let f = self.config.faults;
        let class = FailureClass {
            host_fault_ppm: f.host_fault_ppm,
            guest_fault_ppm: f.guest_fault_ppm,
            busy_ppm: f.busy_ppm,
            ..FailureClass::HEALTHY
        };
        let spec = NodeSpec {
            vcpus: self.config.node_vcpus,
            memory_mib: self.config.node_memory_mib,
            slots: self.config.node_slots,
            beat_secs: BEAT_SECS,
        };
        for i in 0..self.config.nodes {
            let node_id =
                NodeId::parse(&format!("node-{i}")).context(IdentitySnafu { what: "node ID" })?;
            let Some(tag) = NodeTag::from_value(1 + i as u64) else {
                return config("too many nodes for their tags");
            };
            let incarnation = self.mint_incarnation();
            let rng = self.q.rng().fork(100 + i as u64);
            let node = SimNode::new(
                i,
                node_id,
                tag,
                incarnation,
                spec,
                class,
                rng,
                self.clock.now(),
            );
            let record = node_record(&node)?;
            self.store.register_node(&record).map_err(|e| {
                crate::error::ConfigSnafu {
                    reason: e.to_string(),
                }
                .build()
            })?;
            self.nodes.push(node);
        }
        Ok(())
    }

    /// Registers a node's incarnation as its API server does after a boot.
    pub(crate) fn register(&mut self, node: usize) -> bool {
        let registered = node_record(&self.nodes[node])
            .ok()
            .is_some_and(|record| self.store.register_node(&record).is_ok());
        if registered {
            self.unregistered.remove(&node);
        } else {
            self.unregistered.insert(node);
        }
        registered
    }

    fn set_up_replicas(&mut self) -> Result<()> {
        for i in 0..self.config.replicas {
            let scheduler =
                SchedulerInstanceId::from_uuid(Uuid::from_bytes(self.q.rng().bytes16()));
            let replica = Replica::new(
                i,
                1,
                scheduler,
                self.placement,
                &self.terms,
                self.clock.now(),
            )?;
            self.replicas.push(replica);
        }
        Ok(())
    }

    pub(crate) fn admin_parts(&self) -> AdminParts {
        AdminParts {
            settings: Settings {
                worker_id: "admin".to_owned(),
                ..self.admin_settings.clone()
            },
            store: self.store.clone(),
            derived: Arc::clone(&self.derived),
            clock: self.clock.clone(),
            warm: self.tenants.iter().any(|t| t.warm_key.is_some()),
            quota_log: self.quota_log.clone(),
        }
    }

    fn set_up_admins(&mut self) -> Result<()> {
        for i in 0..self.config.admins {
            let epoch = ProcessEpoch::from_uuid(Uuid::from_bytes(self.q.rng().bytes16()));
            let admin = AdminProcess::start(i, 1, epoch, self.admin_parts())?;
            self.admins.push(admin);
        }
        Ok(())
    }

    fn schedule_start(&mut self) {
        let now = self.clock.now();
        for i in 0..self.nodes.len() {
            let incarnation = self.nodes[i].incarnation;
            let jitter = self.q.rng().below(BEAT_SECS * 1_000);
            self.q.at(
                now.plus(jitter),
                Event::Beat {
                    node: i,
                    incarnation,
                },
            );
        }
        for r in 0..self.replicas.len() {
            let jitter = self.q.rng().below(self.placement.round_interval_ms);
            self.q.at(
                now,
                Event::Supervise {
                    replica: r,
                    generation: 1,
                },
            );
            self.q.at(
                now.plus(jitter),
                Event::ReplicaTick {
                    replica: r,
                    generation: 1,
                },
            );
        }
        for a in 0..self.admins.len() {
            for which in AdminLoop::ALL {
                let jitter = self.q.rng().below(500);
                self.q.at(
                    now.plus(jitter),
                    Event::AdminTick {
                        admin: a,
                        generation: 1,
                        which,
                    },
                );
            }
        }
        if self.config.batches.is_empty() {
            self.next_arrival();
        }
        for batch in self.config.batches.clone() {
            for i in 0..u64::from(batch.creates) {
                let at = now.plus(millis(batch.at) + i * millis(batch.every));
                self.q.at(at, Event::ArriveOf(batch.tenant));
            }
        }
        let f = self.config.faults;
        for (fault, episodes) in [
            (Fault::Silent, f.silent),
            (Fault::Crash, f.crash),
            (Fault::Drain, f.drain),
            (Fault::Leave, f.leave),
            (Fault::ReplicaCrash, f.replica_crash),
            (Fault::AdminCrash, f.admin_crash),
            (Fault::StoreOutage, f.store_outage),
            (Fault::DerivedOutage, f.derived_outage),
            (Fault::DerivedLoss, f.derived_loss),
        ] {
            if episodes.enabled() {
                let wait = self.q.rng().exponential(millis(episodes.every));
                self.q.at(now.plus(wait), Event::FaultStart(fault));
            }
        }
        self.store.set_faults(StoreFaults {
            outage: false,
            error_ppm: f.store_error_ppm,
            lost_reply_ppm: f.store_lost_reply_ppm,
        });
        for scripted in self.config.scripted.clone() {
            self.q.at(
                now.plus(millis(scripted.at)),
                Event::FaultScripted(scripted),
            );
        }
        self.q.at(self.load_end, Event::Settle);
        self.q.at(now.plus(1_000), Event::Sample);
        if !self.config.check_every_step {
            self.q.at(now.plus(1_000), Event::Check);
        }
    }

    /// Schedules the next arrival.
    pub(crate) fn next_arrival(&mut self) {
        let at = self.arrivals.next_at();
        self.q.at(at, Event::Arrive);
    }

    /// A tenant drawn by its share of the arrivals.
    pub(crate) fn draw_tenant(&mut self) -> usize {
        let total: u64 = self.arrival_weights.iter().map(|(_, w)| w).sum();
        let mut pick = self.q.rng().below(total.max(1));
        for (i, w) in &self.arrival_weights {
            if pick < *w {
                return *i;
            }
            pick -= w;
        }
        0
    }

    /// One message's delay.
    pub(crate) fn latency(&mut self) -> u64 {
        self.q.rng().between(LATENCY_MIN_MS, LATENCY_MAX_MS)
    }

    /// When a message sent now on an ordered stream arrives: after its delay, and never before
    /// the message sent before it on the same stream (a channel delivers in order).
    pub(crate) fn stream_at(&mut self, stream: Stream) -> UnixMs {
        let delay = self.latency();
        let at = self.clock.now().plus(delay);
        let last = self.streams.entry(stream.key()).or_insert(UnixMs(0));
        let at = at.max(*last);
        *last = at;
        at
    }

    /// Records a broken invariant.
    pub(crate) fn violate(&mut self, kind: ViolationKind, detail: String) {
        self.violation_count += 1;
        let at = self.clock.now();
        self.q.trace().fold(kind.name().as_bytes());
        if self.violations.len() < MAX_VIOLATIONS_KEPT {
            self.violations.push(Violation { at, kind, detail });
        }
    }

    fn advance(&mut self, at: UnixMs) {
        self.clock.advance_to(at);
        let delta = at.since(self.derived_at);
        if delta > 0 {
            self.derived
                .advance(i64::try_from(delta).unwrap_or(i64::MAX));
            self.derived_at = at;
        }
    }

    /// Prints the order of the run's events, the calls it sends, the effects its engines answer
    /// and what callers are answered to `tracer`, each with its instant in milliseconds since
    /// the start: the order a failing seed is reproduced from.
    pub fn traced(mut self, tracer: impl FnMut(u64, &str) + 'static) -> Self {
        self.tracer = Some(Box::new(tracer));
        self
    }

    /// Writes one trace line, built only when the run is traced.
    pub(crate) fn trace_line(&mut self, line: impl FnOnce() -> String) {
        let at = self.clock.now().since(self.start);
        if let Some(tracer) = self.tracer.as_mut() {
            tracer(at, &line());
        }
    }

    /// Runs to the end and answers the report.
    pub fn run(mut self) -> Result<Report> {
        while self.step()? {}
        self.finish();
        Ok(self.report())
    }

    /// The checks at the run's end, once no event is left.
    pub(crate) fn finish(&mut self) {
        self.advance(self.end);
        self.check_step();
        self.check_end();
    }

    /// Carries out the next event; answers whether there was one before the run's end.
    pub(crate) fn step(&mut self) -> Result<bool> {
        if self.q.peek_at().is_none_or(|at| at > self.end) {
            return Ok(false);
        }
        let Some((at, event)) = self.q.pop() else {
            return Ok(false);
        };
        self.advance(at);
        self.stats.events += 1;
        self.q.trace().step(at, event.label());
        self.trace_line(|| format!("event {event:?}"));
        self.handle(event)?;
        self.pump_admins();
        if self.config.check_every_step {
            self.check_step();
        } else {
            self.check_reconciles();
        }
        Ok(true)
    }

    fn handle(&mut self, event: Event) -> Result<()> {
        match event {
            Event::Arrive => self.arrive(),
            Event::ArriveOf(tenant) => self.arrival_of(tenant),
            Event::ClientLeave(op) => self.client_leaves(op),
            Event::ClientDelete(op) => self.client_deletes(op),
            Event::ClientTimeout(op) => self.client_timeout(op),
            Event::ReplicaTick {
                replica,
                generation,
            } => self.replica_tick(replica, generation)?,
            Event::FactsDue {
                replica,
                generation,
            } => self.facts_due(replica, generation),
            Event::ReplicaTurn {
                replica,
                generation,
            } => self.replica_turn(replica, generation)?,
            Event::Supervise {
                replica,
                generation,
            } => self.supervise(replica, generation),
            Event::ChannelOpened {
                replica,
                generation,
                node,
                incarnation,
                epoch,
            } => self.channel_opened(replica, generation, node, incarnation, epoch),
            Event::ChannelEnded {
                replica,
                generation,
                key,
                epoch,
            } => self.channel_ended(replica, generation, &key, epoch),
            Event::Fact {
                replica,
                generation,
                key,
                epoch,
                payload,
            } => self.fact(replica, generation, key, epoch, payload),
            Event::Resync {
                node,
                incarnation,
                replica,
                epoch,
            } => self.resync(node, incarnation, replica, epoch),
            Event::Report { node, incarnation } => self.report_node(node, incarnation, false),
            Event::Beat { node, incarnation } => self.report_node(node, incarnation, true),
            Event::NodeTimer {
                node,
                incarnation,
                timer,
            } => self.node_timer(node, incarnation, timer),
            Event::Deliver(call) => self.deliver(call),
            Event::Reply(call, reply) => self.reply(call, reply),
            Event::CallTimeout(call) => self.call_timeout(call),
            Event::Channel {
                node,
                incarnation,
                msg,
            } => self.channel_msg(node, incarnation, msg),
            Event::Push {
                replica,
                generation,
                key,
                epoch,
                push,
            } => self.push(replica, generation, &key, epoch, push),
            Event::Reprobe {
                replica,
                generation,
                operation,
                dispatch,
            } => self.reprobe(replica, generation, operation, dispatch),
            Event::AdminTick {
                admin,
                generation,
                which,
            } => self.admin_tick(admin, generation, which),
            Event::AdminAnswer {
                admin,
                generation,
                answer,
            } => self.admin_answer(admin, generation, *answer),
            Event::AdminFrame {
                admin,
                generation,
                node,
                incarnation,
                frame,
            } => self.admin_frame(admin, generation, node, incarnation, *frame),
            Event::WarmCreate {
                tenant,
                key,
                operation,
                slot,
                admin,
            } => self.warm_create(tenant, key, operation, slot, admin),
            Event::KillAgain(sandbox) => self.kill_sandbox(sandbox),
            Event::LookForTake(lost, node) => self.look_for_take(lost, node),
            Event::Keepalive { node, since } => self.keepalive(node, since),
            Event::FaultStart(fault) => self.fault_start(fault)?,
            Event::FaultScripted(scripted) => self.fault_scripted(scripted),
            Event::FaultEnd { fault, target } => self.fault_end(fault, target)?,
            Event::Settle => self.settle()?,
            Event::Sample => self.sample(),
            Event::Check => {
                self.check_step();
                if self.clock.now() < self.end {
                    let next = self.clock.now().plus(1_000);
                    self.q.at(next, Event::Check);
                }
            }
        }
        Ok(())
    }

    /// The load ends: faults heal, nothing new starts.
    fn settle(&mut self) -> Result<()> {
        self.phase = Phase::Settle;
        let active: Vec<(usize, usize, Fault)> = self
            .faulted
            .iter()
            .map(|((kind, target), (fault, _))| (*kind, *target, *fault))
            .collect();
        for (kind, target, fault) in active {
            if fault == Fault::Leave {
                // Gone for good: no host takes its name.
                self.faulted.remove(&(kind, target));
                continue;
            }
            self.fault_end(fault, target)?;
        }
        self.store.set_faults(StoreFaults::default());
        Ok(())
    }

    fn episode(&mut self, episodes: Episodes) -> u64 {
        self.q.rng().between(
            millis(episodes.min),
            millis(episodes.max).max(millis(episodes.min)),
        )
    }

    /// Whether admin worker `a` hears no node.
    pub(crate) fn admin_deaf(&self, a: usize) -> bool {
        let kind = Self::fault_kind(Fault::AdminDeaf);
        matches!(self.faulted.get(&(kind, a)), Some((Fault::AdminDeaf, _)))
    }

    /// Whether what nodes state of themselves does not reach replica `r`.
    pub(crate) fn replica_misses(&self, r: usize) -> bool {
        let kind = Self::fault_kind(Fault::ReplicaMisses);
        matches!(
            self.faulted.get(&(kind, r)),
            Some((Fault::ReplicaMisses, _))
        )
    }

    fn fault_kind(fault: Fault) -> usize {
        match fault {
            Fault::Silent | Fault::Crash | Fault::Drain | Fault::Leave | Fault::NodeFails(_) => 0,
            Fault::ReplicaCrash | Fault::ReplicaMisses => 1,
            Fault::AdminCrash | Fault::AdminDeaf => 2,
            Fault::StoreOutage => 3,
            Fault::DerivedOutage | Fault::DerivedLoss => 4,
        }
    }

    fn episodes_of(&self, fault: Fault) -> Episodes {
        let f = self.config.faults;
        match fault {
            Fault::Silent => f.silent,
            Fault::Crash => f.crash,
            Fault::Drain => f.drain,
            Fault::Leave => f.leave,
            // Scripted alone.
            Fault::NodeFails(_) | Fault::AdminDeaf | Fault::ReplicaMisses => Episodes::NONE,
            Fault::ReplicaCrash => f.replica_crash,
            Fault::AdminCrash => f.admin_crash,
            Fault::StoreOutage => f.store_outage,
            Fault::DerivedOutage => f.derived_outage,
            Fault::DerivedLoss => f.derived_loss,
        }
    }

    fn fault_start(&mut self, fault: Fault) -> Result<()> {
        if self.phase != Phase::Load {
            return Ok(());
        }
        let episodes = self.episodes_of(fault);
        let next = self.q.rng().exponential(millis(episodes.every));
        let now = self.clock.now();
        self.q.at(now.plus(next), Event::FaultStart(fault));
        let kind = Self::fault_kind(fault);
        // Targets free of a fault of the same family; at most a quarter of the nodes at once.
        let (count, cap) = match kind {
            0 => (self.nodes.len(), (self.nodes.len() / 4).max(1)),
            1 => (self.replicas.len(), self.replicas.len().saturating_sub(1)),
            2 => (self.admins.len(), self.admins.len()),
            _ => (1, 1),
        };
        let busy = self.faulted.keys().filter(|(k, _)| *k == kind).count();
        if busy >= cap {
            return Ok(());
        }
        let free: Vec<usize> = (0..count)
            .filter(|t| !self.faulted.contains_key(&(kind, *t)))
            .collect();
        let Some(pick) = self.q.rng().pick(free.len()) else {
            return Ok(());
        };
        let target = free[pick];
        let length = self.episode(episodes);
        self.faulted.insert((kind, target), (fault, now));
        self.begun.push(Scripted {
            at: Duration::from_millis(now.since(self.start)),
            fault,
            target,
            length: Duration::from_millis(length),
        });
        self.q
            .at(now.plus(length), Event::FaultEnd { fault, target });
        self.begin_fault(fault, target);
        Ok(())
    }

    fn fault_scripted(&mut self, scripted: Scripted) {
        let kind = Self::fault_kind(scripted.fault);
        if self.phase != Phase::Load || self.faulted.contains_key(&(kind, scripted.target)) {
            return;
        }
        let now = self.clock.now();
        self.faulted
            .insert((kind, scripted.target), (scripted.fault, now));
        self.begun.push(scripted);
        self.q.at(
            now.plus(millis(scripted.length)),
            Event::FaultEnd {
                fault: scripted.fault,
                target: scripted.target,
            },
        );
        self.begin_fault(scripted.fault, scripted.target);
    }

    fn begin_fault(&mut self, fault: Fault, target: usize) {
        self.stats.faults += 1;
        match fault {
            Fault::Silent => self.node_silent(target, true),
            Fault::Crash => self.node_crash(target),
            Fault::Drain => self.node_drain(target, true),
            Fault::Leave => self.node_leave(target),
            Fault::NodeFails(how) => {
                self.nodes[target].failing = Some(how);
                self.stats.trouble.begin(target, self.clock.now());
            }
            Fault::ReplicaCrash => self.replica_crash(target),
            Fault::AdminCrash => self.admin_crash(target),
            Fault::ReplicaMisses => {}
            // Its streams end, and none opens while the fault lasts.
            Fault::AdminDeaf => {
                for node in &self.nodes {
                    self.admin_streams_end(&node.key(), Some(target));
                }
            }
            Fault::StoreOutage => {
                let mut faults = self.store.faults();
                faults.outage = true;
                self.store.set_faults(faults);
            }
            Fault::DerivedOutage | Fault::DerivedLoss => {
                self.derived.fail_next(usize::MAX / 2);
            }
        }
    }

    fn fault_end(&mut self, fault: Fault, target: usize) -> Result<()> {
        let kind = Self::fault_kind(fault);
        if self.faulted.remove(&(kind, target)).is_none() {
            return Ok(());
        }
        match fault {
            Fault::Silent => self.node_silent(target, false),
            Fault::Crash | Fault::Leave => self.node_boot(target),
            Fault::Drain => self.node_drain(target, false),
            Fault::NodeFails(_) => {
                self.nodes[target].failing = None;
                self.stats.trouble.end(target, self.clock.now());
            }
            Fault::ReplicaCrash => self.replica_start(target)?,
            Fault::AdminCrash => self.admin_start(target)?,
            Fault::AdminDeaf | Fault::ReplicaMisses => {}
            Fault::StoreOutage => {
                let mut faults = self.store.faults();
                faults.outage = false;
                self.store.set_faults(faults);
            }
            Fault::DerivedOutage => self.derived.fail_next(0),
            Fault::DerivedLoss => {
                self.derived.flush();
                self.derived.fail_next(0);
            }
        }
        Ok(())
    }

    fn replica_crash(&mut self, r: usize) {
        let now = self.clock.now();
        let generation = self.replicas[r].generation;
        self.replicas[r].up = false;
        self.checks.replica_ends.insert((r, generation), now);
        for n in 0..self.nodes.len() {
            self.channel_let_go(n, r);
        }
        self.lose_creates(r, generation, now);
    }

    fn replica_start(&mut self, r: usize) -> Result<()> {
        let generation = self.replicas[r].generation + 1;
        let scheduler = SchedulerInstanceId::from_uuid(Uuid::from_bytes(self.q.rng().bytes16()));
        let replica = Replica::new(
            r,
            generation,
            scheduler,
            self.placement,
            &self.terms,
            self.clock.now(),
        )?;
        self.replicas[r] = replica;
        let now = self.clock.now();
        self.q.at(
            now,
            Event::Supervise {
                replica: r,
                generation,
            },
        );
        self.q.at(
            now.plus(self.placement.round_interval_ms),
            Event::ReplicaTick {
                replica: r,
                generation,
            },
        );
        Ok(())
    }

    fn admin_crash(&mut self, a: usize) {
        self.admins[a].crash();
    }

    fn admin_start(&mut self, a: usize) -> Result<()> {
        let generation = self.admins[a].generation + 1;
        let epoch = ProcessEpoch::from_uuid(Uuid::from_bytes(self.q.rng().bytes16()));
        let admin = AdminProcess::start(a, generation, epoch, self.admin_parts())?;
        self.admins[a] = admin;
        let now = self.clock.now();
        for which in AdminLoop::ALL {
            self.q.at(
                now,
                Event::AdminTick {
                    admin: a,
                    generation,
                    which,
                },
            );
        }
        Ok(())
    }

    /// The run's report.
    fn report(&self) -> Report {
        Report::of(self)
    }

    /// The node that bears `tag`.
    pub(crate) fn node_of_tag(&self, tag: NodeTag) -> Option<usize> {
        self.nodes.iter().position(|n| n.tag == tag)
    }

    /// The node whose ID is `node_id`.
    pub(crate) fn node_of_id(&self, node_id: &str) -> Option<usize> {
        self.nodes
            .iter()
            .position(|n| n.node_id.as_str() == node_id)
    }

    /// The sandbox an attempt of `operation` at `key` names.
    pub(crate) fn attempt_sandbox(
        &self,
        tenant: TenantId,
        operation: OperationId,
        key: &agentrun_scheduling::NodeKey,
    ) -> Option<SandboxId> {
        let node = self.node_of_id(key.node_id.as_str())?;
        Some(SandboxId::create_attempt(
            tenant,
            operation,
            key.incarnation,
            self.nodes[node].tag,
        ))
    }

    /// The incarnation key of a registry row.
    pub(crate) fn key_of_instance(
        instance: &NodeInstanceKey,
    ) -> Option<agentrun_scheduling::NodeKey> {
        let node = NodeId::parse(&instance.node_id).ok()?;
        let incarnation = InstanceId::parse(&instance.instance_uid.to_string()).ok()?;
        Some(agentrun_scheduling::NodeKey::new(node, incarnation))
    }
}

/// Milliseconds of a duration.
pub(crate) fn millis(d: Duration) -> u64 {
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
}

/// The admin worker's settings for `workload`: shorter than production where a short run must
/// see what a long one would (the reap's silence, the quota interval), within their checks.
pub fn admin_settings(workload: Workload) -> Settings {
    let mut s = Settings {
        evict_after: Duration::from_secs(60),
        quota_reconcile_interval: Duration::from_secs(10),
        ..Settings::default()
    };
    s.warm.interval = Duration::from_secs(5);
    s.warm.replay_window = Duration::from_secs(20);
    s.warm.max_idle_age = Duration::from_secs(600);
    s.warm.resolve_ttl = Duration::from_secs(30);
    // The worker's own timers do not follow the simulated time.
    s.warm.resolve_spread = Duration::ZERO;
    if workload == Workload::Deadline {
        s.snapshot_interval = Duration::from_secs(10);
    }
    s
}

#[cfg(test)]
#[path = "sim.test.rs"]
mod tests;
