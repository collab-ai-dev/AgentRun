//! `agentrun-sim`: runs a workload of the simulator with a seed and prints its report.
//!
//! ```text
//! agentrun-sim --workload scheduling --seed 7 --load-secs 600 --nodes 64 --replicas 5
//! agentrun-sim --workload all --seeds 1..20 --json
//! agentrun-sim --workload mobility-workload --seed 7 --sandboxes 64
//! agentrun-sim --workload restore-workload --seeds 0..1000 --only-failures
//! agentrun-sim --workload cell-workload --seeds 0..50 --rounds 24
//! agentrun-sim --workload archived-resume,fork-across-nodes --seed 3
//! agentrun-sim --workload churn-workload --seed 7 --reduce /tmp/reduced
//! agentrun-sim --run /tmp/reduced/churn-workload-7.json --trace
//! agentrun-sim --workload quota-dst --seeds 0..20 --redis-url redis://127.0.0.1:6379
//! agentrun-sim --workload store-workload --store-url 'host=127.0.0.1 user=me dbname=test'
//! ```
//!
//! The run is deterministic: the same flags print the same digest, and so do they with a store of
//! `--store-url` and a Redis of `--redis-url`. The exit status is 0 when
//! every invariant held, 1 when one broke, 2 when a run could not be set up.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use agentrun_allocator as _;
use agentrun_cp_sim::cell::{CELL_ROUNDS, CELL_SCENARIOS, CELL_WORKLOAD};
use agentrun_cp_sim::mobility::{MOBILITY_SANDBOXES, MOBILITY_WORKLOAD};
use agentrun_cp_sim::reduce::{first_violation, reduce, trace};
use agentrun_cp_sim::restore::{RESTORE_SANDBOXES, RESTORE_WORKLOAD};
use agentrun_cp_sim::workload::{Reports, Servers, ServiceTime};
use agentrun_cp_sim::{SimConfig, Simulation, Workload};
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
    /// scheduling, warm-workload, mobility-workload, restore-workload, cell-workload (every cell
    /// scenario), one cell scenario (archived-resume, fork-across-nodes, snapshot-rollback, template-distribution,
    /// warm-frozen, copies-present, create-miss-sync, policy-update, template-publication), or
    /// all.
    #[arg(long, default_value = "all")]
    workload: String,
    /// Sandboxes the mobility workload lives (32 where none is named), and the restore workload
    /// (4).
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
    /// Prints the reports of runs that broke an invariant only, and how many seeds ran: for a
    /// search over many seeds.
    #[arg(long)]
    only_failures: bool,
    /// Prints each report as JSON.
    #[arg(long)]
    json: bool,
    /// Reads the whole run from a file that `--reduce` wrote, in the place of every flag that
    /// describes one.
    #[arg(long, conflicts_with_all = [
        "workload", "sandboxes", "rounds", "seed", "seeds", "load_secs", "settle_secs", "nodes",
        "replicas", "rate", "reports_at_beat", "service_us",
    ])]
    run: Option<PathBuf>,
    /// Makes a run that breaks an invariant small: drops nodes, tenants, creates and faults as
    /// long as the same invariant still breaks under one of twenty seeds. Writes the run and the
    /// lines of its trace that name the violation's sandbox, node and tenant into this directory.
    #[arg(long)]
    reduce: Option<PathBuf>,
    /// Keeps the control store in this PostgreSQL database (a connection string over loopback or
    /// another trusted path) instead of in SQLite, in a schema that each run makes and drops.
    #[arg(long, env = "AGENTRUN_SIM_STORE_URL", hide_env_values = true)]
    store_url: Option<String>,
    /// Asks this Redis too for everything a run asks of its quota counters and deadlines: one that
    /// answers otherwise than the memory backend breaks an invariant. Each run writes under a
    /// prefix of its own and deletes that; nothing else in the database is touched.
    #[arg(long, env = "AGENTRUN_SIM_REDIS_URL", hide_env_values = true)]
    redis_url: Option<String>,
    /// Prints every event, call, effect and answer of the run, in order, to standard error.
    #[arg(long)]
    trace: bool,
}

