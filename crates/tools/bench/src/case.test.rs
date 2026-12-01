use clap::Parser;

use super::{CaseOutcome, all, time_cell};
use crate::cli::Args;
use crate::population::Population;

#[test]
fn the_binary_carries_the_codec_case() {
    let args = Args::try_parse_from(["agentrun-bench"]).unwrap();
    let cases = all(&args);
    let ids: Vec<_> = cases.iter().map(|case| case.id()).collect();
    assert_eq!(ids, vec!["codecs-crc"]);
    assert_eq!(cases[0].name(), "Codecs, CRC");
    assert_eq!(cases[0].concurrency(), 1);
    assert!(!cases[0].simulated_vmm());
    assert!(cases[0].flow_check());
}

#[test]
fn a_cell_takes_its_warmup_and_samples() {
    let population = Population {
        samples: 4,
        warmup: 2,
    };
    let mut calls = 0u64;
    let timing = time_cell(&population, 1 << 19, || calls += 1).unwrap();
    assert_eq!(timing.iterations, 2);
    assert_eq!(calls, 12);
    assert!(timing.nanos_per_op.min <= timing.nanos_per_op.max);
}

#[test]
fn a_cell_of_no_samples_has_no_timing() {
    let population = Population {
        samples: 0,
        warmup: 0,
    };
    assert!(time_cell(&population, 4096, || {}).is_none());
}

#[test]
fn a_failure_names_its_case_and_cell() {
    let mut outcome = CaseOutcome::default();
    outcome.fail("Codecs, CRC", Some("crc32c 4 KiB".to_owned()), "bad", "log");
    assert_eq!(outcome.failures.len(), 1);
    assert_eq!(outcome.failures[0].case, "Codecs, CRC");
    assert_eq!(outcome.failures[0].cell.as_deref(), Some("crc32c 4 KiB"));
}
