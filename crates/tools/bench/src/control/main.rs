//! `agentrun-bench-control`: what the control plane's own parts cost, without a node, a guest or a
//! cell. It writes its report as JSON (to `--output`, else standard output) and in a few lines to
//! standard error.
//!
//! - `store-calls`: the API server's calls of the production store over loopback, on SQLite or on
//!   PostgreSQL.
//! - `store-load`: the store's logic in this process, over a store that holds a cell's rows.
//! - `registrations`: a cell's nodes that all register at once while its API servers follow them.
//! - `version-reports`: the nodes' reports of their disk versions, and what they cost the commits
//!   beside them.
//! - `view`: a replica's view of where every sandbox runs, by how many it holds.
//! - `stock`: patterns of takes against the warm stock's rule and one that follows the arrival rate.
//! - `metrics`: an increment of a metric, by threads.
//!
//! `--check` runs a small load and judges what was answered, never how long it took: a test runs
//! it, so that the bench measures what works.
//!
//! Exit codes: 0 the run is sound; 1 a call answered what it should not; 2 the flags were refused;
//! 3 the run failed.

#![forbid(unsafe_code)]

mod database;
mod error;
mod life;
mod load;
mod metrics;
mod registrations;
mod reports;
mod stock;
mod store_calls;
mod view;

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
    /// The control store's logic in this process, over a store that holds a cell's rows already.
    StoreLoad(load::Args),
    /// The registry after a power cut: every node registers at once, again and again, and the API
    /// servers follow in pages.
    Registrations(registrations::Args),
    /// The nodes' reports of their disk versions, and what they cost the commits beside them.
    VersionReports(reports::Args),
    /// A replica's view of where every sandbox runs: its bytes and its times for one of them.
    View(view::Args),
    /// Patterns of takes against two rules that refill warm stock: misses and idle stock.
    Stock(stock::Args),
    /// An increment of a metric, by threads.
    Metrics(metrics::Args),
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
    let open = |bench: &str| Head::open(bench, cli.exclusive_host);
    match &cli.command {
        Command::StoreCalls(args) => {
            let head = open("control store-calls");
            let report = store_calls::run(args)?;
            finish(cli, head, report, store_calls::Report::text, |r| &r.unsound)
        }
        Command::StoreLoad(args) => {
            let head = open("control store-load");
            let report = load::run(args)?;
            finish(cli, head, report, load::Report::text, |r| &r.unsound)
        }
        Command::Registrations(args) => {
            let head = open("control registrations");
            let report = registrations::run(args)?;
            finish(cli, head, report, registrations::Report::text, |r| {
                &r.unsound
            })
        }
        Command::VersionReports(args) => {
            let head = open("control version-reports");
            let report = reports::run(args)?;
            finish(cli, head, report, reports::Report::text, |r| &r.unsound)
        }
        Command::View(args) if args.cell => {
            let cell = view::cell(args)?;
            println!(
                "{}",
                serde_json::to_string(&cell).context(JsonSnafu {
                    what: "encoding a cell",
                })?
            );
            Ok(true)
        }
        Command::View(args) => {
            let head = open("control view");
            let report = view::run(args)?;
            finish(cli, head, report, view::Report::text, |r| &r.unsound)
        }
        Command::Stock(args) => {
            let head = open("control stock");
            let report = stock::run(args)?;
            finish(cli, head, report, stock::Report::text, |r| &r.unsound)
        }
        Command::Metrics(args) => {
            let head = open("control metrics");
            let report = metrics::run(args)?;
            finish(cli, head, report, metrics::Report::text, |r| &r.unsound)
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
