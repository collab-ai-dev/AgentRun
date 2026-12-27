//! A cell: the replicas, the nodes, the links between them and the load, on runtimes of their
//! own in wall time and on one paused runtime in virtual time.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use agentrun_cp_placement::client::{Keyring, NodeDialer, NodeTarget};
use agentrun_cp_placement::metrics::PLACEMENT_METRICS;
use agentrun_cp_placement::worker::{Membership, PlacementWorker, WorkerConfig, WorkerParts};
use agentrun_error::BoxError;
use agentrun_identity::{InstanceId, NodeId, SchedulerInstanceId, TenantId};
use agentrun_node_api::PlacementBounds;
use agentrun_placement_wire::placement::v1::node_placement_server::NodePlacementServer;
use agentrun_scheduling::{DomainId, NodeKey, PlacementSettings, TenantTerms};
use snafu::{IntoError as _, ResultExt as _};
use tokio::runtime::Handle;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use crate::cli::CellArgs;
use crate::clock::CellClock;
use crate::draw::{key, mix, uuid};
use crate::error::{PartSnafu, Result, WaitedSnafu, refuse};
use crate::link::{Link, LinkService, Outage, Weather};
use crate::load::{Load, LoadParts};
use crate::node::{MockNode, Node, NodeParts, Profile, Quiet, Tally, run_due};
use crate::readings::Readings;
use crate::scenario::Scenario;

/// The prefix of the placement families, left out of a report.
const PREFIX: &str = "agentrun_placement_";

/// How long a cell may take to open every channel.
const SETUP: Duration = Duration::from_secs(60);

/// How long past the last caller's budget its answer may take.
const ANSWER_SLACK: Duration = Duration::from_secs(5);

/// The longest lifetime whose end a run in wall time waits for.
const DRAIN_WITHIN_MS: u64 = 10_000;

/// Where the parts of a cell run.
pub(crate) struct Grounds {
    /// One for each replica.
    pub(crate) replicas: Vec<Handle>,
    /// One for each batch of nodes.
    pub(crate) batches: Vec<Handle>,
    pub(crate) load: Handle,
}

#[cfg(any(test, feature = "virtual-time"))]
impl Grounds {
    /// Everything on the runtime this is called from.
    pub(crate) fn here(args: &CellArgs) -> Self {
        let here = Handle::current();
        Grounds {
            replicas: vec![here.clone(); args.schedulers as usize],
            batches: vec![here.clone(); args.batches() as usize],
            load: here,
        }
    }
}

/// One scheduler replica.
#[derive(Clone)]
pub(crate) struct Replica {
    pub(crate) worker: Arc<PlacementWorker<LinkDialer>>,
    pub(crate) runtime: Handle,
}

/// The nodes a cell has, and which of them a replica is told of now.
struct Roll {
    targets: Vec<NodeTarget>,
    /// From this one on, nodes join under load.
    joining: usize,
    joins_at: u64,
    clock: Arc<CellClock>,
}

impl Membership for Roll {
    fn admitted(&self) -> Vec<NodeTarget> {
        let joined = self.clock.load_ms().is_some_and(|now| now >= self.joins_at);
        let present = if joined {
            self.targets.len()
        } else {
            self.joining
        };
        self.targets[..present].to_vec()
    }
}

struct Token;

impl Keyring for Token {
    fn control_token(&self, _: &NodeKey) -> Option<String> {
        Some("node-control-token".to_owned())
    }
}

/// Dials the nodes of the cell over a replica's links.
#[derive(Clone)]
pub(crate) struct LinkDialer {
    nodes: Arc<[(Arc<Node>, Handle)]>,
    outages: Arc<[Option<Outage>]>,
    weather: Arc<Weather>,
    clock: Arc<CellClock>,
    replica: u64,
    mute: usize,
}

impl NodeDialer for LinkDialer {
    type Service = LinkService;

