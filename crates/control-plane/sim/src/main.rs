//! `agentrun-sim`: runs a workload of the simulator with a seed and prints its report.
//!
//! ```text
//! agentrun-sim --workload scheduling --seed 7 --load-secs 600 --nodes 64 --replicas 5
//! agentrun-sim --workload all --seeds 1..20 --json
//! agentrun-sim --workload mobility-workload --seed 7 --sandboxes 64
//! agentrun-sim --workload cell-workload --seeds 0..50 --rounds 24
//! agentrun-sim --workload archived-resume,fork-across-nodes --seed 3
//! ```
//!
//! The run is deterministic: the same flags print the same digest. The exit status is 0 when
//! every invariant held, 1 when one broke, 2 when a run could not be set up.

#![forbid(unsafe_code)]

use std::process::ExitCode;
use std::time::Duration;

use agentrun_allocator as _;
use agentrun_cp_sim::cell::{CELL_ROUNDS, CELL_SCENARIOS, CELL_WORKLOAD};
use agentrun_cp_sim::mobility::{MOBILITY_SANDBOXES, MOBILITY_WORKLOAD};
use agentrun_cp_sim::workload::{Reports, ServiceTime};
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
    /// The workload: deadline-workload, node-workload, churn-workload, quota-dst, store-workload,
    /// scheduling, warm-workload, mobility-workload, cell-workload (every cell scenario), one cell scenario
    /// (archived-resume, fork-across-nodes, snapshot-rollback, template-distribution,
    /// warm-frozen, copies-present, create-miss-sync, policy-update, template-publication), or
    /// all.
    #[arg(long, default_value = "all")]
    workload: String,
    /// Sandboxes the mobility workload lives (32 where none is named).
    #[arg(long)]
    sandboxes: Option<usize>,
    /// Rounds each cell scenario takes (16 where none is named).
    #[arg(long)]
    rounds: Option<usize>,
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
    /// Nodes state their state at their beat only, not at every change.
    #[arg(long)]
    reports_at_beat: bool,
    /// How long a replica's engine takes, in microseconds: a turn, each answer, each create sent
    /// and each node state, as `turn,answer,create,report` (nothing where none is named).
    #[arg(long)]
    service_us: Option<String>,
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

/// One workload the command line names: a simulation, or the mobility workload over the
/// production store's transactions.
#[derive(Clone, Copy, Debug)]
enum Choice {
    Simulated(Workload),
    Mobility,
    Cell(&'static str),
}

fn workloads(flags: &Flags) -> Result<Vec<Choice>> {
    if flags.workload == "all" {
        let mut all: Vec<Choice> = Workload::ALL.into_iter().map(Choice::Simulated).collect();
        all.push(Choice::Mobility);
        all.extend(CELL_SCENARIOS.into_iter().map(Choice::Cell));
        return Ok(all);
    }
    let mut chosen = Vec::new();
    for name in flags.workload.split(',').map(str::trim) {
        match name {
            MOBILITY_WORKLOAD => chosen.push(Choice::Mobility),
            CELL_WORKLOAD => chosen.extend(CELL_SCENARIOS.into_iter().map(Choice::Cell)),
            name => match CELL_SCENARIOS
                .into_iter()
                .find(|scenario| *scenario == name)
            {
                Some(scenario) => chosen.push(Choice::Cell(scenario)),
                None => chosen.push(Choice::Simulated(name.parse::<Workload>()?)),
            },
        }
    }
    Ok(chosen)
}

/// Runs the mobility workload under `seed` and prints its report: whether it passed.
fn run_mobility(flags: &Flags, seed: u64) -> Result<bool> {
    let sandboxes = flags.sandboxes.unwrap_or(MOBILITY_SANDBOXES);
    let report = agentrun_cp_sim::mobility::run(seed, sandboxes)
        .with_context(|| format!("run {MOBILITY_WORKLOAD} with seed {seed}"))?;
    if flags.json {
        println!(
            "{}",
            serde_json::to_string(&report).context("encode the report")?
        );
    } else {
        print!("{report}");
    }
    Ok(report.passed())
}

/// Runs the cell scenario `scenario` under `seed` and prints its report: whether it passed.
fn run_cell(flags: &Flags, scenario: &str, seed: u64) -> Result<bool> {
    let rounds = flags.rounds.unwrap_or(CELL_ROUNDS);
    let report = agentrun_cp_sim::cell::run(scenario, seed, rounds)
        .with_context(|| format!("run {scenario} with seed {seed}"))?;
    if flags.json {
        println!(
            "{}",
            serde_json::to_string(&report).context("encode the report")?
        );
    } else {
        print!("{report}");
    }
    Ok(report.passed())
}

fn config(flags: &Flags, workload: Workload, seed: u64) -> Result<SimConfig> {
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
    if flags.reports_at_beat {
        config.reports = Reports::AtBeat;
    }
    if let Some(text) = &flags.service_us {
        config.service = service(text)?;
    }
    config.check_every_step = !flags.sparse_checks;
    Ok(config)
}

fn service(text: &str) -> Result<ServiceTime> {
    let parts = text
        .split(',')
        .map(|part| part.trim().parse::<u64>())
        .collect::<std::result::Result<Vec<u64>, _>>()
        .context("--service-us")?;
    let [turn_us, answer_us, create_us, report_us] = parts[..] else {
        bail!("--service-us is turn,answer,create,report");
    };
    Ok(ServiceTime {
        turn_us,
        answer_us,
        create_us,
        report_us,
    })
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
        for choice in workloads(&flags)? {
            let workload = match choice {
                Choice::Simulated(workload) => workload,
                Choice::Mobility => {
                    for seed in seeds(&flags)? {
                        passed &= run_mobility(&flags, seed)?;
                    }
                    continue;
                }
                Choice::Cell(scenario) => {
                    for seed in seeds(&flags)? {
                        passed &= run_cell(&flags, scenario, seed)?;
                    }
                    continue;
                }
            };
            for seed in seeds(&flags)? {
                let mut sim = Simulation::new(config(&flags, workload, seed)?)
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
