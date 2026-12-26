//! What the control store's calls cost their caller: the production store and its router on a
//! runtime of its own, asked over loopback by the API server's client on another.
//!
//! Every caller sends its next call when the last one is answered. A call is timed from its
//! sending to its decoded answer. A call the store refuses is counted and never timed: a refusal
//! is cheaper than the work, and would make a store that refuses more look faster.

use std::collections::BTreeMap;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use agentrun_bench::head::{Figures, Metrics};
use agentrun_bench::stats::{Summary, median};
use agentrun_cp_api::store::{StoreClient, decode_reply};
use agentrun_cp_api::transport::HttpTransport;
use agentrun_cp_api::{ApiError, Peer};
use agentrun_cp_store::backend::Access;
use agentrun_cp_store::http::{AppState, RoleTokens, Tokens, router};
use agentrun_cp_store::logic::{anchors, nodes};
use agentrun_cp_store::serve::ListenFlags;
use agentrun_cp_store::{CallBounds, Store};
use agentrun_identity::SandboxId;
use agentrun_internal_api::boundary;
use agentrun_internal_api::feed::FeedMark;
use agentrun_internal_api::models::{
    AnchorCommand, AnchorWrite, ArchiveCommitAnswer, ArchiveCommitOutcome, SandboxAnchor,
};
use agentrun_internal_api::path::InternalPath;
use agentrun_metrics::Registry;
use agentrun_tls::ListenerMode;
use axum::serve::Listener as _;
use http::Method;
use serde::Serialize;
use snafu::ResultExt;
use tokio::runtime::{Builder, Runtime};
use tokio::sync::Barrier;

use crate::database::{DatabaseArgs, Held, fresh};
use crate::error::{Error, IoSnafu, Result, ToolSnafu, part, refuse};
use crate::life::{Life, Node, sandbox, tombstone};

const TOKEN: &str = "the-bench-calls-as-the-api-server";
/// The most callers of a cell: the resumes of one sandbox that differ.
const CALLERS: usize = 63;
/// The sandboxes of a tombstone laid before the run have numbers from here.
const LAID: u64 = 1 << 40;
/// The tombstones laid in one transaction.
const LAID_AT_ONCE: u64 = 1_000;

static REGISTRY: Registry = Registry::new();

#[derive(Clone, Debug, clap::Args)]
pub(crate) struct Args {
    #[command(flatten)]
    database: DatabaseArgs,
    /// The callers of each cell.
    #[arg(long, value_delimiter = ',', default_values_t = [1usize, 16])]
    callers: Vec<usize>,
    /// The sandboxes whose whole life one round of a cell sends.
    #[arg(long, default_value_t = 1_000)]
    lives: u64,
    /// The reads of an anchor, and the polls of the node registry, of one round of a cell.
    #[arg(long, default_value_t = 10_000)]
    reads: u64,
    /// The archived sandboxes that every caller of a cell resumes at once.
    #[arg(long, default_value_t = 200)]
    races: u64,
    /// The rounds; the cells of one round run one after the other, so that a change of the host's
    /// load meets each cell alike.
    #[arg(long, default_value_t = 3)]
    rounds: usize,
    /// The ends of sandboxes the store remembers before the run; a store of its own for each.
    #[arg(long, value_delimiter = ',', default_values_t = [0u64])]
    tombstones: Vec<u64>,
    /// The calls the store runs at once.
    #[arg(long, default_value_t = 16)]
    call_threads: usize,
    /// Holds every call this long in the store: a run with it shows that the time of a call is
    /// what the store took.
    #[arg(long, default_value_t = 0, value_name = "MICROSECONDS")]
    planted_us: u64,
    /// Sends the second resume of each sandbox under the operation of the first, which a store
    /// accepts as a repeat: the run must end as unsound.
    #[arg(long)]
    broken: bool,
    /// Runs a small load, whatever the other sizes say.
    #[arg(long)]
    check: bool,
}

