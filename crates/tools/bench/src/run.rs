//! A run: the host at the start, every selected case, the host at the end, the authority.

use std::time::Instant;

use sha2::{Digest, Sha256};
use snafu::OptionExt;

use crate::authority::{Authority, Conditions, decide};
use crate::case::{self, BenchCase, CaseOutcome};
use crate::cli::Args;
use crate::error::{Error, UnknownCaseSnafu};
use crate::host::{self, Host, Pressure};
use crate::population::Population;
use crate::report::{
    BenchReport, Build, CaseResult, Configuration, OtherRuns, PressureReport, REPORT_VERSION,
};

/// Runs the selected cases and builds the report.
pub(crate) fn run(args: &Args) -> Result<BenchReport, Error> {
    let cases = select(args)?;
    let population = Population {
        samples: args.samples,
        warmup: args.warmup,
    };

    let started_at = jiff::Timestamp::now();
    let clock = Instant::now();
    let pressure_start = Pressure::read();
    let others_start = host::other_runs();

    let mut outcomes = Vec::with_capacity(cases.len());
    for case in &cases {
        let mut outcome = CaseOutcome::default();
        case.run(&population, &mut outcome);
        outcomes.push(outcome);
    }

    let wall = clock.elapsed();
    let pressure_end = Pressure::read();
    let others_end = host::other_runs();
    let ended_at = jiff::Timestamp::now();

    let mut host = Host::read(args.exclusive_host);
    let pressure_readable =
        pressure_start.is_some_and(|p| p.complete()) && pressure_end.is_some_and(|p| p.complete());
    let other_runs = OtherRuns {
        checked: others_start.is_some() && others_end.is_some(),
        start: others_start.unwrap_or_default(),
        end: others_end.unwrap_or_default(),
    };
    let decision = decide(&Conditions {
        debug_build: cfg!(debug_assertions),
        linux: cfg!(target_os = "linux"),
        nested_guest: host.nested_guest,
        simulated_vmm: cases.iter().any(|case| case.simulated_vmm()),
        attested_exclusive: args.exclusive_host,
        pressure_readable,
        // The codec cases keep no baseline of pressure stall, and a stall no baseline bounds does
        // not count against the run.
        stall_within_baseline: None,
        other_runs_seen: !other_runs.start.is_empty() || !other_runs.end.is_empty(),
    });
    host.shared = decision.authority != Authority::Exclusive;

    let wall_us = u64::try_from(wall.as_micros()).unwrap_or(u64::MAX);
    let pressure = PressureReport {
        cpu_some_stall_ratio: host::stall_ratio(
            pressure_start.as_ref().and_then(|p| p.cpu.as_ref()),
            pressure_end.as_ref().and_then(|p| p.cpu.as_ref()),
            wall_us,
        ),
        io_some_stall_ratio: host::stall_ratio(
            pressure_start.as_ref().and_then(|p| p.io.as_ref()),
            pressure_end.as_ref().and_then(|p| p.io.as_ref()),
            wall_us,
        ),
        start: pressure_start,
        end: pressure_end,
    };

    let mut results = Vec::with_capacity(cases.len());
    let mut failures = Vec::new();
    for (case, outcome) in cases.iter().zip(outcomes) {
        failures.extend(outcome.failures);
        results.push(CaseResult {
            case: case.name(),
            id: case.id(),
            flow_check: case.flow_check(),
            concurrency: case.concurrency(),
            host_key: host.key(case.concurrency()),
            facts: outcome.facts,
            cells: outcome.cells,
        });
    }

    Ok(BenchReport {
        report_version: REPORT_VERSION,
        authority: decision.authority,
        authority_reasons: decision.reasons,
        commit: args
            .commit
            .clone()
            .or_else(|| host::command_output("git", &["rev-parse", "HEAD"])),
        build: build(),
        host,
        pressure,
        other_runs,
        configuration: Configuration {
            argv: std::env::args().collect(),
            cases: cases.iter().map(|case| case.id()).collect(),
            population,
            sizes: args.sizes.clone(),
            exclusive_host: args.exclusive_host,
            require_authoritative: args.require_authoritative,
        },
        started_at: started_at.to_string(),
        ended_at: ended_at.to_string(),
        wall_seconds: wall.as_secs_f64(),
        results,
        failures,
    })
}

/// The cases the command line names, in its order, or every case.
fn select(args: &Args) -> Result<Vec<Box<dyn BenchCase>>, Error> {
    let mut all = case::all(args);
    if args.cases.is_empty() {
        return Ok(all);
    }
    let mut selected: Vec<Box<dyn BenchCase>> = Vec::with_capacity(args.cases.len());
    for id in &args.cases {
        if selected.iter().any(|case| case.id() == id) {
            continue;
        }
        let at = all
            .iter()
            .position(|case| case.id() == id)
            .context(UnknownCaseSnafu { id })?;
        selected.push(all.remove(at));
    }
    Ok(selected)
}

fn build() -> Build {
    let binary_sha256 = std::env::current_exe()
        .and_then(std::fs::read)
        .ok()
        .map(|bytes| hex::encode(Sha256::digest(&bytes)));
    Build {
        version: env!("CARGO_PKG_VERSION"),
        profile: if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        },
        commit: option_env!("AGENTRUN_BUILD_COMMIT"),
        binary_sha256,
        allocator: agentrun_allocator::NAME,
    }
}

#[cfg(test)]
#[path = "run.test.rs"]
mod tests;
