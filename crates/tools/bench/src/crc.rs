//! `agentrun-bench-crc`: runs AgentRun's in-process codec cases and prints one JSON report. It is
//! what `agentrun-bench` was before the levels bench took that name.
//!
//! Each report carries its authority, which the bench decides from the build and the host, never
//! the operator: `not_authoritative` counts only for the run's own flow, `shared` is an upper
//! bound, and `exclusive` is a result. A bench case is a [`case::BenchCase`]; new cases join the
//! list in [`case::all`].

#![forbid(unsafe_code)]

use std::io::Write as _;
use std::process::ExitCode;

use agentrun_allocator as _;
use agentrun_bench::{authority, host, stats};
use clap::Parser as _;

mod case;
mod cli;
mod codecs;
mod error;
mod population;
mod report;
mod run;

fn main() -> ExitCode {
    let args = cli::Args::parse();
    if args.list {
        for case in case::all(&args) {
            println!("{}\t{}", case.id(), case.name());
        }
        return ExitCode::SUCCESS;
    }
    match run::run(&args).and_then(|report| emit(&args, &report).map(|()| report)) {
        Ok(report) => {
            let mut code = ExitCode::SUCCESS;
            if !report.failures.is_empty() {
                eprintln!(
                    "agentrun-bench-crc: {} failure(s); see the report",
                    report.failures.len()
                );
                code = ExitCode::FAILURE;
            }
            if args.require_authoritative && !report.authority.is_authoritative() {
                eprintln!(
                    "agentrun-bench-crc: the run is {} and does not count: {}",
                    report.authority.as_str(),
                    report.authority_reasons.join("; ")
                );
                code = ExitCode::FAILURE;
            }
            code
        }
        Err(error) => {
            eprintln!("agentrun-bench-crc: {error}\n{error:?}");
            ExitCode::FAILURE
        }
    }
}

/// Writes the report to the output file, or to standard output.
fn emit(args: &cli::Args, report: &report::BenchReport) -> Result<(), error::Error> {
    use snafu::ResultExt as _;

    let mut json = serde_json::to_string_pretty(report).context(error::SerializeReportSnafu)?;
    json.push('\n');
    match &args.output {
        Some(path) => std::fs::write(path, json).context(error::WriteReportSnafu { path }),
        None => std::io::stdout()
            .lock()
            .write_all(json.as_bytes())
            .context(error::WriteStdoutSnafu),
    }
}