impl Args {
    /// The arguments of the run: those of a check are small.
    fn settled(&self) -> Result<Self> {
        let mut args = self.clone();
        if args.check {
            args.callers = vec![1, 8];
            (args.lives, args.reads, args.races) = (16, 64, 8);
            (args.rounds, args.tombstones) = (1, vec![0, 500]);
        }
        if args.callers.iter().any(|n| !(1..=CALLERS).contains(n)) {
            return refuse(format!("--callers takes 1 to {CALLERS}"));
        }
        if args.lives == 0 || args.reads == 0 || args.rounds == 0 || args.call_threads == 0 {
            return refuse("--lives, --reads, --rounds and --call-threads take 1 at least");
        }
        Ok(args)
    }
}

/// What the store said to one call.
#[derive(Debug)]
enum Said {
    Accepted,
    Refused,
    /// Neither: the store did not answer, or failed.
    Failed(String),
}

/// One round of a cell.
#[derive(Clone, Copy, Debug, Serialize)]
struct Round {
    /// Of the accepted calls, in microseconds.
    p50_us: f64,
    p99_us: f64,
    max_us: f64,
    /// The accepted calls a second of all callers together, where the cell sends nothing else.
    #[serde(skip_serializing_if = "Option::is_none")]
    per_second: Option<f64>,
}

/// One call, by how many callers and over how many tombstones.
#[derive(Clone, Debug, Serialize)]
pub(crate) struct Cell {
    call: &'static str,
    callers: usize,
    tombstones: u64,
    accepted: u64,
    refused: u64,
    rounds: Vec<Round>,
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct Report {
    backend: &'static str,
    call_threads: usize,
    planted_us: u64,
    /// The schema the run left on a server that is not its own.
    schema_left: Option<String>,
    cells: Vec<Cell>,
    /// The calls of the whole run, by name: accepted and refused.
    counts: BTreeMap<&'static str, (u64, u64)>,
    /// Every answer that was not the one the call must get.
    pub(crate) unsound: Vec<String>,
}

impl Figures for Report {
    fn figures(&self, metrics: &mut Metrics) {
        for cell in &self.cells {
            let place = format!("{}/{} tombstones", cell.callers, cell.tombstones);
            let name = |figure: &str| format!("{}/{place}/{figure}", cell.call);
            let middle = |of: fn(&Round) -> Option<f64>| median(cell.rounds.iter().filter_map(of));
            metrics.lower(name("p50"), middle(|round| Some(round.p50_us)), "us");
            metrics.lower(name("p99"), middle(|round| Some(round.p99_us)), "us");
            metrics.higher(name("rate"), middle(|round| round.per_second), "1/s");
        }
    }
}

impl Report {
    pub(crate) fn text(&self) -> String {
        let mut text = format!(
            "{}\ncall      callers  tombstones   accepted  refused   p50 us (rounds)      p99 us   a second",
            self.backend
        );
        for cell in &self.cells {
            let p50 = Summary::of(&cell.rounds.iter().map(|r| r.p50_us).collect::<Vec<_>>());
            let Some(p50) = p50 else { continue };
            let p99 = median(cell.rounds.iter().map(|r| r.p99_us)).unwrap_or(f64::NAN);
            let rate = median(cell.rounds.iter().filter_map(|r| r.per_second));
            text.push_str(&format!(
                "\n{:9} {:7}  {:10} {:10} {:8}  {:7.0} ({:.0}-{:.0})  {:8.0}   {}",
                cell.call,
                cell.callers,
                cell.tombstones,
                cell.accepted,
                cell.refused,
                p50.p50,
                p50.min,
                p50.max,
                p99,
                rate.map(|rate| format!("{rate:.0}")).unwrap_or_default(),
            ));
        }
        text
    }
}

fn now_ms() -> i64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |since| since.as_millis() as i64)
}

/// A store that serves, and the client that calls it.
struct Served {
    client: Arc<StoreClient>,
    /// Asks nothing more of the store's listener once it is dropped.
    _stop: tokio::sync::oneshot::Sender<()>,
    tombstones: u64,
    /// The first sandbox no cell has used yet.
    next: AtomicU64,
    nodes: [Node; 2],
    // The runtime ends before the database is taken away.
    runtime: Option<Runtime>,
    held: Held,
}

