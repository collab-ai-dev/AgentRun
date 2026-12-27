//! Threads that repeat one step for a time, by case and number of threads: what the benches of one
//! in-process part share.

use std::process::ExitCode;
use std::sync::Barrier;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::head::{Figures, Head, Metrics};
use crate::stats::Summary;
use clap::Args;
use serde::Serialize;

/// Steps between two looks at the clock's flag.
const BATCH: u64 = 64;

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
    /// The cases to run, by name; all without it.
    #[arg(long, value_delimiter = ',')]
    pub cases: Vec<String>,
    /// The most times longer a step may take with the most threads than with the fewest, once the
    /// host's processors are shared out: above it the bench fails.
    #[arg(long)]
    pub most_disturbance: Option<f64>,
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

impl Figures for Cell {
    fn figures(&self, metrics: &mut Metrics) {
        let name = format!("{}/{}/ns", self.case, self.threads);
        metrics.lower(name, self.median_ns, "ns");
    }
}

/// Runs `step` on `threads` threads for `time`; answers the nanoseconds one thread took for a
/// step. `state` makes each thread's own state from its index. A thread's time ends with its last
/// step and not when it is told to stop: of a long step it takes many more by then.
pub fn repeat<S>(
    threads: usize,
    time: Duration,
    state: impl Fn(usize) -> S + Sync,
    step: impl Fn(&mut S) + Sync,
) -> f64 {
    let threads = threads.max(1);
    let stop = AtomicBool::new(false);
    let start = Barrier::new(threads + 1);
    let (steps, taken) = std::thread::scope(|scope| {
        let running: Vec<_> = (0..threads)
            .map(|index| {
                let (stop, start, state, step) = (&stop, &start, &state, &step);
                scope.spawn(move || {
                    let mut state = state(index);
                    start.wait();
                    let started = Instant::now();
                    let mut steps = 0u64;
                    while !stop.load(Ordering::Relaxed) {
                        for _ in 0..BATCH {
                            step(&mut state);
                        }
                        steps += BATCH;
                    }
                    (steps, started.elapsed())
                })
            })
            .collect();
        start.wait();
        std::thread::sleep(time);
        stop.store(true, Ordering::Relaxed);
        running
            .into_iter()
            .map(|thread| thread.join().unwrap_or_default())
            .fold((0, Duration::ZERO), |all, one| {
                (all.0 + one.0, all.1 + one.1)
            })
    });
    if steps == 0 {
        return f64::INFINITY;
    }
    taken.as_nanos() as f64 / steps as f64
}

/// Runs every case at every number of threads, round by round.
pub fn cells(
    args: &Cells,
    cases: &[&'static str],
    mut run: impl FnMut(&'static str, usize, Duration) -> f64,
) -> Vec<Cell> {
    let mut cells: Vec<Cell> = cases
        .iter()
        .filter(|case| args.cases.is_empty() || args.cases.iter().any(|named| named == *case))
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

/// How many times longer a step takes with the most threads than with the fewest, by case, beyond
/// what sharing the host's processors explains. It is 1 where the threads do not disturb each
/// other, and the number of processors where every step waits for the one before it. The best round
/// counts: another program on the host only adds time.
fn disturbance(cells: &[Cell], processors: usize) -> Vec<(&'static str, f64)> {
    let best = |cell: &Cell| {
        let shared = cell.threads.max(1) as f64 / cell.threads.clamp(1, processors.max(1)) as f64;
        cell.ns.iter().copied().fold(f64::INFINITY, f64::min) / shared
    };
    let mut cases: Vec<&'static str> = cells.iter().map(|cell| cell.case).collect();
    cases.dedup();
    cases
        .into_iter()
        .filter_map(|case| {
            let of = || cells.iter().filter(|cell| cell.case == case);
            let few = of().min_by_key(|cell| cell.threads)?;
            let many = of().max_by_key(|cell| cell.threads)?;
            Some((case, best(many) / best(few)))
        })
        .collect()
}

/// Prints the report that `head` opened. With a limit, it fails when the threads of a case disturb
/// each other more.
pub fn finish(head: Head, args: &Cells, cells: &[Cell]) -> ExitCode {
    let bench = head.bench.clone();
    if let Err(error) = head.print(cells) {
        eprintln!("agentrun-bench-{bench}: {error}");
        return ExitCode::FAILURE;
    }
    let Some(most) = args.most_disturbance else {
        return ExitCode::SUCCESS;
    };
    let processors = std::thread::available_parallelism().map_or(1, usize::from);
    let judged = disturbance(cells, processors);
    // A misspelt case judges nothing.
    let mut code = match judged.len() {
        0 => ExitCode::FAILURE,
        _ => ExitCode::SUCCESS,
    };
    for (case, times) in judged {
        eprintln!("agentrun-bench-{bench}: {case}: {times:.2} times, {most} allowed");
        // A case that never ran has no number, and is no pass.
        if !times.le(&most) {
            code = ExitCode::FAILURE;
        }
    }
    code
}

#[cfg(test)]
#[path = "steps.test.rs"]
mod tests;
