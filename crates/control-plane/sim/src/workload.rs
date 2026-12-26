//! The workloads a run drives, and the faults each one meets. Every workload runs the same
//! cell (nodes, scheduler replicas, admin workers, the store and the derived state); a workload
//! chooses the tenants and their terms, the creates, and the faults.

use std::fmt;
use std::str::FromStr;
use std::time::Duration;

use agentrun_scheduling::{PlacementSettings, UnixMs};
use serde::{Deserialize, Serialize};

use crate::derived::SimDerived;
use crate::error::{Result, config};
pub use crate::event::Fault;
use crate::rng::SimRng;
use crate::store::SimStore;
use crate::time::SimClock;

/// A workload of the simulator.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(into = "&'static str", try_from = "String")]
pub enum Workload {
    /// Creates with tight deadlines and sandboxes with short lives; nodes go silent and the
    /// lost-node reap writes tombstones from the deadline mirror.
    Deadline,
    /// Node churn: nodes go silent, crash and boot again with a new incarnation, and drain;
    /// replies are lost.
    Node,
    /// Nodes that never come back as they were: they leave the registry for good, restart, and go
    /// silent for longer than any create waits. Nothing a scheduler holds for one outlives it.
    Churn,
    /// The approximate quota: tenants press their limits while the derived state fails,
    /// replicas crash holding charges, and the reap master reconciles.
    Quota,
    /// Store errors and lost store replies under the admin worker, two admin workers competing
    /// for the tenure, an admin worker crashing.
    Store,
    /// Scheduling fairness: weighted tenants saturate the cell through every replica.
    Scheduling,
    /// Warm stock: profiles kept by the warm controller, creates that take stock first.
    Warm,
}

impl Workload {
    /// Every workload.
    pub const ALL: [Workload; 7] = [
        Workload::Deadline,
        Workload::Node,
        Workload::Churn,
        Workload::Quota,
        Workload::Store,
        Workload::Scheduling,
        Workload::Warm,
    ];

    /// The workload's name on the command line.
    pub fn name(self) -> &'static str {
        match self {
            Workload::Deadline => "deadline-workload",
            Workload::Node => "node-workload",
            Workload::Churn => "churn-workload",
            Workload::Quota => "quota-dst",
            Workload::Store => "store-workload",
            Workload::Scheduling => "scheduling",
            Workload::Warm => "warm-workload",
        }
    }
}

impl fmt::Display for Workload {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl From<Workload> for &'static str {
    fn from(workload: Workload) -> Self {
        workload.name()
    }
}

impl TryFrom<String> for Workload {
    type Error = crate::SimError;

    fn try_from(name: String) -> Result<Self> {
        name.parse()
    }
}

impl FromStr for Workload {
    type Err = crate::SimError;

    fn from_str(text: &str) -> Result<Self> {
        Workload::ALL
            .into_iter()
            .find(|w| w.name() == text || w.name().trim_end_matches("-workload") == text)
            .map_or_else(
                || {
                    config(format!(
                        "unknown workload {text:?}; one of: {}",
                        Workload::ALL.map(Workload::name).join(", ")
                    ))
                },
                Ok,
            )
    }
}

/// When creates arrive: an open loop at a rate, whatever the cell answers. The instants are kept
/// in nanoseconds, so that a rate is the one asked for and several creates arrive in one
/// millisecond.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Arrivals {
    rng: SimRng,
    start: UnixMs,
    mean_ns: u64,
    at_ns: u64,
}

impl Arrivals {
    /// Arrivals from `start` on, `rate_per_sec` a second on average, drawn from `rng` alone: what
    /// the cell does never moves one.
    pub fn new(rate_per_sec: u64, start: UnixMs, rng: SimRng) -> Self {
        Arrivals {
            rng,
            start,
            mean_ns: 1_000_000_000 / rate_per_sec.max(1),
            at_ns: 0,
        }
    }

    /// The next arrival, at the last one's instant or later.
    pub fn next_at(&mut self) -> UnixMs {
        self.at_ns = self
            .at_ns
            .saturating_add(self.rng.exponential(self.mean_ns));
        self.start.plus(self.at_ns / 1_000_000)
    }
}

