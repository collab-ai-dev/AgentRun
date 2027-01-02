//! `agentrun-bench-guest-paths`: what the paths into a guest cost, one path at a time.
//!
//! - `commands`: the time of one short command over a connection that is there already and over a
//!   new one, the latter split into its ticket, its connection and the command; and what a user, a
//!   confinement, a terminal or a hold on all that the command starts adds.
//! - `transfer`: MiB/s each way, and the processor time of the node and of the VMM for each GiB,
//!   through the agent's files, through a stream to a guest's port and, where the host names an
//!   address that the guest may dial, through the guest's network card.
//!
//! The node runs already. Each run has one guest: `--sandbox`, else one booted for it. The kinds of a
//! round follow each other, so a change of the host's load meets each alike. One that the node or
//! the guest refuses is named with its reason and has no figure.
//!
//! Exit codes: 0 every kind was measured; 1 one was refused, and the report says why; 2 the flags
//! were refused; 3 the run failed.

#![forbid(unsafe_code)]

mod commands;
mod node;
mod transfer;

use std::path::PathBuf;
use std::process::ExitCode;

use agentrun_allocator as _;
use agentrun_bench::head::{Figures, Head};
use agentrun_bench::levels::error::{EXIT_FAILED, EXIT_USAGE, LevelsError, ReportSnafu, Result};
use clap::{Parser, Subcommand};
use serde::Serialize;

/// What the paths into a guest cost.
#[derive(Debug, Parser)]
#[command(name = "agentrun-bench-guest-paths", version)]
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
    /// One short command, by the connection that carries it and by what it asks for.
    Commands(commands::Args),
    /// Bulk bytes each way, by path.
    Transfer(transfer::Args),
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build();
    let ran = match runtime {
        Ok(runtime) => runtime.block_on(run(&cli)),
        Err(error) => {
            eprintln!("agentrun-bench-guest-paths: the runtime: {error}");
            return ExitCode::from(EXIT_FAILED);
        }
    };
    match ran {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(error) => {
            eprintln!("agentrun-bench-guest-paths: {error}");
            let usage = matches!(error, LevelsError::Usage { .. });
            ExitCode::from(if usage { EXIT_USAGE } else { EXIT_FAILED })
        }
    }
}

/// Runs the bench; whether every kind was measured.
async fn run(cli: &Cli) -> Result<bool> {
    let node = node::Guests::new(&cli.node)?;
    let open = |part: &str| Head::open(format!("guest-paths {part}"), cli.exclusive_host);
    match &cli.command {
        Command::Commands(args) => {
            args.check()?;
            let head = open("commands");
            let report = node
                .with_guest(async |id| commands::run(&node, id, args).await)
                .await?;
            finish(cli, head, &report.text(), &report.refused, &report)
        }
        Command::Transfer(args) => {
            args.check()?;
            let head = open("transfer");
            let report = node
                .with_guest(async |id| transfer::run(&node, id, args).await)
                .await?;
            finish(cli, head, &report.text(), &report.refused, &report)
        }
    }
}

/// A kind that was not measured.
#[derive(Clone, Debug, Serialize)]
struct Refused {
    kind: &'static str,
    reason: String,
}

/// Writes a report, and says what was refused.
fn finish<T: Figures + Serialize>(
    cli: &Cli,
    head: Head,
    text: &str,
    refused: &[Refused],
    result: T,
) -> Result<bool> {
    eprintln!("{text}");
    for Refused { kind, reason } in refused {
        eprintln!("agentrun-bench-guest-paths: {kind} was refused: {reason}");
    }
    let failed = |reason: String| ReportSnafu { reason }.build();
    let mut json = serde_json::to_vec_pretty(&head.report(result))
        .map_err(|error| failed(error.to_string()))?;
    json.push(b'\n');
    match &cli.output {
        Some(path) => std::fs::write(path, json),
        None => std::io::Write::write_all(&mut std::io::stdout(), &json),
    }
    .map_err(|error| failed(error.to_string()))?;
    Ok(refused.is_empty())
}