impl Drop for Served {
    fn drop(&mut self) {
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_timeout(Duration::from_secs(10));
        }
    }
}

fn serve(args: &Args, tombstones: u64, callers: &Runtime) -> Result<Served> {
    let (database, held) = fresh(&args.database, args.call_threads)?;
    let bounds = CallBounds {
        call_threads: args.call_threads,
        ..CallBounds::default()
    };
    let store = Store::new(database, bounds);
    let from_and_to = [Node::new(1)?, Node::new(2)?];
    for node in &from_and_to {
        let record = node.record()?;
        store
            .call_blocking(Access::Write, &|tx| nodes::register(tx, &record))
            .map_err(part("registering a node"))?;
    }
    lay(&store, &from_and_to[0], tombstones)?;
    let tokens = Tokens::of(&RoleTokens {
        api_server: vec![TOKEN.to_owned()],
        admin_worker: vec!["the-bench-has-no-admin-worker".to_owned()],
        collector: Vec::new(),
        scraper: Vec::new(),
    })
    .map_err(part("the store's tokens"))?;
    let mut router = router(AppState {
        store,
        tokens: Arc::new(tokens),
        registry: &REGISTRY,
    });
    if args.planted_us > 0 {
        let planted = Duration::from_micros(args.planted_us);
        router = router.layer(axum::middleware::from_fn(
            move |request: axum::extract::Request, next: axum::middleware::Next| async move {
                // It spins: a timer is not that exact.
                let until = Instant::now() + planted;
                while Instant::now() < until {
                    std::hint::spin_loop();
                }
                next.run(request).await
            },
        ));
    }
    let runtime = Builder::new_multi_thread()
        .thread_name("store")
        .enable_all()
        .max_blocking_threads(args.call_threads + 4)
        .build()
        .context(IoSnafu {
            what: "starting the store's runtime",
        })?;
    let flags = ListenFlags {
        listen: SocketAddr::from((Ipv4Addr::LOCALHOST, 0)),
        transport: ListenerMode::LoopbackCleartext,
        health_listen: None,
        lame_duck_secs: 0,
        max_connections: 4_096,
        tls_cert: None,
        tls_key: None,
        tls_ca: None,
    };
    let listener = runtime
        .block_on(flags.bind(None))
        .map_err(part("the store's listener"))?;
    let address = listener.local_addr().context(IoSnafu {
        what: "the store's address",
    })?;
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    runtime.spawn(async move {
        let stop = async {
            let _ = stopped.await;
        };
        flags.serve(listener, router, stop).await;
    });
    let transport = {
        let _entered = callers.enter();
        HttpTransport::new(None, Duration::from_secs(5))
    };
    let origin = format!("http://{}", address.address);
    Ok(Served {
        client: Arc::new(StoreClient::new(Arc::new(transport), origin, TOKEN.into())),
        _stop: stop,
        tombstones,
        next: AtomicU64::new(0),
        nodes: from_and_to,
        runtime: Some(runtime),
        held,
    })
}

/// Lays `count` ends of sandboxes into the store.
fn lay(store: &Store, node: &Node, count: u64) -> Result<()> {
    for first in (0..count).step_by(LAID_AT_ONCE as usize) {
        let mut laid = Vec::new();
        for n in first..count.min(first + LAID_AT_ONCE) {
            let command: AnchorCommand =
                boundary::from_value(tombstone(LAID + n)).map_err(part("a tombstone"))?;
            laid.push((sandbox(node, LAID + n)?.to_string(), command));
        }
        store
            .call_blocking(Access::Write, &|tx| {
                for (sandbox, command) in &laid {
                    anchors::put(tx, sandbox, command)?;
                }
                Ok(())
            })
            .map_err(part("laying the tombstones"))?;
    }
    Ok(())
}

