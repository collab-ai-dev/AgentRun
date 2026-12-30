//! `registrations`: a cell's nodes that all register at once, again and again, as after a power
//! cut, while the API servers follow the registry in pages. It says how many nodes one store
//! takes: how long a registration and a page last, and how far behind a follower falls.
//!
//! Each registration states its round. At the end every follower must hold every node at the last
//! round: a page that skipped a row that a later transaction had stamped lower would show here.

use std::collections::BTreeMap;
use std::sync::Barrier;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Instant;

use agentrun_bench::head::{Figures, Metrics};
use agentrun_cp_store::backend::Access;
use agentrun_cp_store::logic::nodes;
use agentrun_cp_store::{CallBounds, Store};
use agentrun_internal_api::feed::FeedMark;
use agentrun_internal_api::models::NodeRecord;
use parking_lot::Mutex;
use serde::Serialize;

use crate::database::{DatabaseArgs, fresh};
use crate::error::{Error, Result, part, refuse};
use crate::life::Node;

/// The resource in which a registration states its round, over a node's own CPU.
const RESOURCE: &str = "cpu_millis";
const BASE: u64 = 8_000;

#[derive(Clone, Debug, clap::Args)]
pub(crate) struct Args {
    #[command(flatten)]
    database: DatabaseArgs,
    /// The nodes that register.
    #[arg(long, default_value_t = 200)]
    nodes: usize,
    /// How often each of them does.
    #[arg(long, default_value_t = 30)]
    rounds: usize,
    /// The registrations on their way at once.
    #[arg(long, default_value_t = 16)]
    writers: usize,
    /// The API servers that follow the registry.
    #[arg(long, default_value_t = 3)]
    watchers: usize,
    /// The rows of one page.
    #[arg(long, default_value_t = 1_024)]
    page: i64,
    /// A short run, judged by what the followers hold.
    #[arg(long)]
    check: bool,
    /// Each follower drops one row: the run must call itself unsound.
    #[arg(long, hide = true)]
    broken: bool,
}

/// The times of one call, in microseconds.
#[derive(Clone, Debug, Default, Serialize)]
pub(crate) struct Times {
    calls: usize,
    p50_us: f64,
    p99_us: f64,
    max_us: f64,
}

impl Times {
    pub(crate) fn of(mut samples: Vec<f64>) -> Self {
        samples.sort_by(f64::total_cmp);
        let at = |share: f64| {
            let rank = (samples.len() as f64 * share).ceil() as usize;
            samples
                .get(rank.saturating_sub(1))
                .copied()
                .unwrap_or_default()
        };
        Times {
            calls: samples.len(),
            p50_us: at(0.50),
            p99_us: at(0.99),
            max_us: at(1.0),
        }
    }

    /// A line of a text report.
    pub(crate) fn row(&self, name: &str) -> String {
        format!(
            "\n{name:<30}{:>8}{:>11.0}{:>11.0}{:>11.0}",
            self.calls, self.p50_us, self.p99_us, self.max_us
        )
    }

    pub(crate) fn figures(&self, name: &str, metrics: &mut Metrics) {
        metrics.lower(format!("{name}/p50"), Some(self.p50_us), "us");
        metrics.lower(format!("{name}/p99"), Some(self.p99_us), "us");
        metrics.lower(format!("{name}/max"), Some(self.max_us), "us");
    }
}

/// What a run came to.
#[derive(Debug, Serialize)]
pub(crate) struct Report {
    backend: &'static str,
    schema_left: Option<String>,
    nodes: usize,
    rounds: usize,
    writers: usize,
    watchers: usize,
    /// From the first registration to the last one's answer.
    seconds: f64,
    registrations_per_sec: f64,
    registration: Times,
    /// The pages that held a row.
    page: Times,
    /// The most rows a follower read of one page.
    largest_page: usize,
    pub(crate) unsound: Vec<String>,
}

impl Figures for Report {
    fn figures(&self, metrics: &mut Metrics) {
        self.registration.figures("registration", metrics);
        self.page.figures("page", metrics);
        metrics.higher(
            "registrations",
            Some(self.registrations_per_sec),
            "per second",
        );
    }
}

impl Report {
    pub(crate) fn text(&self) -> String {
        let row = |name: &str, times: &Times| {
            format!(
                "\n{name:<14}{:>8} {:>10.0} {:>10.0} {:>10.0}",
                times.calls, times.p50_us, times.p99_us, times.max_us
            )
        };
        format!(
            "{}: {} nodes registered {} times in {:.1} s, {:.0} a second\n                 calls     p50 us     p99 us     max us{}{}",
            self.backend,
            self.nodes,
            self.rounds,
            self.seconds,
            self.registrations_per_sec,
            row("registration", &self.registration),
            row("page", &self.page)
        )
    }
}

/// The registration of `node` in `round`.
fn record(node: &Node, round: usize) -> Result<NodeRecord> {
    let mut record = node.record()?;
    record
        .allocatable
        .insert(RESOURCE.to_owned(), BASE + round as u64);
    Ok(record)
}

