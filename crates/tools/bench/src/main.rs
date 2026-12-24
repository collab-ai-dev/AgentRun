//! `agentrun-bench`: the levels bench. Runs one level against a running node and writes its
//! report as JSON (to `--output`, else standard output) and as text (to standard error); judges
//! it by `--baselines` (a baseline file, or a directory of them) where named, and by its target.
//!
//! Exit codes: 0 passed; 1 a level regressed past its baseline; 2 the flags were refused (a
//! level not yet ported among them); 3 the run failed; 4 `--require-authoritative` and the run
//! does not count; 5 `--require-target` and the level's p50 missed its target.

#![forbid(unsafe_code)]

use std::io::Write as _;
use std::process::ExitCode;

use agentrun_allocator as _;
use agentrun_bench::levels::args::LevelArgs;
use agentrun_bench::levels::error::{
    EXIT_FAILED, EXIT_NOT_AUTHORITATIVE, EXIT_PASSED, EXIT_REGRESSED, EXIT_TARGET_MISSED,
    EXIT_USAGE,
};
use agentrun_bench::levels::{baseline, report, run};
use clap::Parser as _;

fn main() -> ExitCode {
    let args = LevelArgs::parse();
    if let Some(path) = &args.report_only {
        return match std::fs::read_to_string(path)
            .map_err(|error| error.to_string())
            .and_then(|text| {
                serde_json::from_str::<report::LevelReport>(&text)
                    .map_err(|error| error.to_string())
            }) {
            Ok(stored) => {
                println!("{}", report::text(&stored));
                ExitCode::from(EXIT_PASSED)
            }
            Err(error) => {
                eprintln!("agentrun-bench: {}: {error}", path.display());
                ExitCode::from(EXIT_FAILED)
            }
        };
    }
    if let Err(message) = args.check() {
        eprintln!("agentrun-bench: {message}");
        return ExitCode::from(EXIT_USAGE);
    }
    // The baseline is read before the run: it bounds the run's stall, which decides whether the
    // run is exclusive.
    let stored = match &args.baselines {
        Some(path) => match baseline::load(path) {
            Ok(stored) => Some(stored),
            Err(error) => {
                eprintln!("agentrun-bench: the baseline {error}");
                return ExitCode::from(EXIT_FAILED);
            }
        },
        None => None,
    };
    let mut report = match run::run(&args, stored.as_ref()) {
        Ok(report) => report,
        Err(error) => {
            eprintln!("agentrun-bench: {error}\n{error:?}");
            return ExitCode::from(error.exit_code());
        }
    };
    let mut code = EXIT_PASSED;
    if let Some(failure) = &report.failure {
        eprintln!("agentrun-bench: {failure}");
        code = EXIT_FAILED;
    } else if let Some(stored) = &stored {
        let comparison = baseline::compare(&report, stored);
        for line in &comparison.checked {
            eprintln!("baseline: {line}");
        }
        for line in &comparison.regressions {
            eprintln!("REGRESSED: {line}");
        }
        if !comparison.passed() {
            code = EXIT_REGRESSED;
        }
        report.baseline = Some(comparison);
    }
    eprintln!("{}", report::text(&report));
    let json = match serde_json::to_string_pretty(&report) {
        Ok(json) => json + "\n",
        Err(error) => {
            eprintln!("agentrun-bench: the report: {error}");
            return ExitCode::from(EXIT_FAILED);
        }
    };
    let written = match &args.output {
        Some(path) => {
            std::fs::write(path, &json).map_err(|error| format!("{}: {error}", path.display()))
        }
        None => std::io::stdout()
            .lock()
            .write_all(json.as_bytes())
            .map_err(|error| error.to_string()),
    };
    if let Err(error) = written {
        eprintln!("agentrun-bench: cannot write the report: {error}");
        return ExitCode::from(EXIT_FAILED);
    }
    if report.failure.is_some() {
        return ExitCode::from(code);
    }
    if args.require_target && report.target_met != Some(true) {
        eprintln!(
            "agentrun-bench: the level's p50 missed its target of {} ms",
            report.target_ms.unwrap_or_default()
        );
        code = EXIT_TARGET_MISSED;
    }
    if args.require_authoritative && report.authority != "exclusive" {
        eprintln!(
            "agentrun-bench: the run is {} and does not count: {}",
            report.authority,
            report.authority_reasons.join("; ")
        );
        code = EXIT_NOT_AUTHORITATIVE;
    }
    ExitCode::from(code)
}