/// When a node states its state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reports {
    /// At every change, folding what changes within a few milliseconds, and at every beat.
    #[default]
    OnChange,
    /// At every beat only: what schedulers know of a node is up to a beat old.
    AtBeat,
}

/// How long a replica's engine holds its state, in microseconds. What arrives meanwhile waits:
/// with none of it a replica is infinitely fast, and no queue ever grows. The defaults are what
/// the engine takes on a laptop's core: a round of one create 4 to 5 us, and 22 us a create at
/// 5,000 creates a second, whole.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServiceTime {
    /// A turn.
    pub turn_us: u64,
    /// Each answer or event a turn applies.
    pub answer_us: u64,
    /// Each create a turn sends.
    pub create_us: u64,
    /// Each state of a node.
    pub report_us: u64,
}

impl Default for ServiceTime {
    fn default() -> Self {
        ServiceTime {
            turn_us: 5,
            answer_us: 3,
            create_us: 10,
            report_us: 3,
        }
    }
}

/// A duration as whole milliseconds: what a run file holds.
mod in_ms {
    use std::time::Duration;

    use serde::{Deserialize, Deserializer, Serializer};

    pub(super) fn serialize<S: Serializer>(d: &Duration, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_u64(crate::sim::millis(*d))
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Duration, D::Error> {
        u64::deserialize(from).map(Duration::from_millis)
    }
}

/// How often a fault starts and how long it lasts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Episodes {
    /// The mean time between two starts, across the cell; zero for none.
    #[serde(with = "in_ms")]
    pub every: Duration,
    /// The shortest episode.
    #[serde(with = "in_ms")]
    pub min: Duration,
    /// The longest episode.
    #[serde(with = "in_ms")]
    pub max: Duration,
}

impl Episodes {
    /// No episode.
    pub const NONE: Episodes = Episodes {
        every: Duration::ZERO,
        min: Duration::ZERO,
        max: Duration::ZERO,
    };

    /// Episodes every `every`, lasting `min` to `max`.
    pub const fn new(every: Duration, min: Duration, max: Duration) -> Self {
        Episodes { every, min, max }
    }

    /// Whether any episode happens.
    pub fn enabled(&self) -> bool {
        !self.every.is_zero()
    }
}

/// The faults a run meets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Faults {
    /// Parts per million of requests to a node lost on the way.
    pub lost_request_ppm: u32,
    /// Parts per million of a node's replies lost on the way back.
    pub lost_reply_ppm: u32,
    /// Nodes going silent: partitioned, still running.
    pub silent: Episodes,
    /// Nodes crashing: down, then booting with a new incarnation.
    pub crash: Episodes,
    /// Nodes draining for a while.
    pub drain: Episodes,
    /// Nodes leaving: the host is gone and an operator retires its incarnation; another host
    /// takes the name when the episode ends, or none does where the load ends first.
    pub leave: Episodes,
    /// Scheduler replicas crashing and starting again.
    pub replica_crash: Episodes,
    /// Admin workers crashing and starting again.
    pub admin_crash: Episodes,
    /// Store outages.
    pub store_outage: Episodes,
    /// Parts per million of store calls refused.
    pub store_error_ppm: u32,
    /// Parts per million of store replies lost.
    pub store_lost_reply_ppm: u32,
    /// Derived state outages: every call fails while one lasts.
    pub derived_outage: Episodes,
    /// Restarts of the derived state without its data.
    pub derived_loss: Episodes,
    /// Parts per million of nodes' starts failing as host faults.
    pub host_fault_ppm: u32,
    /// Parts per million of nodes' starts failing as guest faults.
    pub guest_fault_ppm: u32,
    /// Parts per million of creates a node refuses busy.
    pub busy_ppm: u32,
    /// Parts per million of callers that stop waiting before their answer.
    pub caller_leaves_ppm: u32,
    /// Parts per million of questions about a warm profile's source that an API server refuses:
    /// its template is not ready.
    pub source_refused_ppm: u32,
}