/// The calls one caller sent, by name.
#[derive(Debug, Default)]
struct Took {
    accepted: BTreeMap<&'static str, Vec<f64>>,
    refused: BTreeMap<&'static str, u64>,
    unsound: Vec<String>,
}

impl Took {
    /// Notes a call that was to be accepted, or refused, and took `took`.
    fn note(&mut self, call: &'static str, accept: bool, took: Duration, said: &Said) {
        match said {
            Said::Accepted => {
                let times = self.accepted.entry(call).or_default();
                times.push(took.as_nanos() as f64 / 1e3);
            }
            Said::Refused => *self.refused.entry(call).or_default() += 1,
            Said::Failed(_) => {}
        }
        if !matches!(
            (said, accept),
            (Said::Accepted, true) | (Said::Refused, false)
        ) {
            let must = if accept { "accepted" } else { "refused" };
            let was = match said {
                Said::Accepted => "it was accepted",
                Said::Refused => "it was refused",
                Said::Failed(why) => why,
            };
            self.unsound.push(format!("{call} must be {must}: {was}"));
        }
    }

    fn merge(&mut self, other: Took) {
        for (call, times) in other.accepted {
            self.accepted.entry(call).or_default().extend(times);
        }
        for (call, refused) in other.refused {
            *self.refused.entry(call).or_default() += refused;
        }
        self.unsound.extend(other.unsound);
    }
}

/// What a caller sends with.
#[derive(Clone)]
struct Caller {
    client: Arc<StoreClient>,
}

impl Caller {
    fn failed(error: &ApiError) -> Said {
        Said::Failed(error.to_string())
    }

    /// One call, and how long its caller waited for the decoded answer.
    async fn timed(&self, call: impl Future<Output = Said>) -> (Duration, Said) {
        let started = Instant::now();
        let said = call.await;
        (started.elapsed(), said)
    }

    async fn command(&self, sandbox: SandboxId, body: Vec<u8>) -> Said {
        let path = InternalPath::new("/internal/v1/anchors").segment(sandbox);
        match self.client.send(Method::PUT, &path, Some(body)).await {
            Ok(reply) if reply.status.is_success() => {
                match decode_reply::<AnchorWrite>(Peer::Store, &reply) {
                    Ok(_) => Said::Accepted,
                    Err(error) => Self::failed(&error),
                }
            }
            Ok(reply) if reply.status.is_client_error() => Said::Refused,
            Ok(reply) => Said::Failed(format!("the store answered {}", reply.status)),
            Err(error) => Self::failed(&error),
        }
    }

    async fn archive(&self, body: Vec<u8>) -> Said {
        let path = InternalPath::new("/internal/v1/archives/commits");
        let answer = self.client.call(Method::POST, &path, Some(body)).await;
        match answer {
            Ok((_, ArchiveCommitAnswer { outcome, .. })) => match outcome {
                ArchiveCommitOutcome::Committed => Said::Accepted,
                _ => Said::Refused,
            },
            Err(error) => Self::failed(&error),
        }
    }

    async fn read(&self, sandbox: SandboxId) -> Said {
        let anchor: Result<Option<SandboxAnchor>, _> = self.client.anchor(&sandbox).await;
        match anchor {
            Ok(Some(_)) => Said::Accepted,
            Ok(None) => Said::Refused,
            Err(error) => Self::failed(&error),
        }
    }

    async fn poll(&self, held: &FeedMark) -> Said {
        match self.client.nodes_watch(held, 256).await {
            Ok(batch) if batch.events.is_empty() && !batch.reset => Said::Accepted,
            Ok(_) => Said::Failed("a registry at rest named a node".to_owned()),
            Err(error) => Self::failed(&error),
        }
    }
}

