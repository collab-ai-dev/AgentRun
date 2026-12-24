//! `metrics`: what an increment of a metric costs the thread that makes it, alone and while other
//! threads increment the same family.
//!
//! `one` is a series that every thread adds to; `labels` a family where each thread has a series
//! of its own, whose cells lie next to each other; `sharded` one series that keeps a copy for each
//! of 16 threads on cache lines of its own; `histogram` an observation.

use std::sync::atomic::{AtomicU64, Ordering};

use agentrun_bench::head::{Figures, Metrics};
use agentrun_bench::steps::{self, Cell, Cells};
use agentrun_metrics::{Counter, Descriptor, Histogram, LabelSet, ShardedCounter};
use serde::Serialize;

use crate::error::{Result, refuse};

const CASES: [&str; 4] = ["one", "labels", "sharded", "histogram"];
const EDGES: [f64; 12] = [
    0.001, 0.0025, 0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0,
];

/// Sixteen series: each thread's own.
#[derive(Clone, Copy, Debug, LabelSet)]
#[label(name = "thread")]
enum Slot {
    S0,
    S1,
    S2,
    S3,
    S4,
    S5,
    S6,
    S7,
    S8,
    S9,
    S10,
    S11,
    S12,
    S13,
    S14,
    S15,
}

const SLOTS: [Slot; 16] = [
    Slot::S0,
    Slot::S1,
    Slot::S2,
    Slot::S3,
    Slot::S4,
    Slot::S5,
    Slot::S6,
    Slot::S7,
    Slot::S8,
    Slot::S9,
    Slot::S10,
    Slot::S11,
    Slot::S12,
    Slot::S13,
    Slot::S14,
    Slot::S15,
];

static ONE: Counter = Counter::new(Descriptor::new("agentrun_bench_one_total", "Increments."));
static LABELS: Counter<Slot, { Slot::CARDINALITY }> = Counter::new(Descriptor::new(
    "agentrun_bench_labels_total",
    "Increments by thread.",
));
static SHARDED: ShardedCounter<16> = ShardedCounter::new(Descriptor::new(
    "agentrun_bench_sharded_total",
    "Increments.",
));
static HISTOGRAM: Histogram<12> = Histogram::new(
    Descriptor::new("agentrun_bench_observed_seconds", "Observations."),
    &EDGES,
);

#[derive(Clone, Debug, clap::Args)]
pub(crate) struct Args {
    #[command(flatten)]
    cells: Cells,
    /// Short cells of one and two threads, judged by what the metrics hold.
    #[arg(long)]
    check: bool,
    /// Counts a step that makes no increment: the run must call itself unsound.
    #[arg(long, hide = true)]
    broken: bool,
}

#[derive(Debug, Serialize)]
pub(crate) struct Report {
    cells: Vec<Cell>,
    pub(crate) unsound: Vec<String>,
}

impl Figures for Report {
    fn figures(&self, metrics: &mut Metrics) {
        for cell in &self.cells {
            cell.figures(metrics);
        }
    }
}

impl Report {
    pub(crate) fn text(&self) -> String {
        let mut text = "case       threads   ns by round".to_owned();
        for cell in &self.cells {
            let rounds: Vec<String> = cell.ns.iter().map(|ns| format!("{ns:.1}")).collect();
            text += &format!(
                "\n{:<11}{:>7}   {}",
                cell.case,
                cell.threads,
                rounds.join(" ")
            );
        }
        text
    }
}

/// What each metric holds.
fn held(case: &str) -> u64 {
    match case {
        "one" => ONE.value(),
        "labels" => SLOTS.iter().map(|slot| LABELS.get(*slot)).sum(),
        "sharded" => SHARDED.value(),
        _ => HISTOGRAM.count(),
    }
}

pub(crate) fn run(args: &Args) -> Result<Report> {
    let mut cells = args.cells.clone();
    if args.check {
        cells.threads = vec![1, 2];
        cells.cell_ms = 20;
        cells.rounds = 1;
    }
    if cells
        .cases
        .iter()
        .any(|named| !CASES.contains(&named.as_str()))
    {
        return refuse(format!("--cases names none of these: {}", CASES.join(", ")));
    }
    let mut unsound = Vec::new();
    let made = AtomicU64::new(0);
    let measured = steps::cells(&cells, &CASES, |case, threads, time| {
        let before = held(case);
        made.store(0, Ordering::Relaxed);
        // A thread's own count, given up at its end.
        let start = |thread: usize| Counted {
            thread,
            steps: 0,
            made: &made,
        };
        let add: fn(usize) = match case {
            "one" => |_| ONE.inc(),
            "labels" => |thread| LABELS.with(SLOTS[thread % SLOTS.len()]).inc(),
            "sharded" => |_| SHARDED.inc(),
            _ => |thread| HISTOGRAM.observe(thread as u64 * 1_000),
        };
        let broken = args.broken;
        let ns = steps::repeat(threads, time, start, |state| {
            state.steps += 1;
            if !(broken && state.steps == 1) {
                add(state.thread);
            }
        });
        let (grew, wanted) = (held(case) - before, made.load(Ordering::Relaxed));
        if grew != wanted {
            unsound.push(format!(
                "{case} of {threads} threads grew by {grew} in {wanted} steps"
            ));
        }
        ns
    });
    Ok(Report {
        cells: measured,
        unsound,
    })
}

struct Counted<'a> {
    thread: usize,
    steps: u64,
    made: &'a AtomicU64,
}

impl Drop for Counted<'_> {
    fn drop(&mut self) {
        self.made.fetch_add(self.steps, Ordering::Relaxed);
    }
}
