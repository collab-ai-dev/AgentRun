use clap::Parser;

use super::{run, select};
use crate::authority::Authority;
use crate::cli::Args;
use crate::error::Error;

#[test]
fn an_unknown_case_is_refused() {
    let args = Args::try_parse_from(["agentrun-bench", "--case", "nope"]).unwrap();
    assert!(matches!(select(&args), Err(Error::UnknownCase { .. })));
}

#[test]
fn a_case_named_twice_runs_once() {
    let args = Args::try_parse_from([
        "agentrun-bench",
        "--case",
        "codecs-crc",
        "--case",
        "codecs-crc",
    ])
    .unwrap();
    let cases = select(&args).unwrap();
    assert_eq!(cases.len(), 1);
}

#[test]
fn a_test_build_is_not_authoritative() {
    let args = Args::try_parse_from([
        "agentrun-bench",
        "--samples",
        "1",
        "--warmup",
        "0",
        "--sizes",
        "1024",
        "--exclusive-host",
        "--commit",
        "test",
    ])
    .unwrap();
    let report = run(&args).unwrap();
    assert_eq!(report.authority, Authority::NotAuthoritative);
    assert!(report.authority_reasons.contains(&"a debug build"));
    assert!(report.host.shared);
    assert!(report.host.attested_exclusive);
    assert_eq!(report.commit.as_deref(), Some("test"));
    assert_eq!(report.build.profile, "debug");
    assert_eq!(report.build.allocator, agentrun_allocator::NAME);
    assert_eq!(report.results.len(), 1);
    let measured: Vec<_> = report.results[0]
        .cells
        .iter()
        .map(|cell| cell.operation)
        .collect();
    assert_eq!(
        measured,
        [
            "crc32c",
            "crc32c-instruction",
            "lz4 compress",
            "lz4 decompress"
        ]
    );
    assert!(report.failures.is_empty());
}
