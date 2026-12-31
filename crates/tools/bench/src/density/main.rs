//! `agentrun-bench-density`: a node full of sandboxes that work, rest, end and are replaced.
//!
//! - `run` makes the sandboxes at once on a node that is up, and reports what each costs at the end
//!   of every window: its memory by part, its processor time, and the times of its commands.
//! - `compare` says how much slower the commands of a full host are than those of a nearly empty
//!   one, with an interval.
//! - `parts` makes one table of the reports of several runs, for nodes of different settings.
//!
//! Exit codes: 0 passed; 1 a check of the run failed, or the commands are slower than the limit; 2
//! the flags or the files were refused; 3 the comparison could not decide.

#![forbid(unsafe_code)]

use std::process::ExitCode;

use agentrun_allocator as _;
use agentrun_bench::density::args::{Command, DensityArgs, RunArgs};
use agentrun_bench::density::compare::{CompareArgs, compare};
use agentrun_bench::density::error::{EXIT_CHECK_FAILED, EXIT_PASSED, EXIT_USAGE, Result};
use agentrun_bench::density::parts::{PartsArgs, parts};
use agentrun_bench::density::run;
use clap::Parser as _;

fn main() -> ExitCode {
    let done = match DensityArgs::parse().command {
        Command::Run(args) => load(&args),
        Command::Compare(args) => changes(&args),
        Command::Parts(args) => table(&args),
    };
    match done {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            eprintln!("agentrun-bench-density: {error}\n{error:?}");
            ExitCode::from(EXIT_USAGE)
        }
    }
}

fn load(args: &RunArgs) -> Result<u8> {
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("agentrun-bench-density: the runtime: {error}");
            return Ok(EXIT_CHECK_FAILED);
        }
    };
    let outcome = runtime.block_on(run::run(args))?;
    eprintln!("{}", run::summary(&outcome.report));
    for fault in &outcome.faults {
        eprintln!("FAILED: {fault}");
    }
    run::write(&outcome.report, args.output.as_deref())?;
    Ok(if outcome.faults.is_empty() {
        EXIT_PASSED
    } else {
        EXIT_CHECK_FAILED
    })
}

fn table(args: &PartsArgs) -> Result<u8> {
    print!("{}", parts(args)?);
    Ok(EXIT_PASSED)
}

fn changes(args: &CompareArgs) -> Result<u8> {
    let comparison = compare(args)?;
    eprint!("{}", comparison.text());
    let report = serde_json::to_value(&comparison).unwrap_or_default();
    run::write(&report, args.output.as_deref())?;
    Ok(comparison.exit_code())
}
