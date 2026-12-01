//! `agentrun-sim`: runs a workload of the simulator with a seed and prints its report.
//!
//! ```text
//! agentrun-sim --workload scheduling --seed 7 --load-secs 600 --nodes 64 --replicas 5
//! agentrun-sim --workload all --seeds 1..20 --json
//! ```
//!
//! The run is deterministic: the same flags print the same digest. The exit status is 0 when
//! every invariant held, 1 when one broke, 2 when a run could not be set up.

#![forbid(unsafe_code)]

use std::process::ExitCode;
use std::time::Duration;

use agentrun_allocator as _;
use agentrun_cp_sim::{Report, SimConfig, Simulation, Workload};
use anyhow::{Context, Result, bail};
use clap::Parser;

/// The simulator's flags.
#[derive(Debug, Parser)]
#[command(
    name = "agentrun-sim",
    version,
    about = "Deterministic fault and scale workloads over the control plane's state machines"
)]
struct Flags {
    /// The workload: deadline-workload, node-workload, quota-dst, store-workload, scheduling,
    /// warm-workload, or all.
    #[arg(long, default_value = "all")]
    workload: String,
    /// The seed of one run.
    #[arg(long, default_value_t = 1)]
    seed: u64,
    /// A range of seeds `first..last` (last excluded), run one after another.
    #[arg(long)]
    seeds: Option<String>,
    /// How long creates arrive, in simulated seconds.
    #[arg(long)]
    load_secs: Option<u64>,
    /// How long the run settles after the load, in simulated seconds.
    #[arg(long)]
    settle_secs: Option<u64>,
    /// Nodes in the cell.
    #[arg(long)]
    nodes: Option<usize>,
    /// Scheduler replicas.
    #[arg(long)]
    replicas: Option<usize>,
    /// Creates a second, across the cell.
    #[arg(long)]
    rate: Option<u64>,
    /// Checks the invariants every simulated second instead of after every step.
    #[arg(long)]
    sparse_checks: bool,
    /// Prints each report as JSON.
    #[arg(long)]
    json: bool,
    /// Prints every event, call, effect and answer of the run, in order, to standard error.
    #[arg(long)]
    trace: bool,
}

fn seeds(flags: &Flags) -> Result<Vec<u64>> {
    let Some(range) = &flags.seeds else {
        return Ok(vec![flags.seed]);
    };
    let Some((first, last)) = range.split_once("..") else {
        bail!("--seeds is first..last");
    };
    let first: u64 = first.parse().context("the first seed")?;
    let last: u64 = last.parse().context("the last seed")?;
    if last <= first {
        bail!("--seeds names no seed");
    }
    Ok((first..last).collect())
}

fn workloads(flags: &Flags) -> Result<Vec<Workload>> {
    if flags.workload == "all" {
        return Ok(Workload::ALL.to_vec());
    }
    flags
        .workload
        .split(',')
        .map(|name| name.trim().parse::<Workload>().map_err(anyhow::Error::from))
        .collect()
}

fn config(flags: &Flags, workload: Workload, seed: u64) -> SimConfig {
    let mut config = SimConfig::of(workload, seed);
    if let Some(secs) = flags.load_secs {
        config.load = Duration::from_secs(secs);
    }
    if let Some(secs) = flags.settle_secs {
        config.settle = Duration::from_secs(secs);
    }
    if let Some(nodes) = flags.nodes {
        config.nodes = nodes;
    }
    if let Some(replicas) = flags.replicas {
        config.replicas = replicas;
    }
    if let Some(rate) = flags.rate {
        config.rate_per_sec = rate;
    }
    config.check_every_step = !flags.sparse_checks;
    config
}

fn print(flags: &Flags, report: &Report) -> Result<()> {
    if flags.json {
        println!(
            "{}",
            serde_json::to_string(report).context("encode the report")?
        );
    } else {
        println!("{report}");
    }
    Ok(())
}

fn main() -> ExitCode {
    let flags = Flags::parse();
    let result = (|| -> Result<bool> {
        let mut passed = true;
        for workload in workloads(&flags)? {
            for seed in seeds(&flags)? {
                let mut sim = Simulation::new(config(&flags, workload, seed))
                    .with_context(|| format!("set up {workload} with seed {seed}"))?;
                if flags.trace {
                    sim = sim.traced(|at, line| eprintln!("{at:>9} {line}"));
                }
                let report = sim
                    .run()
                    .with_context(|| format!("run {workload} with seed {seed}"))?;
                passed &= report.passed();
                print(&flags, &report)?;
            }
        }
        Ok(passed)
    })();
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(error) => {
            eprintln!("agentrun-sim: {error:#}");
            ExitCode::from(2)
        }
    }
}
