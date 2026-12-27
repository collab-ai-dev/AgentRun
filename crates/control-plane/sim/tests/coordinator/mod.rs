//! The production coordinator over the store's own logic, in simulated time: a cell that outlives
//! its workers, whose nodes a test brings.

use std::marker::PhantomData;
use std::ops::Range;
use std::sync::Arc;
use std::time::Duration;

use agentrun_cp_admin::CallError;
use agentrun_cp_admin::CallResult;
use agentrun_cp_admin::config::Settings;
use agentrun_cp_admin::context::{Context, Ports};
use agentrun_cp_admin::directory::DirectoryReader;
use agentrun_cp_admin::metrics::METRICS;
use agentrun_cp_admin::nodes::NodeApi;
use agentrun_cp_admin::reconcile::{Reconciler, terminal};
use agentrun_cp_admin::registry::RegistryFeed;
use agentrun_cp_admin::tenure::Tenure;
use agentrun_cp_derived::{DeadlineMirror, DerivedConfig, QuotaCounter};
use agentrun_cp_sim::admin::{AdminIo, SimFacts, SimMigrator, SimWarm};
use agentrun_cp_sim::derived::SimDerived;
use agentrun_cp_sim::quota::{QuotaLog, SimQuotaSink};
use agentrun_cp_sim::store::SimStore;
use agentrun_cp_sim::time::SimClock;
use agentrun_cp_store::backend::Access;
use agentrun_cp_store::logic::{Limits, operations};
use agentrun_identity::Uuid;
use agentrun_internal_api::models::*;
use agentrun_internal_api::seal::SealKeys;
use agentrun_scheduling::UnixMs;

pub const TENANT: &str = "t0a1b2c3";
pub const NODES: usize = 4;
pub const CALL_TIMEOUT: Duration = Duration::from_secs(10);
/// Past its deadline an operation is ended by the round, in a few minutes.
const LAST_MS: i64 = 600_000;

pub fn uuid(n: u128) -> Uuid {
    Uuid::from_bytes((0x0190_0000_0000_7000_8000_0000_0000_0000 + n).to_be_bytes())
}

pub fn digest(n: u64) -> String {
    format!("sha256:{n:064x}")
}

pub fn node(n: usize) -> NodeRecord {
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

pub fn no_such<T>(what: &'static str) -> CallResult<T> {
    let code = InternalErrorCode::UnsupportedCombination;
    Err(CallError::refused(what, 501, code, "not in this workload"))
}

/// The seeds of a run: `usual`, or those that `AGENTRUN_TEST_SEEDS=0..2000` asks for.
pub fn seeds(usual: Range<u64>) -> Range<u64> {
    let asked = std::env::var("AGENTRUN_TEST_SEEDS").ok();
    let range = asked.as_deref().and_then(|asked| {
        let (from, to) = asked.split_once("..")?;
        Some(from.parse().ok()?..to.parse().ok()?)
    });
    range.unwrap_or(usual)
}

pub struct CellPorts<N>(PhantomData<N>);

impl<N: NodeApi + Clone + Send + Sync + 'static> Ports for CellPorts<N> {
    type Store = SimStore;
    type Nodes = N;
    type Warm = SimWarm;
    type Migrator = SimMigrator;
    type Facts = SimFacts;
    type Quota = SimQuotaSink;
    type Derived = SimDerived;
}

/// A run's cell, which outlives its workers. Its operations are those of `uuid(1..=operations)`.
pub struct Cell<N> {
    pub clock: SimClock,
    pub store: SimStore,
    pub nodes: N,
    pub operations: u128,
    /// The operations that are still to be asked for, the last one first.
    pub due: Vec<(i64, OperationCreateRequest)>,
    /// What seals the sources of toolkit builds, and opens them.
    pub seal: SealKeys,
}

impl<N: NodeApi + Clone + Send + Sync + 'static> Cell<N> {
    pub fn view(&self, n: u128) -> InternalOperationView {
        let id = uuid(n);
        let read = |tx: &mut dyn agentrun_cp_store::backend::Tx| operations::get(tx, &id);
        self.store.direct(Access::Read, &read).unwrap()
    }

    pub fn views(&self) -> Vec<InternalOperationView> {
        (1..=self.operations).map(|n| self.view(n)).collect()
    }

    fn context(&self) -> Arc<Context<CellPorts<N>>> {
        let derived = Arc::new(SimDerived::new(self.clock.clone()));
        let config = DerivedConfig::admin_worker(derived.prefix());
        let quota = QuotaCounter::new(Arc::clone(&derived), config.clone()).unwrap();
        let settings = Settings::default();
        let clock: Arc<dyn agentrun_cp_admin::clock::Clock> = Arc::new(self.clock.clone());
        let context = Context {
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
        };
        context.toolkit_seal.store(Arc::new(self.seal.clone()));
        Arc::new(context)
    }

    /// Workers one after the other until every operation ended: each of the first `deaths` lives
    /// as long as `lives` says, and dies in the middle of whatever it does.
    pub fn run(&mut self, deaths: usize, mut lives: impl FnMut() -> (i64, u64)) {
        for life in 0.. {
            let lived = (life < deaths).then(&mut lives);
            if self.work(&format!("worker/{life}"), lived.map(|(ms, _)| ms)) {
                break;
            }
            let down = lived.map_or(0, |(_, down)| down);
            self.clock.advance_to(UnixMs(self.clock.now().0 + down));
        }
    }

    /// One worker's life: until every operation ended, or for `lives_ms`. Its runtime dies with
    /// it. Answers whether every operation ended.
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
                    let created = self.store.direct(Access::Write, &|tx| {
                        operations::create(tx, &request, &Limits::default())
                    });
                    created.unwrap();
                }
                let views = match self.due.is_empty() {
                    true => self.views(),
                    false => Vec::new(),
                };
                let done = self.due.is_empty() && views.iter().all(|view| terminal(view.status));
                if done || end.is_some_and(|end| now >= end) {
                    return done;
                }
                let last = views.iter().filter_map(|view| view.deadline).max();
                assert!(
                    last.is_none_or(|last| now < last + LAST_MS),
                    "an operation never ends: {views:#?}"
                );
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
        })
    }

    /// The coordinator writes no step that the store's rules forbid. A conflict is a step of a
    /// pass that lost its lease, or that did not hear the answer to its last one.
    pub fn check_steps(&self) {
        for ((what, code), times) in self.store.log().refusals {
            let step = what == "update an operation" && code == InternalErrorCode::InvalidRequest;
            assert!(!step, "{times} steps were refused as invalid");
        }
    }
}