    async fn dial(&self, target: &NodeTarget) -> std::result::Result<LinkService, BoxError> {
        let index = target.address.parse::<usize>().unwrap_or(usize::MAX);
        let Some((node, runtime)) = self.nodes.get(index) else {
            return Err(BoxError::new(
                WaitedSnafu {
                    what: "a node of the cell",
                    within_ms: 0u64,
                }
                .build(),
            ));
        };
        Ok(LinkService {
            node: NodePlacementServer::new(MockNode(Arc::clone(node))),
            link: Arc::new(Link {
                clock: Arc::clone(&self.clock),
                weather: Arc::clone(&self.weather),
                node: index as u64,
                replica: self.replica,
                runtime: runtime.clone(),
                outage: self.outages.get(index).copied().flatten(),
                mute: index < self.mute,
            }),
        })
    }
}

/// One reading of the cell under load.
#[derive(Clone, Debug, serde::Serialize)]
pub(crate) struct CellSample {
    pub(crate) at_ms: u64,
    pub(crate) callers_waiting: u64,
    pub(crate) sandboxes: u64,
    pub(crate) occupied_nodes: u64,
    /// Nodes whose free room still fits the scenario's probe.
    pub(crate) probe_fits: u64,
    /// The vCPUs held over the vCPUs sold.
    pub(crate) used_cpu: f64,
    /// The vCPUs offers hold over the vCPUs sold.
    pub(crate) offered_cpu: f64,
}

/// What a run left to report.
pub(crate) struct Ran {
    pub(crate) load: Arc<Load>,
    pub(crate) tally: Arc<Tally>,
    pub(crate) readings: Readings,
    pub(crate) samples: Vec<CellSample>,
    pub(crate) setup: Duration,
    /// Wall time, and the cell's time, from the first arrival to the last answer.
    pub(crate) wall: Duration,
    pub(crate) lasted_ms: u64,
    /// Whether the run waited for every sandbox to end, and what was left then.
    pub(crate) drained: bool,
    pub(crate) live: u64,
    /// The sandboxes the nodes hold, read one node after another, and what the counts of admissions
    /// and releases allow for that while: one number in a cell at rest.
    pub(crate) live_at_nodes: u64,
    pub(crate) live_by_counts: std::ops::RangeInclusive<u64>,
    /// The class of each node, and the creates each admitted.
    pub(crate) classes: Vec<usize>,
    pub(crate) by_node: Vec<u64>,
    pub(crate) broken_links: u64,
    pub(crate) lost_nodes: u64,
    pub(crate) joined_nodes: u64,
    /// The cores each part kept busy while creates arrived.
    pub(crate) busy: Busy,
}

/// How many cores each part of a run kept busy.
#[derive(Clone, Copy, Debug, Default, serde::Serialize)]
pub(crate) struct Busy {
    /// The turns of the engines, all replicas' together: one engine cannot pass one core.
    pub(crate) engines: f64,
    /// The runtimes of the replicas, the engines' turns among them.
    pub(crate) schedulers: f64,
    pub(crate) nodes: f64,
    pub(crate) load: f64,
}

/// What each part has done so far, in time on a core.
struct Work([Duration; 4]);

impl Work {
    fn read(grounds: &Grounds) -> Self {
        use agentrun_cp_placement::metrics::TurnPart;
        let busy = |runtimes: &[Handle]| {
            runtimes
                .iter()
                .map(|runtime| {
                    let metrics = runtime.metrics();
                    (0..metrics.num_workers())
                        .map(|worker| metrics.worker_total_busy_duration(worker))
                        .sum::<Duration>()
                })
                .sum()
        };
        let turns = [
            TurnPart::Results,
            TurnPart::Commands,
            TurnPart::Admission,
            TurnPart::Other,
        ];
        let turns = turns
            .into_iter()
            .map(|part| PLACEMENT_METRICS.turn_seconds.sum_of(part))
            .sum();
        Work([
            Duration::from_nanos(turns),
            busy(&grounds.replicas),
            busy(&grounds.batches),
            busy(std::slice::from_ref(&grounds.load)),
        ])
    }

    fn since(&self, before: &Work, took: Duration) -> Busy {
        let cores = |of: usize| {
            self.0[of].saturating_sub(before.0[of]).as_secs_f64() / took.as_secs_f64().max(1e-9)
        };
        Busy {
            engines: cores(0),
            schedulers: cores(1),
            nodes: cores(2),
            load: cores(3),
        }
    }
}

