use clap::{CommandFactory as _, Parser as _};

use super::*;

fn parse(extra: &[&str]) -> LevelArgs {
    let mut argv = vec!["agentrun-bench", "--token", "t"];
    argv.extend_from_slice(extra);
    LevelArgs::try_parse_from(argv).unwrap()
}

#[test]
fn the_defaults_are_the_reference_s() {
    let args = parse(&["--level", "template"]);
    assert_eq!(args.samples, 30);
    assert_eq!(args.warmup, 3);
    assert_eq!(args.vcpus, 2);
    assert_eq!(args.mem_mib, 2048);
    assert!(args.paired_network, "the native network on every create");
    assert_eq!(args.batch_size, 16);
    assert_eq!(args.density_settle_secs, 20);
    assert_eq!(args.concurrency, 1);
    assert_eq!(args.exec_argv, ["true"]);
    assert_eq!(args.check(), Ok(()));
}

#[test]
fn the_burst_shape_parses() {
    let args = parse(&[
        "--level",
        "snapshot",
        "--samples",
        "256",
        "--concurrency",
        "32",
        "--pool-size",
        "4",
    ]);
    assert_eq!(
        (args.samples, args.concurrency, args.pool_size),
        (256, 32, 4)
    );
    assert_eq!(args.check(), Ok(()));
}

#[test]
fn every_flag_of_the_surface_is_named() {
    let names: Vec<String> = LevelArgs::command()
        .get_arguments()
        .map(|arg| arg.get_id().as_str().to_owned())
        .filter(|id| id != "help")
        .collect();
    let surface = [
        "level",
        "endpoint",
        "token",
        "token_file",
        "create_timeout_secs",
        "admin_token",
        "admin_token_file",
        "control_token",
        "control_token_file",
        "remote_metrics",
        "template",
        "warmup",
        "samples",
        "vcpus",
        "mem_mib",
        "pool_size",
        "warm_source",
        "warm_profile",
        "paired_network",
        "toolkit_mounts",
        "export_path",
        "batch_size",
        "sandbox",
        "from_snapshot",
        "concurrency",
        "origin_template",
        "origin_concurrency",
        "density_settle_secs",
        "arrival_rates",
        "pool_wait_secs",
        "output",
        "require_authoritative",
        "report_only",
        "baselines",
        "exclusive_host",
        "commit",
        "exec_argv",
        "sandbox_user",
        "nic_probe_budget_secs",
        "fs_tag",
        "fs_busy_hold_secs",
    ];
    assert_eq!(names, surface);
}

#[test]
fn zero_samples_are_refused() {
    let args = parse(&["--level", "warm", "--samples", "0"]);
    assert_eq!(
        args.check().unwrap_err(),
        "--samples must be greater than zero"
    );
}

#[test]
fn the_arrival_rates_are_checked() {
    assert_eq!(parse_rates("1,2,4").unwrap(), [1.0, 2.0, 4.0]);
    assert_eq!(
        parse_rates("").unwrap_err(),
        "--arrival-rates must not be empty"
    );
    assert_eq!(
        parse_rates("2,2").unwrap_err(),
        "--arrival-rates must be a non-empty, strictly increasing list"
    );
    assert_eq!(
        parse_rates("4,1").unwrap_err(),
        "--arrival-rates must be a non-empty, strictly increasing list"
    );
    assert_eq!(
        parse_rates("1,x").unwrap_err(),
        "invalid --arrival-rates entry x"
    );
    assert_eq!(
        parse_rates("0").unwrap_err(),
        "invalid --arrival-rates entry 0"
    );
    let args = parse(&["--level", "arrival"]);
    assert_eq!(
        args.check().unwrap_err(),
        "--arrival-rates must not be empty"
    );
    let args = parse(&["--level", "warm", "--arrival-rates", "1"]);
    assert!(args.check().is_err());
}

#[test]
fn a_bearer_is_named_once() {
    let args = LevelArgs::try_parse_from(["agentrun-bench", "--level", "exec"]).unwrap();
    assert!(args.check().is_err());
    let args = parse(&["--level", "exec", "--token-file", "/t"]);
    assert!(args.check().is_err());
}

#[test]
fn sandbox_user_names_a_user_and_creates_nothing() {
    let args = parse(&["--level", "exec", "--sandbox-user", "nobody"]);
    assert_eq!(args.sandbox_user.as_deref(), Some("nobody"));
    assert_eq!(args.check(), Ok(()));
}

#[test]
fn a_flag_of_another_level_is_refused() {
    assert!(
        parse(&["--level", "warm", "--sandbox", "s"])
            .check()
            .is_err()
    );
    assert!(
        parse(&["--level", "exec", "--from-snapshot", "s"])
            .check()
            .is_err()
    );
    assert!(
        parse(&["--level", "warm", "--origin-concurrency", "2"])
            .check()
            .is_err()
    );
    assert!(
        parse(&["--level", "warm", "--warm-source", "fork"])
            .check()
            .is_err()
    );
}