/// The figures of one cell's accepted calls, by call.
type Cells = BTreeMap<(&'static str, usize, u64), Cell>;

/// Runs `count` pieces of work on `callers` tasks, each of which takes the next piece when it is
/// through with the last.
async fn share<F>(callers: usize, count: u64, work: impl Fn(u64) -> F) -> Result<Took>
where
    F: Future<Output = Took> + Send + 'static,
{
    // Each caller's pieces are fixed: the work does not depend on who is faster.
    let pieces: Vec<Vec<F>> = (0..callers as u64)
        .map(|caller| (caller..count).step_by(callers).map(&work).collect())
        .collect();
    let tasks: Vec<_> = pieces
        .into_iter()
        .map(|pieces| {
            tokio::spawn(async move {
                let mut took = Took::default();
                for piece in pieces {
                    took.merge(piece.await);
                }
                took
            })
        })
        .collect();
    let mut all = Took::default();
    for task in tasks {
        all.merge(joined(task.await)?);
    }
    Ok(all)
}

fn joined<T>(task: std::result::Result<T, tokio::task::JoinError>) -> Result<T> {
    task.map_err(|error| {
        ToolSnafu {
            what: "a caller",
            said: error.to_string(),
        }
        .build()
    })
}

impl Served {
    fn caller(&self) -> Caller {
        Caller {
            client: Arc::clone(&self.client),
        }
    }

    /// Whole lives, of sandboxes no cell has used.
    async fn lives(&self, args: &Args, callers: usize) -> Result<Took> {
        let first = self.next.fetch_add(args.lives, Ordering::Relaxed);
        let [from, to] = &self.nodes;
        let now = now_ms();
        let mut lives = (first..first + args.lives)
            .map(|n| Life::new(n, from, to, now))
            .collect::<Result<Vec<_>>>()?;
        if args.broken {
            for life in &mut lives {
                life.late_resume.clone_from(&life.resume);
            }
        }
        share(callers, args.lives, |at| {
            let caller = self.caller();
            let life = lives[at as usize].clone();
            async move {
                let mut took = Took::default();
                let id = life.sandbox;
                let (time, said) = caller.timed(caller.archive(life.archive)).await;
                took.note("archive", true, time, &said);
                for (call, accept, body) in [
                    ("resume", true, life.resume),
                    ("resume", false, life.late_resume),
                    ("confirm", true, life.confirm),
                    ("kill", true, life.kill),
                ] {
                    let (time, said) = caller.timed(caller.command(id, body)).await;
                    took.note(call, accept, time, &said);
                }
                took
            }
        })
        .await
    }

    /// Reads of the anchors of the lives that ended.
    async fn reads(&self, args: &Args, callers: usize) -> Result<Took> {
        let ended = self.next.load(Ordering::Relaxed).max(1);
        let ids = (0..ended)
            .map(|n| sandbox(&self.nodes[0], n))
            .collect::<Result<Vec<_>>>()?;
        share(callers, args.reads, |at| {
            let caller = self.caller();
            // A step that shares no factor with the number of sandboxes but by chance.
            let id = ids[(at as usize).wrapping_mul(7_919) % ids.len()];
            async move {
                let mut took = Took::default();
                let (time, said) = caller.timed(caller.read(id)).await;
                took.note("read", true, time, &said);
                took
            }
        })
        .await
    }

    /// The question an idle replica asks each second: what changed in the node registry.
    async fn polls(&self, args: &Args, callers: usize) -> Result<Took> {
        let read = self.client.nodes_snapshot().await;
        let read = read.map_err(part("reading the node registry"))?;
        let held = FeedMark::new(read.epoch, read.revision);
        share(callers, args.reads, |_| {
            let caller = self.caller();
            let held = held.clone();
            async move {
                let mut took = Took::default();
                let (time, said) = caller.timed(caller.poll(&held)).await;
                took.note("poll", true, time, &said);
                took
            }
        })
        .await
    }

    /// Archived sandboxes that every caller resumes at once: one of them gets each.
    async fn races(&self, args: &Args, callers: usize) -> Result<Took> {
        let mut all = Took::default();
        let [from, to] = &self.nodes;
        let now = now_ms();
        for _ in 0..args.races {
            let n = self.next.fetch_add(1, Ordering::Relaxed);
            let life = Life::new(n, from, to, now)?;
            let caller = self.caller();
            if !matches!(caller.archive(life.archive).await, Said::Accepted) {
                all.unsound
                    .push("the archive of a race was not taken".to_owned());
                continue;
            }
            let start = Arc::new(Barrier::new(callers));
            let tasks: Vec<_> = Life::resumes(n, from, to, now, callers as u8)?
                .into_iter()
                .map(|body| {
                    let (caller, start) = (self.caller(), Arc::clone(&start));
                    tokio::spawn(async move {
                        start.wait().await;
                        caller.timed(caller.command(life.sandbox, body)).await
                    })
                })
                .collect();
            let mut won = 0;
            for task in tasks {
                let (time, said) = joined(task.await)?;
                let accepted = matches!(said, Said::Accepted);
                won += u64::from(accepted);
                all.note("race", accepted, time, &said);
            }
            if won != 1 {
                all.unsound
                    .push(format!("{won} resumes of one sandbox were accepted"));
            }
        }
        Ok(all)
    }

    /// One round of every cell of this store.
    async fn round(&self, args: &Args, cells: &mut Cells, unsound: &mut Vec<String>) -> Result<()> {
        for callers in &args.callers {
            let callers = *callers;
            for case in ["life", "read", "poll", "race"] {
                let started = Instant::now();
                let took = match case {
                    "life" => self.lives(args, callers).await?,
                    "read" => self.reads(args, callers).await?,
                    "poll" => self.polls(args, callers).await?,
                    _ if callers == 1 => continue,
                    _ => self.races(args, callers).await?,
                };
                let wall = started.elapsed().as_secs_f64();
                let alone = matches!(case, "read" | "poll");
                self.put(cells, callers, &took, alone.then_some(wall));
                unsound.extend(took.unsound);
            }
        }
        Ok(())
    }

    fn put(&self, cells: &mut Cells, callers: usize, took: &Took, wall: Option<f64>) {
        for (call, times) in &took.accepted {
            let cell = cells
                .entry((call, callers, self.tombstones))
                .or_insert_with(|| Cell {
                    call,
                    callers,
                    tombstones: self.tombstones,
                    accepted: 0,
                    refused: 0,
                    rounds: Vec::new(),
                });
            cell.accepted += times.len() as u64;
            cell.refused += took.refused.get(call).copied().unwrap_or(0);
            if let Some(summary) = Summary::of(times) {
                cell.rounds.push(Round {
                    p50_us: summary.p50,
                    p99_us: summary.p99,
                    max_us: summary.max,
                    per_second: wall.map(|wall| times.len() as f64 / wall),
                });
            }
        }
    }
}

pub(crate) fn run(args: &Args) -> Result<Report> {
    let args = args.settled()?;
    let callers = Builder::new_multi_thread()
        .thread_name("callers")
        .enable_all()
        .build()
        .context(IoSnafu {
            what: "starting the callers' runtime",
        })?;
    let stores = args
        .tombstones
        .iter()
        .map(|tombstones| serve(&args, *tombstones, &callers))
        .collect::<Result<Vec<_>>>()?;
    let (mut cells, mut unsound) = (Cells::new(), Vec::new());
    callers.block_on(async {
        for _ in 0..args.rounds {
            for store in &stores {
                store.round(&args, &mut cells, &mut unsound).await?;
            }
        }
        Ok::<_, Error>(())
    })?;
    let mut counts: BTreeMap<&'static str, (u64, u64)> = BTreeMap::new();
    for cell in cells.values() {
        let count = counts.entry(cell.call).or_default();
        count.0 += cell.accepted;
        count.1 += cell.refused;
    }
    // The first of many alike tells what is wrong.
    unsound.sort();
    unsound.dedup();
    unsound.truncate(20);
    Ok(Report {
        backend: match args.database.backend {
            agentrun_cp_store::config::BackendKind::Sqlite => "sqlite",
            agentrun_cp_store::config::BackendKind::Postgres => "postgres",
        },
        call_threads: args.call_threads,
        planted_us: args.planted_us,
        schema_left: stores.iter().find_map(|store| store.held.schema.clone()),
        cells: cells.into_values().collect(),
        counts,
        unsound,
    })
}