impl Faults {
    /// No fault.
    pub const NONE: Faults = Faults {
        lost_request_ppm: 0,
        lost_reply_ppm: 0,
        silent: Episodes::NONE,
        crash: Episodes::NONE,
        drain: Episodes::NONE,
        leave: Episodes::NONE,
        replica_crash: Episodes::NONE,
        admin_crash: Episodes::NONE,
        store_outage: Episodes::NONE,
        store_error_ppm: 0,
        store_lost_reply_ppm: 0,
        derived_outage: Episodes::NONE,
        derived_loss: Episodes::NONE,
        host_fault_ppm: 0,
        guest_fault_ppm: 0,
        busy_ppm: 0,
        caller_leaves_ppm: 0,
        source_refused_ppm: 0,
    };
}

/// A fault a run scripts: it starts `at` after the run's start, on one node, replica or admin
/// worker (`target`), and lasts `length`. Drawn episodes leave a scripted target alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scripted {
    /// When it starts.
    #[serde(with = "in_ms")]
    pub at: Duration,
    /// What it is.
    pub fault: Fault,
    /// The node, replica or admin worker it hits.
    pub target: usize,
    /// How long it lasts.
    #[serde(with = "in_ms")]
    pub length: Duration,
}

impl Scripted {
    /// The actor the fault hits; `None` for the store and the derived state, which are one.
    pub fn actor(&self) -> Option<crate::SimActor> {
        match self.fault {
            Fault::Silent | Fault::Crash | Fault::Drain | Fault::Leave | Fault::NodeFails(_) => {
                Some(crate::SimActor::Node(self.target))
            }
            Fault::ReplicaCrash | Fault::ReplicaMisses => {
                Some(crate::SimActor::Replica(self.target))
            }
            Fault::AdminCrash | Fault::AdminDeaf => Some(crate::SimActor::Admin(self.target)),
            Fault::StoreOutage | Fault::DerivedOutage | Fault::DerivedLoss => None,
        }
    }
}

/// Creates that arrive at chosen instants instead of at a drawn rate.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Batch {
    /// When the first arrives, after the run's start.
    #[serde(with = "in_ms")]
    pub at: Duration,
    /// The tenant, by its place in the configuration.
    pub tenant: usize,
    /// How many arrive.
    pub creates: u32,
    /// The time between two of them.
    #[serde(with = "in_ms")]
    pub every: Duration,
}

/// One tenant of a run: its scheduling terms, its quota and its share of the creates.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TenantPlan {
    /// Its scheduling weight.
    pub weight: u32,
    /// The most operations it may have admitted and not settled.
    pub max_admitted: u32,
    /// The most operations it may have queued.
    pub max_queued: u32,
    /// The most sandboxes it may run.
    pub max_running: u32,
    /// The approximate quota's limit, where the tenant has one.
    pub quota: Option<(u64, u64)>,
    /// Whether it fails closed when the derived state cannot answer.
    pub fail_closed: bool,
    /// Its share of the arrivals, in parts.
    pub arrivals: u32,
    /// The vCPUs of its creates.
    pub vcpus: u32,
    /// The memory of its creates, in MiB.
    pub mem_mib: u64,
    /// The idle warm stock its profile keeps; zero for none.
    pub warm_count: u32,
}

impl TenantPlan {
    /// A tenant of weight 1 with the default terms and no quota.
    pub const fn plain() -> Self {
        TenantPlan {
            weight: 1,
            max_admitted: 1_024,
            max_queued: 1_000,
            max_running: 10_000,
            quota: None,
            fail_closed: false,
            arrivals: 1,
            vcpus: 1,
            mem_mib: 512,
            warm_count: 0,
        }
    }
}

/// The servers a run keeps its stores on, instead of in its own memory. What the run does stays
/// the same; a server's own time and the threads of its calls are no part of it.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Servers {
    /// A PostgreSQL for the control store, in a schema the run makes and drops: a connection
    /// string, over loopback or another trusted path.
    pub store_url: Option<String>,
    /// A Redis beside the derived state's memory backend, under a prefix of the run's own.
    pub redis_url: Option<String>,
}