/// Waits until `cond` holds, by the cell's time: a wait never spins, so virtual time moves.
async fn until(what: &'static str, within: Duration, mut cond: impl FnMut() -> bool) -> Result<()> {
    let ends = tokio::time::Instant::now() + within;
    while !cond() {
        if tokio::time::Instant::now() >= ends {
            return WaitedSnafu {
                what,
                within_ms: u64::try_from(within.as_millis()).unwrap_or(u64::MAX),
            }
            .fail();
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    Ok(())
}

/// The nodes that go silent, each with its moment: spread over the cell, not its first ones.
fn outages(args: &CellArgs) -> Arc<[Option<Outage>]> {
    let nodes = u64::from(args.nodes);
    let lost = (f64::from(args.node_loss_percent as f32) * nodes as f64 / 100.0).round() as u64;
    let mut order: Vec<u64> = (0..nodes).collect();
    order.sort_by_key(|node| mix(key(&[args.seed, 0x4c4f, *node])));
    let mut outages = vec![None; args.nodes as usize];
    for node in order.into_iter().take(usize::try_from(lost).unwrap_or(0)) {
        let within = match args.node_loss_window_ms {
            0 => 0,
            window => mix(key(&[args.seed, 0x4d4f, node])) % window,
        };
        let from = args.node_loss_at_ms + within;
        let until = (args.node_loss_ms > 0).then(|| from + args.node_loss_ms);
        let cut = from + args.node_loss_detect_ms;
        outages[usize::try_from(node).unwrap_or(0)] = Some(Outage {
            from,
            until,
            cut: until.is_none_or(|until| until > cut).then_some(cut),
        });
    }
    outages.into()
}

fn settings(args: &CellArgs) -> PlacementSettings {
    PlacementSettings {
        fill_low_percent: args.fill_low_percent,
        fill_high_percent: args.fill_high_percent,
        ticket_fanout: args.ticket_fanout,
        large_ticket_fanout: args.large_ticket_fanout,
        large_above_vcpus: args.large_above_vcpus,
        large_above_memory_mib: args.large_above_memory_mib,
        ticket_reprobe_ms: args.ticket_reprobe_ms,
        offers_enabled: !args.disable_offers,
        node_silent_beats: args.node_silent_beats,
        ..PlacementSettings::default()
    }
}

/// The run's error of a part of the cell that failed.
fn part<E>(what: &'static str) -> impl FnOnce(E) -> crate::error::Error
where
    E: agentrun_error::ErrorExt + Send + Sync + 'static,
{
    move |error| PartSnafu { what }.into_error(BoxError::new(error))
}

/// Ends the tasks of a cell with it.
#[derive(Default)]
struct Tasks(Vec<JoinHandle<()>>);

impl Drop for Tasks {
    fn drop(&mut self) {
        for task in &self.0 {
            task.abort();
        }
    }
}

/// The nodes of a cell on their runtimes, and what ends by time at them.
struct Nodes {
    all: Arc<[(Arc<Node>, Handle)]>,
    tasks: Tasks,
}

fn nodes(
    args: &CellArgs,
    scenario: &Scenario,
    grounds: &Grounds,
    clock: &Arc<CellClock>,
    tally: &Arc<Tally>,
) -> Result<Nodes> {
    let bounds = PlacementBounds::default();
    let profile = Arc::new(Profile {
        seed: args.seed,
        handling: args.create_delay_ms,
        startup: args.ready_ms,
        lifetime: args.lifetime_ms,
        early_per_mille: args.early_delete_per_mille,
        report_delay: args.report_delay_ms,
        beat: Duration::from_millis(args.beat_ms),
        starts: args.node_starts.unwrap_or(bounds.workers),
        waiting: bounds.worker_queue_capacity,
        faulty: u64::from(args.fault_nodes),
        fault_at: args.fault_at_ms,
        fault_for: args.fault_ms,
        broken_delta_at: args.broken_delta_at_ms,
        quiet: (args.silence_ms > 0).then_some(Quiet {
            replica: 0,
            from: args.silence_at_ms,
            until: args.silence_at_ms + args.silence_ms,
        }),
        broken: args.broken,
    });
    let classes = scenario.classes(args.nodes as usize);
    let mut all: Vec<(Arc<Node>, Handle)> = Vec::with_capacity(classes.len());
    let mut tasks = Tasks::default();
    for (batch, runtime) in grounds.batches.iter().enumerate() {
        // What a node starts belongs to its batch's runtime, its timers with it.
        let _entered = runtime.enter();
        let first = batch * args.node_batch as usize;
        let (later, due) = mpsc::unbounded_channel();
        let mut members = Vec::new();
        for (index, class) in classes
            .iter()
            .enumerate()
            .skip(first)
            .take(args.node_batch as usize)
        {
            let of = &scenario.node_classes[*class];
            let id = NodeId::parse(&format!("node-{index:06}")).map_err(part("naming a node"))?;
            let incarnation = InstanceId::from_uuid(uuid(0x0190_f5a8_0000, index as u64));
            let node = Node::new(NodeParts {
                index,
                key: NodeKey::new(id, incarnation),
                sells: scenario.sells(*class, args.oversubscription),
                memory_mib: of.resources.memory_mib,
                capabilities: of.capabilities.clone(),
                later: later.clone(),
                profile: Arc::clone(&profile),
                clock: Arc::clone(clock),
                tally: Arc::clone(tally),
            })?;
            tasks.0.push(runtime.spawn(Arc::clone(&node).run()));
            members.push(Arc::clone(&node));
            all.push((node, runtime.clone()));
        }
        if args.node_load_percent.max > 0 {
            tasks
                .0
                .push(runtime.spawn(weigh(members.clone(), args.clone(), Arc::clone(clock))));
        }
        tasks.0.push(runtime.spawn(run_due(members, first, due)));
    }
    Ok(Nodes {
        all: all.into(),
        tasks,
    })
}

/// Gives each node's host the load it draws, anew at each interval.
async fn weigh(nodes: Vec<Arc<Node>>, args: CellArgs, clock: Arc<CellClock>) {
    let every = Duration::from_millis(args.node_load_interval_ms.max(1));
    loop {
        let round = clock.number();
        for node in &nodes {
            let percent =
                args.node_load_percent
                    .draw(key(&[args.seed, 0x4c44, round, node.index as u64]));
            node.room.load(percent * 10_000);
        }
        tokio::time::sleep(every).await;
    }
}

/// Runs a cell and its load, to the last answer and, where lifetimes are short, to the last
/// sandbox's end.
pub(crate) async fn run(args: &CellArgs, grounds: &Grounds) -> Result<Ran> {
    args.check()?;
    let scenario = Arc::new(Scenario::load(&args.scenario)?);
    let steady = match scenario.creates() {
        Some(_) if args.duration_ms.is_some() => {
            return refuse("--duration-ms", "the scenario's phases count its creates");
        }
        Some(creates) => creates,
        None => args.steady(),
    };
    let began = std::time::Instant::now();
    let clock = Arc::new(CellClock::new());
    let seconds = args.duration_ms.map_or_else(
        || steady as f64 / args.rate.max(1.0),
        |duration| duration as f64 / 1_000.0,
    ) + args.deadline_ms as f64 / 1_000.0;
    let tally = Arc::new(Tally::new(
        usize::try_from(steady + args.burst).unwrap_or(usize::MAX),
        seconds as usize + 2,
    ));
    let nodes = nodes(args, &scenario, grounds, &clock, &tally)?;
    let outages = outages(args);
    let joining = (args.node_join_percent * f64::from(args.nodes) / 100.0).round() as usize;
    let present = nodes.all.len() - joining;
    let roll = Arc::new(Roll {
        targets: nodes
            .all
            .iter()
            .enumerate()
            .map(|(index, (node, _))| NodeTarget {
                key: node.key.clone(),
                address: index.to_string(),
            })
            .collect(),
        joining: present,
        joins_at: args.node_join_at_ms,
        clock: Arc::clone(&clock),
    });
    let weather = Arc::new(Weather {
        seed: args.seed,
        delay: args.rpc_delay_ms,
        late_per_mille: args.late_per_mille,
        late_factor: args.late_factor,
    });
    let tenants: Vec<TenantId> = (0..u64::from(args.tenants))
        .filter_map(|tenant| TenantId::from_value(1_000 + tenant))
        .collect();
    let terms = TenantTerms {
        max_queued_operations: args.max_queued_operations,
        max_admitted_operations: args.max_admitted_operations,
        max_running_sandboxes: args.max_running_sandboxes,
        ..TenantTerms::default()
    };
    let domain = DomainId::parse(DomainId::DEFAULT).map_err(part("naming the domain"))?;
    let mut replicas = Vec::with_capacity(grounds.replicas.len());
    for (index, runtime) in grounds.replicas.iter().enumerate() {
        let config = WorkerConfig {
            settings: settings(args),
            ..WorkerConfig::new(scheduler(index as u64), domain.clone())
        };
        let parts = WorkerParts {
            dialer: LinkDialer {
                nodes: Arc::clone(&nodes.all),
                outages: Arc::clone(&outages),
                weather: Arc::clone(&weather),
                clock: Arc::clone(&clock),
                replica: index as u64,
                mute: args.mute_nodes as usize,
            },
            keyring: Arc::new(Token),
            membership: Arc::clone(&roll) as Arc<dyn Membership>,
            clock: Arc::clone(&clock) as Arc<dyn agentrun_cp_placement::worker::Clock>,
            strays: None,
            stock_ends: None,
        };
        // What a replica starts belongs to its runtime.
        let worker = {
            let _entered = runtime.enter();
            PlacementWorker::start(config, parts).map_err(part("starting a replica"))?
        };
        for tenant in &tenants {
            worker
                .set_terms(*tenant, terms)
                .map_err(part("setting a tenant's terms"))?;
        }
        replicas.push(Replica {
            worker: Arc::new(worker),
            runtime: runtime.clone(),
        });
    }
    let replicas: Arc<[Replica]> = replicas.into();
    until("every node in every replica's view", SETUP, || {
        replicas
            .iter()
            .all(|of| of.worker.is_ready() && of.worker.node_facts().len() == present)
    })
    .await?;
    let setup = began.elapsed();

    let load = Arc::new(Load::new(LoadParts {
        args: args.clone(),
        scenario: Arc::clone(&scenario),
        steady,
        tenants,
    })?);
    // The extremes start again with this reading, after a round has recorded the whole cell.
    tokio::time::sleep(Duration::from_millis(250)).await;
    let _ = Readings::of(&PLACEMENT_METRICS, PREFIX);
    let before = Readings::of(&PLACEMENT_METRICS, PREFIX);
    let before_load = Work::read(grounds);
    let samples = Arc::new(parking_lot::Mutex::new(Vec::new()));
    let mut watching = Tasks::default();
    clock.start_load();
    let started = std::time::Instant::now();
    watching.0.push(grounds.load.spawn(sample(
        args.sample_interval_ms.max(1),
        Arc::clone(&nodes.all),
        Arc::clone(&scenario),
        Arc::clone(&load),
        Arc::clone(&clock),
        Arc::clone(&samples),
    )));
    let lanes = if load.closed {
        1
    } else {
        u64::from(args.load_workers) * 2
    };
    let mut arrivals: Vec<JoinHandle<()>> = (0..lanes)
        .map(|lane| {
            grounds.load.spawn(Arc::clone(&load).lane(
                lane,
                lanes,
                Arc::clone(&replicas),
                Arc::clone(&clock),
            ))
        })
        .collect();
    arrivals.push(
        grounds
            .load
            .spawn(Arc::clone(&load).burst(Arc::clone(&replicas), Arc::clone(&clock))),
    );
    for lane in arrivals {
        lane.await
            .map_err(std::io::Error::other)
            .context(crate::error::IoSnafu {
                what: "sending the creates",
            })?;
    }
    // Read while the load is on: what follows is waiting.
    let busy = Work::read(grounds).since(&before_load, started.elapsed());
    // A caller's budget ends every create; one that is not answered past it is a finding.
    let _ = tokio::time::timeout(load.deadline + ANSWER_SLACK, load.answered()).await;
    let wall = started.elapsed();
    let lasted_ms = clock.load_ms().unwrap_or_default();
    let readings = Readings::of(&PLACEMENT_METRICS, PREFIX);
    let live = |tally: &Tally| {
        tally
            .admitted
            .load(Ordering::Acquire)
            .saturating_sub(tally.released.load(Ordering::Acquire))
    };
    let drains = args.virtual_time || args.lifetime_ms.max <= DRAIN_WITHIN_MS;
    let drained = drains && {
        let within =
            Duration::from_millis(args.lifetime_ms.max + args.ready_ms.max) + load.deadline + SETUP;
        until("the last sandbox's end", within, || live(&tally) == 0)
            .await
            .is_ok()
    };
    drop(watching);
    let mut readings = readings.since(&before);
    if drained {
        // At rest a replica holds no charge: one that stays is a leak.
        let mut settled = readings.gauges.clone();
        let rest = until("every charge's end", load.deadline + ANSWER_SLACK, || {
            settled = Readings::of(&PLACEMENT_METRICS, PREFIX).gauges;
            settled
                .iter()
                .filter(|(name, _)| name.starts_with("charges"))
                .all(|(_, held)| *held == 0)
        });
        let _ = rest.await;
        settled.retain(|name, _| name.starts_with("charges"));
        readings.gauges.extend(settled);
    } else {
        readings
            .gauges
            .retain(|name, _| !name.starts_with("charges"));
    }
    // Sandboxes end while the nodes are read, unless the run waited for the last of them.
    let counts = || {
        let released = tally.released.load(Ordering::Acquire);
        (tally.admitted.load(Ordering::Acquire), released)
    };
    let (admitted, released) = counts();
    let mut live_at_nodes = 0;
    for (node, _) in nodes.all.iter() {
        node.room.check();
        live_at_nodes += node.room.live();
    }
    let (admitted_after, released_after) = counts();
    let live_by_counts =
        admitted.saturating_sub(released_after)..=admitted_after.saturating_sub(released);
    let samples = std::mem::take(&mut *samples.lock());
    let ran = Ran {
        load,
        live: live(&tally),
        live_at_nodes,
        live_by_counts,
        classes: scenario.classes(args.nodes as usize),
        by_node: nodes
            .all
            .iter()
            .map(|(node, _)| node.admissions.load(Ordering::Acquire))
            .collect(),
        broken_links: tally.broken_deltas.load(Ordering::Acquire),
        tally,
        readings,
        samples,
        setup,
        wall,
        lasted_ms,
        drained,
        lost_nodes: outages.iter().flatten().count() as u64,
        joined_nodes: joining as u64,
        busy,
    };
    drop(replicas);
    drop(nodes.tasks);
    Ok(ran)
}

/// The ID of replica `index`; its nodes read the index back from it.
pub(crate) fn scheduler(index: u64) -> SchedulerInstanceId {
    SchedulerInstanceId::from_uuid(uuid(0x0190_f5c2_0000, index))
}

async fn sample(
    every: u64,
    nodes: Arc<[(Arc<Node>, Handle)]>,
    scenario: Arc<Scenario>,
    load: Arc<Load>,
    clock: Arc<CellClock>,
    samples: Arc<parking_lot::Mutex<Vec<CellSample>>>,
) {
    let probe = scenario.probe.charge();
    loop {
        tokio::time::sleep(Duration::from_millis(every)).await;
        let (mut sandboxes, mut occupied, mut fits) = (0, 0, 0);
        let (mut used, mut offered, mut sold) = (0, 0, 0);
        for (node, _) in nodes.iter() {
            let view = node.room.view();
            let held = view.held().unwrap_or_default();
            sandboxes += held.sandboxes();
            occupied += u64::from(held.sandboxes() > 0);
            used += held.vcpu_millicores();
            sold += node.room.sells().vcpu_millicores();
            let taken = view.used().unwrap_or(held);
            offered += taken.vcpu_millicores() - held.vcpu_millicores();
            let after = taken.checked_add(&probe);
            fits += u64::from(after.is_some_and(|of| of.fits_within(&node.room.sells())));
        }
        samples.lock().push(CellSample {
            at_ms: clock.load_ms().unwrap_or_default(),
            callers_waiting: load.waiting(),
            sandboxes,
            occupied_nodes: occupied,
            probe_fits: fits,
            used_cpu: used as f64 / sold.max(1) as f64,
            offered_cpu: offered as f64 / sold.max(1) as f64,
        });
    }
}

/// Whether a run lets a part of the cell be lost: nodes that are, or reports that are held back.
pub(crate) fn loses_nodes(args: &CellArgs) -> bool {
    args.node_loss_percent > 0.0 || args.silence_ms > 0
}
