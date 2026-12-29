//! `agentrun-bench-disk-versions`: what the disk versions of a node cost, judged from inside the
//! guest and not by the calls alone.
//!
//! - `io`: a guest loads its disk while versions of it are taken: the rate against the same guest
//!   without versions in the same round, the percentiles, and the longest request of a round, which
//!   is the one number that shows a guest held still.
//! - `start`: the creates of a sandbox by where its disk begins, and how long the first and each
//!   later version takes to be durable.
//!
//! The node runs already. The guest's part is `agentrun-bench-guest`, which the bench uploads:
//! build it for the guest (a static binary). Every sample has a sandbox of its own, and the report
//! holds each whole, so that another verdict can be computed from it.
//!
//! Exit codes: 0 the run is sound; 1 it is not, and the report says why; 2 the flags were refused;
//! 3 the run failed.

#![forbid(unsafe_code)]

mod guest;
mod io;
mod node;
mod start;

use std::path::PathBuf;
use std::process::ExitCode;

use agentrun_allocator as _;
use agentrun_bench::head::{Figures, Head};
use agentrun_bench::levels::error::{EXIT_FAILED, EXIT_USAGE, LevelsError, ReportSnafu, Result};
use clap::{Parser, Subcommand};
use serde::Serialize;

/// What the disk versions of a node cost.
#[derive(Debug, Parser)]
#[command(name = "agentrun-bench-disk-versions", version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
    #[command(flatten)]
    node: node::NodeArgs,
    /// Writes the report to this file instead of standard output.
    #[arg(long, global = true, value_name = "FILE")]
    output: Option<PathBuf>,
    /// The operator attests that this host runs nothing else for the run.
    #[arg(long, global = true)]
    exclusive_host: bool,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// A guest's disk under load while versions of it are taken.
    Io(io::Args),
    /// Creates by where the disk begins, and the time until a version is durable.
    Start(start::Args),
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build();
    let ran = match runtime {
        Ok(runtime) => runtime.block_on(run(&cli)),
        Err(error) => {
            eprintln!("agentrun-bench-disk-versions: the runtime: {error}");
            return ExitCode::from(EXIT_FAILED);
        }
    };
    match ran {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(error) => {
            eprintln!("agentrun-bench-disk-versions: {error}");
            let usage = matches!(error, LevelsError::Usage { .. });
            ExitCode::from(if usage { EXIT_USAGE } else { EXIT_FAILED })
        }
    }
}

/// Runs the bench; whether it is sound.
async fn run(cli: &Cli) -> Result<bool> {
    let bench = node::Bench::new(&cli.node)?;
    let open = |part: &str| Head::open(format!("disk-versions {part}"), cli.exclusive_host);
    match &cli.command {
        Command::Io(args) => {
            let head = open("io");
            let report = io::run(&bench, args).await?;
            finish(cli, head, &report.text(), report.unsound.clone(), report)
        }
        Command::Start(args) => {
            let head = open("start");
            let report = start::run(&bench, args).await?;
            finish(cli, head, &report.text(), report.unsound.clone(), report)
        }
    }
}

/// Writes a report, and says what is unsound in it.
fn finish<T: Figures + Serialize>(
    cli: &Cli,
    head: Head,
    text: &str,
    unsound: Vec<String>,
    result: T,
) -> Result<bool> {
    eprintln!("{text}");
    for what in &unsound {
        eprintln!("agentrun-bench-disk-versions: {what}");
    }
    let refused = |reason: String| ReportSnafu { reason }.build();
    let mut json = serde_json::to_vec_pretty(&head.report(result))
        .map_err(|error| refused(error.to_string()))?;
    json.push(b'\n');
    match &cli.output {
        Some(path) => std::fs::write(path, json),
        None => std::io::Write::write_all(&mut std::io::stdout(), &json),
    }
    .map_err(|error| refused(error.to_string()))?;
    Ok(unsound.is_empty())
}
