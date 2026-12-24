//! `agentrun-bench-control`: what the control plane's own parts cost, without a node, a guest or a
//! cell. `store-calls` sends the calls of the API server to the production store over loopback, on
//! SQLite or on PostgreSQL. It writes its report as JSON (to `--output`, else standard output) and
//! in a few lines to standard error.
//!
//! `--check` runs a small load and judges what the calls answered, never how long they took: a
//! test runs it, so that the bench measures a call that works.
//!
//! Exit codes: 0 the run is sound; 1 a call answered what it should not; 2 the flags were refused;
//! 3 the run failed.

#![forbid(unsafe_code)]

mod database;
mod error;
mod life;
mod store_calls;

use std::path::PathBuf;
use std::process::ExitCode;

use agentrun_allocator as _;
use agentrun_bench::head::{Figures, Head};
use clap::{Parser, Subcommand};
use serde::Serialize;
use snafu::ResultExt;

use crate::error::{Error, IoSnafu, JsonSnafu, Result};

/// What the control plane's parts cost.
#[derive(Debug, Parser)]
#[command(name = "agentrun-bench-control", version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
    /// Writes the report to this file instead of standard output.
    #[arg(long, global = true, value_name = "FILE")]
    output: Option<PathBuf>,
    /// The operator attests that this host runs nothing else for the run.
    #[arg(long, global = true)]
    exclusive_host: bool,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// The control store's calls over loopback: a sandbox's archive, resume, confirm and end, and
    /// the reads of its anchor.
    StoreCalls(store_calls::Args),
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(&cli) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(error) => {
            eprintln!("agentrun-bench-control: {error}");
            let refused = matches!(error, Error::Flags { .. });
            ExitCode::from(if refused { 2 } else { 3 })
        }
    }
}

/// Runs the bench; whether it is sound.
fn run(cli: &Cli) -> Result<bool> {
    match &cli.command {
        Command::StoreCalls(args) => {
            let head = Head::open("control store-calls", cli.exclusive_host);
            let report = store_calls::run(args)?;
            finish(cli, head, report, store_calls::Report::text, |report| {
                &report.unsound
            })
        }
    }
}

/// Writes a report, and says what is unsound in it.
fn finish<T: Figures + Serialize>(
    cli: &Cli,
    head: Head,
    result: T,
    text: impl Fn(&T) -> String,
    unsound: impl Fn(&T) -> &Vec<String>,
) -> Result<bool> {
    eprintln!("{}", text(&result));
    for what in unsound(&result) {
        eprintln!("agentrun-bench-control: {what}");
    }
    let sound = unsound(&result).is_empty();
    let mut json = serde_json::to_vec_pretty(&head.report(result)).context(JsonSnafu {
        what: "encoding the report",
    })?;
    json.push(b'\n');
    match &cli.output {
        Some(path) => std::fs::write(path, json),
        None => std::io::Write::write_all(&mut std::io::stdout(), &json),
    }
    .context(IoSnafu {
        what: "writing the report",
    })?;
    Ok(sound)
}