pub(crate) fn run(args: &Args) -> Result<Report> {
    let mut args = args.clone();
    if args.check {
        (args.nodes, args.rounds) = (20, 4);
    }
    if [args.nodes, args.rounds, args.writers, args.watchers].contains(&0) || args.page < 1 {
        return refuse("--nodes, --rounds, --writers, --watchers and --page are above 0");
    }
    let threads = args.writers + args.watchers;
    let (database, held) = fresh(&args.database, threads)?;
    let bounds = CallBounds {
        call_threads: threads,
        ..CallBounds::default()
    };
    let store = Store::new(database, bounds);
    let cell: Vec<Node> = (0..args.nodes).map(Node::new).collect::<Result<_>>()?;

    let next: Vec<AtomicUsize> = (0..args.rounds).map(|_| AtomicUsize::new(0)).collect();
    let round_ends = Barrier::new(args.writers);
    let is_over = AtomicBool::new(false);
    let taken = Mutex::new(Vec::with_capacity(args.nodes * args.rounds));
    let pages = Mutex::new(Vec::new());
    let first_error: Mutex<Option<Error>> = Mutex::new(None);
    let failed = |error: Error| {
        is_over.store(true, Ordering::Release);
        first_error.lock().get_or_insert(error);
    };
    // A round ends before the next begins, as a node waits for its answer: two registrations of
    // one node on their way at once could be taken in either order.
    let write = || {
        let mut own = Vec::new();
        for (round, next) in next.iter().enumerate() {
            while !is_over.load(Ordering::Acquire) {
                let Some(node) = cell.get(next.fetch_add(1, Ordering::Relaxed)) else {
                    break;
                };
                let answered = record(node, round + 1).and_then(|record| {
                    let began = Instant::now();
                    store
                        .call_blocking(Access::Write, &|tx| nodes::register(tx, &record))
                        .map_err(part("a registration"))?;
                    Ok(began.elapsed().as_secs_f64() * 1e6)
                });
                match answered {
                    Ok(took) => own.push(took),
                    Err(error) => failed(error),
                }
            }
            round_ends.wait();
        }
        taken.lock().extend(own);
    };
    let began = Instant::now();
    let mut seconds = 0.0;
    let mut held_by = Vec::new();
    std::thread::scope(|scope| {
        let followers: Vec<_> = (0..args.watchers)
            .map(|_| scope.spawn(|| follow(&store, &args, &is_over, &pages)))
            .collect();
        let writers: Vec<_> = (0..args.writers).map(|_| scope.spawn(write)).collect();
        for writer in writers {
            let _ = writer.join();
        }
        seconds = began.elapsed().as_secs_f64();
        is_over.store(true, Ordering::Release);
        for follower in followers {
            match follower.join() {
                Ok(Ok(held)) => held_by.push(held),
                Ok(Err(error)) => failed(error),
                Err(_) => {}
            }
        }
    });
    if let Some(error) = first_error.into_inner() {
        return Err(error);
    }

    let mut unsound = Vec::new();
    if held_by.len() != args.watchers {
        unsound.push(format!(
            "{} of {} followers ended",
            held_by.len(),
            args.watchers
        ));
    }
    let last = BASE + args.rounds as u64;
    for (i, held) in held_by.iter().enumerate() {
        let behind = held.rounds.values().filter(|round| **round != last).count();
        if held.rounds.len() != args.nodes || behind > 0 {
            unsound.push(format!(
                "follower {i} holds {} of {} nodes, {behind} of them at an earlier registration",
                held.rounds.len(),
                args.nodes
            ));
        }
    }
    let registration = Times::of(taken.into_inner());
    Ok(Report {
        backend: store.database().backend(),
        schema_left: held.schema.clone(),
        nodes: args.nodes,
        rounds: args.rounds,
        writers: args.writers,
        watchers: args.watchers,
        seconds,
        registrations_per_sec: registration.calls as f64 / seconds,
        registration,
        page: Times::of(pages.into_inner()),
        largest_page: held_by.iter().map(|held| held.largest).max().unwrap_or(0),
        unsound,
    })
}

/// What a follower holds at its end.
#[derive(Debug, Default)]
struct Held {
    /// The round of each node's registration that it read last.
    rounds: BTreeMap<String, u64>,
    largest: usize,
}

/// Follows the registry from its beginning until the writers are done and a page after that is
/// empty.
fn follow(
    store: &Store,
    args: &Args,
    is_over: &AtomicBool,
    pages: &Mutex<Vec<f64>>,
) -> Result<Held> {
    let mut held = Held::default();
    let mut mark = FeedMark::default();
    let mut own = Vec::new();
    loop {
        let was_over = is_over.load(Ordering::Acquire);
        let began = Instant::now();
        let batch = store
            .call_blocking(Access::Read, &|tx| nodes::watch(tx, &mark, args.page))
            .map_err(part("a page of the registry"))?;
        let rows = batch.events.len();
        if rows > 0 {
            own.push(began.elapsed().as_secs_f64() * 1e6);
        }
        held.largest = held.largest.max(rows);
        for event in batch.events {
            let round = event.node.allocatable.get(RESOURCE).copied();
            held.rounds
                .insert(event.node.instance.node_id, round.unwrap_or_default());
        }
        mark = FeedMark {
            epoch: batch.epoch,
            revision: batch.current_revision,
        };
        if was_over && rows == 0 && !batch.more {
            break;
        }
        if rows == 0 {
            // An API server's long poll waits; a turn of this loop is what it costs at the least.
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
    if args.broken {
        held.rounds.pop_first();
    }
    pages.lock().extend(own);
    Ok(held)
}