impl Servers {
    /// The control store of a run, read by `clock`; its faults draw from `rng`.
    pub fn store(&self, clock: &SimClock, rng: SimRng) -> Result<SimStore> {
        match &self.store_url {
            Some(url) => SimStore::open_on(url, clock.clone(), rng),
            None => SimStore::open(clock.clone(), rng),
        }
    }

    /// The derived state of a run, read by `clock`.
    pub fn derived(&self, clock: &SimClock) -> Result<SimDerived> {
        match &self.redis_url {
            Some(url) => SimDerived::beside(clock.clone(), url),
            None => Ok(SimDerived::new(clock.clone())),
        }
    }
}

// A connection string may hold a password.
impl fmt::Debug for Servers {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Servers")
            .field("store_url", &self.store_url.is_some())
            .field("redis_url", &self.redis_url.is_some())
            .finish()
    }
}

/// A run's configuration.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SimConfig {
    /// The run's seed.
    pub seed: u64,
    /// The workload.
    pub workload: Workload,
    /// How long creates arrive, in simulated time.
    #[serde(with = "in_ms")]
    pub load: Duration,
    /// How long the run continues with no new create and no new fault, so every create ends.
    #[serde(with = "in_ms")]
    pub settle: Duration,
    /// Nodes in the cell.
    pub nodes: usize,
    /// vCPUs of each node.
    pub node_vcpus: u32,
    /// Memory of each node, in MiB.
    pub node_memory_mib: u64,
    /// Sandboxes each node holds at most.
    pub node_slots: u64,
    /// Scheduler replicas.
    pub replicas: usize,
    /// Admin workers.
    pub admins: usize,
    /// The tenants.
    pub tenants: Vec<TenantPlan>,
    /// Creates arriving a second, across the cell.
    pub rate_per_sec: u64,
    /// The creates that arrive instead, where there are any.
    pub batches: Vec<Batch>,
    /// The placement settings of every replica; a run file has the defaults.
    #[serde(skip)]
    pub placement: PlacementSettings,
    /// A create's timeout, in milliseconds.
    pub create_timeout_ms: u64,
    /// How long a placed sandbox lives before its tenant deletes it, at most.
    pub dwell_max_ms: u64,
    /// How long it lives before that at least, in milliseconds.
    pub dwell_min_ms: u64,
    /// A sandbox's life at its node, in seconds.
    pub ttl_secs: u64,
    /// The faults.
    pub faults: Faults,
    /// Faults at chosen instants, besides the drawn episodes.
    pub scripted: Vec<Scripted>,
    /// Whether the invariants are checked after every step (otherwise every simulated second).
    pub check_every_step: bool,
    /// When nodes report.
    pub reports: Reports,
    /// How long a replica's engine takes.
    pub service: ServiceTime,
    /// The servers the run's stores are on; a run file names none.
    #[serde(skip)]
    pub servers: Servers,
}

