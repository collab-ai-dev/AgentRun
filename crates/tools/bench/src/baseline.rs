//! `agentrun-bench-baseline`: judges a levels report by a baseline, or builds a baseline from
//! exclusive reports.
//!
//! `agentrun-bench-baseline compare --report R --baseline B` (B a file or a directory of them)
//! exits 0 within the bands and 1 when a metric is slower or missing;
//! `agentrun-bench-baseline record --report R1 ... --report R10 --baseline B` builds the baseline
//! of at least ten exclusive reports of one level, host key and commit, and files it in B,
//! making B where it does not exist. 2: the arguments or the reports were refused; 3: a file did
//! not read or write.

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
    about = "Judges a levels report by a baseline, or builds one"
)]
struct Args {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Judges a report by a baseline file or a directory of them.
    Compare {
        #[arg(long)]
        report: PathBuf,
        #[arg(long)]
        baseline: PathBuf,
    },
    /// Builds the baseline of at least ten exclusive reports and files it in a baseline file.
    Record {
        #[arg(long, required = true)]
        report: Vec<PathBuf>,
        #[arg(long)]
        baseline: PathBuf,
    },
}

fn read_report(path: &Path) -> Result<LevelReport, String> {
    let text =
        std::fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    serde_json::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))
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
            let (report, stored) = match (read_report(&report), baseline::load(&path)) {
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
            let mut reports = Vec::with_capacity(report.len());
            for file in &report {
                match read_report(file) {
                    Ok(report) => reports.push(report),
                    Err(error) => {
                        eprintln!("agentrun-bench-baseline: {error}");
                        return ExitCode::from(EXIT_FAILED);
                    }
                }
            }
            if path.is_dir() {
                eprintln!(
                    "agentrun-bench-baseline: {}: record files a baseline in one file of the directory",
                    path.display()
                );
                return ExitCode::from(EXIT_USAGE);
            }
            let mut stored = if path.exists() {
                match baseline::load(&path) {
                    Ok(stored) => stored,
                    Err(error) => {
                        eprintln!("agentrun-bench-baseline: {error}");
                        return ExitCode::from(EXIT_FAILED);
                    }
                }
            } else {
                Baseline::default()
            };
            if let Err(error) = baseline::record(&reports, &mut stored) {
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
