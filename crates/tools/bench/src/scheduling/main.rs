//! `agentrun-bench-scheduling`: the scheduler's benches. `cell` runs the production placement
//! worker against production placement actors over mock ledgers and a simulated link, for up to
//! thousands of nodes and several replicas, in wall or in virtual time; `round` is the cell that
//! shows what an engine's rounds cost, `placement` times one placement's parts alone, `threads`
//! runs them on many threads at once, `facts` tells what a replica keeps of each node and what a
//! report costs it. Each writes its report as JSON (to `--output`, else
//! standard output) and in a few lines to standard error.
//!
//! Exit codes: 0 every check of the run held; 1 one did not; 2 the flags were refused; 3 the run
//! failed.

#![forbid(unsafe_code)]

mod cell;
mod cli;
mod clock;
mod draw;
mod ended;
mod error;
mod facts;
mod link;
mod load;
mod node;
mod parts;
mod readings;
mod report;
mod scenario;
mod threads;

use std::process::ExitCode;

use agentrun_allocator as _;
use agentrun_bench::head::{Figures, Head, Metrics};
use clap::Parser as _;
use serde::Serialize;
use snafu::ResultExt;
use tokio::runtime::{Builder, Runtime};

use crate::cell::Grounds;
use crate::cli::{CellArgs, Cli, Command};
use crate::error::{Error, IoSnafu, JsonSnafu, Result};
use crate::report::CellReport;

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(&cli) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(error) => {
            eprintln!("agentrun-bench-scheduling: {error}");
            ExitCode::from(if matches!(error, Error::Config { .. }) {
                2
            } else {
                3
            })
        }
    }
}

fn run(cli: &Cli) -> Result<bool> {
    let head = Head::open(
        match &cli.command {
            Command::Cell(_) => "scheduling cell",
            Command::Round(_) => "scheduling round",
            Command::Placement(_) => "scheduling placement",
            Command::Facts(_) => "scheduling facts",
            Command::Threads(_) => "scheduling threads",
        },
        false,
    );
    match &cli.command {
        Command::Cell(args) => {
            let report = run_cell(args)?;
            eprintln!("{}", report.text());
            let held = report.failed_checks().is_empty();
            store(cli, head, report)?;
            Ok(held)
        }
        Command::Round(args) => {
            let mut rounds = Vec::new();
            for nodes in &args.nodes {
                let report = run_cell(&args.cell(*nodes))?;
                eprintln!("{}\n", report.text());
                rounds.push(report);
            }
            let held = rounds.iter().all(|of| of.failed_checks().is_empty());
            store(cli, head, Rounds { rounds })?;
            Ok(held)
        }
        Command::Placement(args) => {
            let report = parts::run(args)?;
            eprintln!("{}", report.text());
            store(cli, head, report)?;
            Ok(true)
        }
        Command::Facts(args) => {
            let report = facts::run(args)?;
            eprintln!("{}", report.text());
            store(cli, head, report)?;
            Ok(true)
        }
        Command::Threads(args) => {
            let report = threads::run(args)?;
            eprintln!("{}", report.text());
            store(cli, head, report)?;
            Ok(true)
        }
    }
}

/// One cell for each size.
#[derive(Serialize)]
struct Rounds {
    rounds: Vec<CellReport>,
}

impl Figures for Rounds {
    fn figures(&self, metrics: &mut Metrics) {
        for round in &self.rounds {
            round.figures(metrics);
        }
    }
}

fn store<T: Figures + Serialize>(cli: &Cli, head: Head, result: T) -> Result<()> {
    let json = serde_json::to_vec_pretty(&head.report(result)).context(JsonSnafu {
        what: "encoding the report",
    })?;
    match &cli.output {
        Some(path) => std::fs::write(path, json).context(IoSnafu {
            what: "writing the report",
        }),
        None => {
            use std::io::Write as _;
            std::io::stdout().write_all(&json).context(IoSnafu {
                what: "writing the report",
            })
        }
    }
}

fn runtime(name: &str, workers: u32) -> Result<Runtime> {
    Builder::new_multi_thread()
        .worker_threads(workers as usize)
        .thread_name(name)
        .enable_all()
        .build()
        .context(IoSnafu {
            what: "starting a runtime",
        })
}

fn run_cell(args: &CellArgs) -> Result<CellReport> {
    args.check()?;
    if args.virtual_time {
        return run_virtual(args);
    }
    let start = |count: u32, name: &str, workers: u32| -> Result<Vec<Runtime>> {
        (0..count)
            .map(|index| runtime(&format!("{name}-{index}"), workers))
            .collect()
    };
    let replicas = start(args.schedulers, "scheduler", args.scheduler_workers)?;
    let batches = start(args.batches(), "nodes", args.node_workers)?;
    let load = runtime("load", args.load_workers)?;
    let handles = |of: &[Runtime]| of.iter().map(|runtime| runtime.handle().clone()).collect();
    let grounds = Grounds {
        replicas: handles(&replicas),
        batches: handles(&batches),
        load: load.handle().clone(),
    };
    let coordinator = Builder::new_current_thread()
        .enable_all()
        .build()
        .context(IoSnafu {
            what: "starting a runtime",
        })?;
    let ran = coordinator.block_on(cell::run(args, &grounds))?;
    let report = CellReport::of(args, ran);
    // What still runs is timers of a cell that ended: none is waited for.
    for runtime in replicas.into_iter().chain(batches) {
        runtime.shutdown_background();
    }
    load.shutdown_background();
    Ok(report)
}

#[cfg(any(test, feature = "virtual-time"))]
fn run_virtual(args: &CellArgs) -> Result<CellReport> {
    let runtime = Builder::new_current_thread()
        .enable_all()
        .start_paused(true)
        .build()
        .context(IoSnafu {
            what: "starting a runtime",
        })?;
    let ran = runtime.block_on(async { cell::run(args, &Grounds::here(args)).await })?;
    Ok(CellReport::of(args, ran))
}

#[cfg(not(any(test, feature = "virtual-time")))]
fn run_virtual(_: &CellArgs) -> Result<CellReport> {
    error::refuse(
        "--virtual-time",
        "this binary was built without the feature `virtual-time`",
    )
}

#[cfg(test)]
#[path = "cell.test.rs"]
mod tests;