fn servers(flags: &Flags) -> Servers {
    Servers {
        store_url: flags.store_url.clone(),
        redis_url: flags.redis_url.clone(),
    }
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
    Restore,
    Cell(&'static str),
}

fn workloads(flags: &Flags) -> Result<Vec<Choice>> {
    if flags.run.is_some() {
        // The file names its own.
        return Ok(vec![Choice::Simulated(Workload::Node)]);
    }
    if flags.workload == "all" {
        let mut all: Vec<Choice> = Workload::ALL.into_iter().map(Choice::Simulated).collect();
        all.push(Choice::Mobility);
        all.push(Choice::Restore);
        all.extend(CELL_SCENARIOS.into_iter().map(Choice::Cell));
        return Ok(all);
    }
    let mut chosen = Vec::new();
    for name in flags.workload.split(',').map(str::trim) {
        match name {
            MOBILITY_WORKLOAD => chosen.push(Choice::Mobility),
            RESTORE_WORKLOAD => chosen.push(Choice::Restore),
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

/// Prints `report`, unless it passed and only failures are asked for: whether it passed.
fn tell<R: std::fmt::Display + serde::Serialize>(
    flags: &Flags,
    report: &R,
    passed: bool,
) -> Result<bool> {
    if passed && flags.only_failures {
        return Ok(passed);
    }
    if flags.json {
        let report = serde_json::to_string(report).context("encode the report")?;
        println!("{report}");
    } else {
        println!("{}", report.to_string().trim_end());
    }
    Ok(passed)
}

/// Runs the workload `choice` names under `seed` and prints its report: whether it passed.
fn run_one(flags: &Flags, choice: Choice, seed: u64) -> Result<bool> {
    match choice {
        Choice::Simulated(workload) => {
            let config = config(flags, workload, seed)?;
            if let Some(directory) = &flags.reduce {
                return reduce_to(directory, &config);
            }
            let mut sim = Simulation::new(config)
                .with_context(|| format!("set up {workload} with seed {seed}"))?;
            if flags.trace {
                sim = sim.traced(|at, line| eprintln!("{at:>9} {line}"));
            }
            let report = sim
                .run()
                .with_context(|| format!("run {workload} with seed {seed}"))?;
            tell(flags, &report, report.passed())
        }
        _ if flags.reduce.is_some() => {
            bail!("--reduce takes a simulated workload; the others are small already")
        }
        Choice::Mobility => {
            let sandboxes = flags.sandboxes.unwrap_or(MOBILITY_SANDBOXES);
            let report = agentrun_cp_sim::mobility::run(seed, sandboxes, &servers(flags))
                .with_context(|| format!("run {MOBILITY_WORKLOAD} with seed {seed}"))?;
            tell(flags, &report, report.passed())
        }
        Choice::Restore => {
            let sandboxes = flags.sandboxes.unwrap_or(RESTORE_SANDBOXES);
            let report = agentrun_cp_sim::restore::run(seed, sandboxes, &servers(flags))
                .with_context(|| format!("run {RESTORE_WORKLOAD} with seed {seed}"))?;
            tell(flags, &report, report.passed())
        }
        Choice::Cell(scenario) => {
            let rounds = flags.rounds.unwrap_or(CELL_ROUNDS);
            let report = agentrun_cp_sim::cell::run(scenario, seed, rounds, &servers(flags))
                .with_context(|| format!("run {scenario} with seed {seed}"))?;
            tell(flags, &report, report.passed())
        }
    }
}

/// Reduces `config` into `directory` and says what is left of it: whether it broke nothing.
fn reduce_to(directory: &Path, config: &SimConfig) -> Result<bool> {
    let name = format!("{}-{}", config.workload, config.seed);
    let Some(reduced) =
        reduce(config, first_violation).with_context(|| format!("reduce {name}"))?
    else {
        println!("{name} breaks no invariant");
        return Ok(true);
    };
    let trace = trace(&reduced).with_context(|| format!("trace what is left of {name}"))?;
    std::fs::create_dir_all(directory).context("make the directory of --reduce")?;
    let (run, lines) = (
        directory.join(format!("{name}.json")),
        directory.join(format!("{name}.trace")),
    );
    let text = serde_json::to_string_pretty(&reduced.config).context("encode the run")?;
    std::fs::write(&run, text + "\n").context("write the run")?;
    std::fs::write(&lines, trace.join("\n") + "\n").context("write its trace")?;
    println!("{name}: {}", size(config));
    println!(
        "  left: {}, after {} runs",
        size(&reduced.config),
        reduced.runs
    );
    println!(
        "  {} after {} ms: {}",
        reduced.found.kind.name(),
        reduced.found.after.as_millis(),
        reduced.found.detail
    );
    println!("  {} trace lines in {}", trace.len(), lines.display());
    println!("  agentrun-sim --run {} --trace", run.display());
    Ok(false)
}

fn size(run: &SimConfig) -> String {
    format!(
        "seed {}, {} nodes, {} replicas, {} admin workers, {} tenants, {} creates a second for {} ms, {} named faults",
        run.seed,
        run.nodes,
        run.replicas,
        run.admins,
        run.tenants.len(),
        run.rate_per_sec,
        run.load.as_millis(),
        run.scripted.len()
    )
}

fn config(flags: &Flags, workload: Workload, seed: u64) -> Result<SimConfig> {
    if let Some(file) = &flags.run {
        let text = std::fs::read_to_string(file).context("read --run")?;
        let mut run: SimConfig = serde_json::from_str(&text).context("--run is no run file")?;
        run.servers = servers(flags);
        return Ok(run);
    }
    let mut config = SimConfig::of(workload, seed);
    config.servers = servers(flags);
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

fn main() -> ExitCode {
    let flags = Flags::parse();
    let result = (|| -> Result<bool> {
        let seeds = seeds(&flags)?;
        let (mut runs, mut failed) = (0u64, 0u64);
        for choice in workloads(&flags)? {
            for seed in &seeds {
                runs += 1;
                failed += u64::from(!run_one(&flags, choice, *seed)?);
            }
        }
        if flags.only_failures && !flags.json {
            println!("{runs} runs, {failed} broke an invariant");
        }
        Ok(failed == 0)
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