impl SimConfig {
    /// The configuration of `workload` with its defaults, seeded by `seed`.
    pub fn of(workload: Workload, seed: u64) -> Self {
        let base = SimConfig {
            seed,
            workload,
            load: Duration::from_secs(60),
            settle: Duration::from_secs(120),
            nodes: 8,
            node_vcpus: 16,
            node_memory_mib: 32_768,
            node_slots: 32,
            replicas: 3,
            admins: 1,
            tenants: vec![TenantPlan::plain(); 3],
            rate_per_sec: 20,
            batches: Vec::new(),
            placement: PlacementSettings::default(),
            create_timeout_ms: 30_000,
            dwell_max_ms: 20_000,
            dwell_min_ms: 1_000,
            ttl_secs: 300,
            faults: Faults::NONE,
            scripted: Vec::new(),
            check_every_step: true,
            reports: Reports::OnChange,
            service: ServiceTime::default(),
            servers: Servers::default(),
        };
        match workload {
            Workload::Deadline => SimConfig {
                // Tight, and long enough to keep the return margin: the node's budget ends a
                // second before the caller's wait.
                create_timeout_ms: 3_500,
                ttl_secs: 20,
                dwell_max_ms: 60_000,
                rate_per_sec: 15,
                faults: Faults {
                    silent: Episodes::new(
                        Duration::from_secs(25),
                        Duration::from_secs(70),
                        Duration::from_secs(110),
                    ),
                    derived_loss: Episodes::new(
                        Duration::from_secs(90),
                        Duration::from_millis(200),
                        Duration::from_secs(2),
                    ),
                    lost_reply_ppm: 5_000,
                    ..Faults::NONE
                },
                ..base
            },
            Workload::Node => SimConfig {
                faults: Faults {
                    lost_request_ppm: 10_000,
                    lost_reply_ppm: 20_000,
                    silent: Episodes::new(
                        Duration::from_secs(20),
                        Duration::from_secs(5),
                        Duration::from_secs(40),
                    ),
                    crash: Episodes::new(
                        Duration::from_secs(25),
                        Duration::from_secs(3),
                        Duration::from_secs(20),
                    ),
                    drain: Episodes::new(
                        Duration::from_secs(40),
                        Duration::from_secs(5),
                        Duration::from_secs(15),
                    ),
                    host_fault_ppm: 20_000,
                    guest_fault_ppm: 5_000,
                    busy_ppm: 10_000,
                    caller_leaves_ppm: 10_000,
                    ..Faults::NONE
                },
                ..base
            },
            Workload::Churn => SimConfig {
                rate_per_sec: 8,
                faults: Faults {
                    lost_request_ppm: 5_000,
                    lost_reply_ppm: 10_000,
                    leave: Episodes::new(
                        Duration::from_secs(60),
                        Duration::from_secs(20),
                        Duration::from_secs(300),
                    ),
                    crash: Episodes::new(
                        Duration::from_secs(60),
                        Duration::from_secs(3),
                        Duration::from_secs(60),
                    ),
                    silent: Episodes::new(
                        Duration::from_secs(60),
                        Duration::from_secs(5),
                        Duration::from_secs(200),
                    ),
                    replica_crash: Episodes::new(
                        Duration::from_secs(300),
                        Duration::from_secs(1),
                        Duration::from_secs(10),
                    ),
                    caller_leaves_ppm: 10_000,
                    ..Faults::NONE
                },
                ..base
            },
            Workload::Quota => SimConfig {
                tenants: vec![
                    TenantPlan {
                        quota: Some((12, 4)),
                        arrivals: 2,
                        ..TenantPlan::plain()
                    },
                    TenantPlan {
                        quota: Some((6, 2)),
                        fail_closed: true,
                        ..TenantPlan::plain()
                    },
                    TenantPlan {
                        quota: Some((20, 4)),
                        ..TenantPlan::plain()
                    },
                ],
                rate_per_sec: 12,
                dwell_max_ms: 15_000,
                faults: Faults {
                    derived_outage: Episodes::new(
                        Duration::from_secs(20),
                        Duration::from_millis(300),
                        Duration::from_secs(3),
                    ),
                    replica_crash: Episodes::new(
                        Duration::from_secs(30),
                        Duration::from_secs(1),
                        Duration::from_secs(5),
                    ),
                    lost_reply_ppm: 10_000,
                    caller_leaves_ppm: 20_000,
                    ..Faults::NONE
                },
                ..base
            },
            Workload::Store => SimConfig {
                admins: 2,
                faults: Faults {
                    store_error_ppm: 50_000,
                    store_lost_reply_ppm: 20_000,
                    store_outage: Episodes::new(
                        Duration::from_secs(30),
                        Duration::from_secs(2),
                        Duration::from_secs(20),
                    ),
                    admin_crash: Episodes::new(
                        Duration::from_secs(40),
                        Duration::from_secs(5),
                        Duration::from_secs(30),
                    ),
                    silent: Episodes::new(
                        Duration::from_secs(45),
                        Duration::from_secs(5),
                        Duration::from_secs(30),
                    ),
                    ..Faults::NONE
                },
                tenants: vec![
                    TenantPlan {
                        quota: Some((40, 8)),
                        ..TenantPlan::plain()
                    },
                    TenantPlan::plain(),
                ],
                ..base
            },
            Workload::Scheduling => SimConfig {
                tenants: vec![
                    TenantPlan {
                        weight: 1,
                        max_admitted: 8,
                        arrivals: 1,
                        ..TenantPlan::plain()
                    },
                    TenantPlan {
                        weight: 2,
                        max_admitted: 8,
                        arrivals: 1,
                        ..TenantPlan::plain()
                    },
                    TenantPlan {
                        weight: 1,
                        max_admitted: 8,
                        arrivals: 3,
                        vcpus: 2,
                        mem_mib: 1_024,
                        ..TenantPlan::plain()
                    },
                    TenantPlan {
                        weight: 1,
                        max_admitted: 8,
                        arrivals: 1,
                        ..TenantPlan::plain()
                    },
                ],
                rate_per_sec: 60,
                dwell_max_ms: 8_000,
                create_timeout_ms: 60_000,
                faults: Faults {
                    busy_ppm: 5_000,
                    ..Faults::NONE
                },
                ..base
            },
            Workload::Warm => SimConfig {
                tenants: vec![
                    TenantPlan {
                        warm_count: 6,
                        ..TenantPlan::plain()
                    },
                    TenantPlan {
                        warm_count: 3,
                        quota: Some((30, 6)),
                        ..TenantPlan::plain()
                    },
                    TenantPlan::plain(),
                ],
                rate_per_sec: 6,
                load: Duration::from_secs(90),
                settle: Duration::from_secs(150),
                faults: Faults {
                    lost_reply_ppm: 10_000,
                    source_refused_ppm: 100_000,
                    crash: Episodes::new(
                        Duration::from_secs(45),
                        Duration::from_secs(5),
                        Duration::from_secs(15),
                    ),
                    drain: Episodes::new(
                        Duration::from_secs(60),
                        Duration::from_secs(20),
                        Duration::from_secs(40),
                    ),
                    ..Faults::NONE
                },
                ..base
            },
        }
    }

