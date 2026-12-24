//! What the public path's benches share: threads that repeat one step for a time, and the JSON
//! record with the host's facts that each bench prints.

use std::sync::Barrier;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use agentrun_bench::host::{Host, command_output};
use agentrun_bench::stats::Summary;
use clap::Args;
use serde::Serialize;

/// The version of the records; results of two versions are not compared.
const SCHEMA: u32 = 1;

/// Steps between two looks at the clock's flag.
const BATCH: u64 = 256;

/// How the cells of a bench are run.
#[derive(Clone, Debug, Args)]
pub struct Cells {
    /// The threads of each cell.
    #[arg(long, value_delimiter = ',', default_values_t = [1usize, 4, 16, 64])]
    pub threads: Vec<usize>,
    /// How long one round of a cell runs.
    #[arg(long, default_value_t = 2_000)]
    pub cell_ms: u64,
    /// The rounds; the cells of one round run one after the other, so that a change of the host's
    /// load meets each cell alike.
    #[arg(long, default_value_t = 3)]
    pub rounds: usize,
}

/// One cell: a case at a number of threads.
#[derive(Clone, Debug, Serialize)]
pub struct Cell {
    /// The case.
    pub case: &'static str,
    /// The threads.
    pub threads: usize,
    /// Nanoseconds a thread took for one step, by round.
    pub ns: Vec<f64>,
    /// Their median.
    pub median_ns: Option<f64>,
}

/// The record a bench prints.
#[derive(Debug, Serialize)]
struct Record<'a, C: Serialize> {
    schema: u32,
    bench: &'static str,
    commit: Option<String>,
    build: &'static str,
    command: Vec<String>,
    host: Host,
    cells: &'a [C],
}

/// Runs `step` on `threads` threads for `time`; answers the nanoseconds one thread took for a
/// step. `state` makes each thread's own state from its index.
pub fn repeat<S>(
    threads: usize,
    time: Duration,
    state: impl Fn(usize) -> S + Sync,
    step: impl Fn(&mut S) + Sync,
) -> f64 {
    let threads = threads.max(1);
    let stop = AtomicBool::new(false);
    let start = Barrier::new(threads + 1);
    let (steps, wall) = std::thread::scope(|scope| {
        let running: Vec<_> = (0..threads)
            .map(|index| {
                let (stop, start, state, step) = (&stop, &start, &state, &step);
                scope.spawn(move || {
                    let mut state = state(index);
                    start.wait();
                    let mut steps = 0u64;
                    while !stop.load(Ordering::Relaxed) {
                        for _ in 0..BATCH {
                            step(&mut state);
                        }
                        steps += BATCH;
                    }
                    steps
                })
            })
            .collect();
        start.wait();
        let started = Instant::now();
        std::thread::sleep(time);
        stop.store(true, Ordering::Relaxed);
        let wall = started.elapsed();
        let steps: u64 = running
            .into_iter()
            .map(|thread| thread.join().unwrap_or(0))
            .sum();
        (steps, wall)
    });
    if steps == 0 {
        return f64::INFINITY;
    }
    wall.as_nanos() as f64 * threads as f64 / steps as f64
}

/// Runs every case at every number of threads, round by round.
pub fn cells(
    args: &Cells,
    cases: &[&'static str],
    mut run: impl FnMut(&'static str, usize, Duration) -> f64,
) -> Vec<Cell> {
    let mut cells: Vec<Cell> = cases
        .iter()
        .flat_map(|case| {
            args.threads.iter().map(|threads| Cell {
                case,
                threads: *threads,
                ns: Vec::new(),
                median_ns: None,
            })
        })
        .collect();
    let time = Duration::from_millis(args.cell_ms);
    for _ in 0..args.rounds.max(1) {
        for cell in &mut cells {
            cell.ns.push(run(cell.case, cell.threads, time));
        }
    }
    for cell in &mut cells {
        cell.median_ns = Summary::of(&cell.ns).map(|summary| summary.p50);
    }
    cells
}

/// Prints the record of `bench`.
pub fn print<C: Serialize>(bench: &'static str, cells: &[C]) -> serde_json::Result<()> {
    let record = Record {
        schema: SCHEMA,
        bench,
        commit: command_output("git", &["rev-parse", "--short=12", "HEAD"]),
        build: if cfg!(debug_assertions) {
            "debug"
        } else {
            "optimised"
        },
        command: std::env::args().collect(),
        host: Host::read(false),
        cells,
    };
    println!("{}", serde_json::to_string_pretty(&record)?);
    Ok(())
}
