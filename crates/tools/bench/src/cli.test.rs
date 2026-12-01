use clap::Parser;

use super::Args;

#[test]
fn the_defaults() {
    let args = Args::try_parse_from(["agentrun-bench"]).unwrap();
    assert!(args.cases.is_empty());
    assert_eq!(args.samples, 30);
    assert_eq!(args.warmup, 3);
    assert_eq!(args.sizes, vec![4096, 65536, 1 << 20]);
    assert!(!args.exclusive_host);
    assert!(!args.require_authoritative);
    assert!(args.commit.is_none());
    assert!(args.output.is_none());
    assert!(!args.list);
}

#[test]
fn every_option_parses() {
    let args = Args::try_parse_from([
        "agentrun-bench",
        "--case",
        "codecs-crc",
        "--samples",
        "5",
        "--warmup",
        "0",
        "--sizes",
        "512,8192",
        "--exclusive-host",
        "--require-authoritative",
        "--commit",
        "abc",
        "--output",
        "/tmp/report.json",
    ])
    .unwrap();
    assert_eq!(args.cases, vec!["codecs-crc"]);
    assert_eq!(args.samples, 5);
    assert_eq!(args.warmup, 0);
    assert_eq!(args.sizes, vec![512, 8192]);
    assert!(args.exclusive_host);
    assert!(args.require_authoritative);
    assert_eq!(args.commit.as_deref(), Some("abc"));
}

#[test]
fn bad_values_are_refused() {
    assert!(Args::try_parse_from(["agentrun-bench", "--samples", "0"]).is_err());
    assert!(Args::try_parse_from(["agentrun-bench", "--sizes", "0"]).is_err());
    assert!(Args::try_parse_from(["agentrun-bench", "--sizes", "4k"]).is_err());
    assert!(Args::try_parse_from(["agentrun-bench", "--sizes", "999999999"]).is_err());
}