    /// Refuses a configuration outside its bounds.
    pub fn check(&self) -> Result<()> {
        if self.nodes == 0 || self.nodes > 10_000 {
            return config("nodes must be 1 to 10,000");
        }
        if self.replicas == 0 || self.replicas > 64 {
            return config("replicas must be 1 to 64");
        }
        if self.admins == 0 || self.admins > 8 {
            return config("admin workers must be 1 to 8");
        }
        if self.tenants.is_empty() || self.tenants.len() > 4_096 {
            return config("tenants must be 1 to 4,096");
        }
        if self.tenants.iter().all(|t| t.arrivals == 0) {
            return config("some tenant must have arrivals");
        }
        if self
            .tenants
            .iter()
            .any(|t| t.weight == 0 || t.vcpus == 0 || t.mem_mib == 0)
        {
            return config("a tenant's weight, vCPUs and memory must be above 0");
        }
        if self.node_vcpus == 0 || self.node_memory_mib == 0 || self.node_slots == 0 {
            return config("a node must sell vCPUs, memory and slots");
        }
        if self.create_timeout_ms < 100 {
            return config("a create's timeout must be at least 100 ms");
        }
        if self.ttl_secs == 0 || self.ttl_secs > 604_800 {
            return config("a sandbox's life must be 1 s to 7 days");
        }
        if self.load.is_zero() {
            return config("the load must last some time");
        }
        if self.batches.iter().any(|b| b.tenant >= self.tenants.len()) {
            return config("a batch names no tenant");
        }
        for s in &self.scripted {
            let exists = match s.actor() {
                Some(crate::SimActor::Node(i)) => i < self.nodes,
                Some(crate::SimActor::Replica(i)) => i < self.replicas,
                Some(crate::SimActor::Admin(i)) => i < self.admins,
                None => s.target == 0,
            };
            if !exists {
                return config(format!("a scripted {:?} names no {:?}", s.fault, s.actor()));
            }
            if s.at >= self.load {
                return config("a scripted fault starts after the load");
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "workload.test.rs"]
mod tests;
