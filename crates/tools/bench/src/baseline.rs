//! `agentrun-bench-baseline`: compares a levels report with a stored baseline file, or records
//! an exclusive run into one.
//!
//! `agentrun-bench-baseline compare --report R --baseline B` exits 0 within the tolerance and 1
//! past it; `agentrun-bench-baseline record --report R --baseline B` files R in B, making B where
//! it does not exist. 2: the arguments were refused; 3: a file did not read or write.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use agentrun_allocator as _;
use agentrun_bench::levels::baseline::{self, Baseline};
use agentrun_bench::levels::error::{EXIT_FAILED, EXIT_PASSED, EXIT_REGRESSED, EXIT_USAGE};
use agentrun_bench::levels::report::LevelReport;
use clap::{Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(
    name = "agentrun-bench-baseline",
    about = "Compares a levels report with a baseline"
)]
struct Args {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Compares a report with a baseline.
    Compare {
        #[arg(long)]
        report: PathBuf,
        #[arg(long)]
        baseline: PathBuf,
    },
    /// Files an exclusive run's report in a baseline.
    Record {
        #[arg(long)]
        report: PathBuf,
        #[arg(long)]
        baseline: PathBuf,
    },
}

fn read_report(path: &Path) -> Result<LevelReport, String> {
    let text =
        std::fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    serde_json::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))
}

fn read_baseline(path: &Path) -> Result<Baseline, String> {
    let text =
        std::fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    baseline::parse(&text).map_err(|error| format!("{}: {error}", path.display()))
}

fn main() -> ExitCode {
    let args = match Args::try_parse() {
        Ok(args) => args,
        Err(error) => {
            let _ = error.print();
            return ExitCode::from(if error.use_stderr() {
                EXIT_USAGE
            } else {
                EXIT_PASSED
            });
        }
    };
    match args.command {
        Command::Compare {
            report,
            baseline: path,
        } => {
            let (report, stored) = match (read_report(&report), read_baseline(&path)) {
                (Ok(report), Ok(stored)) => (report, stored),
                (Err(error), _) | (_, Err(error)) => {
                    eprintln!("agentrun-bench-baseline: {error}");
                    return ExitCode::from(EXIT_FAILED);
                }
            };
            let comparison = baseline::compare(&report, &stored);
            for line in &comparison.checked {
                println!("{line}");
            }
            for line in &comparison.regressions {
                println!("REGRESSED: {line}");
            }
            ExitCode::from(if comparison.passed() {
                EXIT_PASSED
            } else {
                EXIT_REGRESSED
            })
        }
        Command::Record {
            report,
            baseline: path,
        } => {
            let report = match read_report(&report) {
                Ok(report) => report,
                Err(error) => {
                    eprintln!("agentrun-bench-baseline: {error}");
                    return ExitCode::from(EXIT_FAILED);
                }
            };
            let mut stored = if path.exists() {
                match read_baseline(&path) {
                    Ok(stored) => stored,
                    Err(error) => {
                        eprintln!("agentrun-bench-baseline: {error}");
                        return ExitCode::from(EXIT_FAILED);
                    }
                }
            } else {
                Baseline::default()
            };
            if let Err(error) = baseline::record(&report, &mut stored) {
                eprintln!("agentrun-bench-baseline: {error}");
                return ExitCode::from(EXIT_USAGE);
            }
            match serde_json::to_string_pretty(&stored)
                .map_err(|error| error.to_string())
                .and_then(|json| {
                    std::fs::write(&path, json + "\n").map_err(|error| error.to_string())
                }) {
                Ok(()) => ExitCode::from(EXIT_PASSED),
                Err(error) => {
                    eprintln!("agentrun-bench-baseline: {}: {error}", path.display());
                    ExitCode::from(EXIT_FAILED)
                }
            }
        }
    }
}
