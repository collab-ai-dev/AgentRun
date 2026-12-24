use clap::Parser;

use super::*;

fn flags(args: &[&str]) -> Flags {
    let mut all = vec!["agentrun-admin", "--worker-id", "w1"];
    all.extend_from_slice(args);
    Flags::parse_from(all)
}

#[test]
fn the_defaults_check() {
    let s = Settings::from_flags(&flags(&[])).unwrap();
    assert_eq!(
        s,
        Settings {
            worker_id: "w1".to_owned(),
            ..Settings::default()
        }
    );
}

#[test]
fn a_worker_id_is_required() {
    assert!(Settings::from_flags(&Flags::parse_from(["agentrun-admin"])).is_err());
}

#[test]
fn tombstones_are_kept_at_least_a_day() {
    assert!(Settings::from_flags(&flags(&["--tombstone-retention-secs", "86399"])).is_err());
}

/// Each is refused by the name of what is wrong, one setting changed at a time.
#[test]
fn a_setting_that_cannot_work_is_refused_at_start() {
    for (args, named) in [
        ("--interval-secs 0", "interval_secs"),
        ("--interval-secs 15", "interval_secs"),
        ("--call-timeout-secs 0", "call_timeout_secs"),
        ("--call-timeout-secs 15", "call_timeout_secs"),
        ("--start-timeout-secs 0", "start_timeout_secs"),
        ("--start-timeout-secs 9", "start_timeout_secs"),
        ("--fork-child-concurrency 0", "fork_child_concurrency"),
        ("--fork-child-deadline-secs 119", "fork_child_deadline_secs"),
        ("--warm-interval-secs 0", "warm_interval_secs"),
        ("--warm-max-in-flight 0", "places"),
        ("--warm-max-lists-in-flight 0", "places"),
        ("--warm-max-resolves-in-flight 0", "places"),
        (
            "--warm-max-creates-per-profile 0",
            "warm_max_creates_per_profile",
        ),
        ("--warm-replay-window-secs 10", "warm_replay_window_secs"),
        ("--warm-replay-window-secs 19", "warm_replay_window_secs"),
        ("--warm-max-idle-age-secs 119", "warm_max_idle_age_secs"),
        ("--warm-resolve-ttl-secs 9", "warm_resolve_ttl_secs"),
        ("--warm-resolve-spread-secs 11", "warm_resolve_spread_secs"),
    ] {
        let args: Vec<&str> = args.split(' ').collect();
        let error = Settings::from_flags(&flags(&args)).unwrap_err().to_string();
        assert!(error.contains(named), "{args:?}: {error}");
    }
    for args in [
        "--interval-secs 14",
        "--call-timeout-secs 14",
        "--start-timeout-secs 10",
        "--fork-child-concurrency 1",
        "--fork-child-deadline-secs 120",
        "--warm-replay-window-secs 20",
        "--warm-max-idle-age-secs 120",
        "--warm-max-idle-age-secs 0",
        "--warm-resolve-ttl-secs 10",
        "--warm-resolve-ttl-secs 0",
        "--warm-resolve-spread-secs 10",
    ] {
        let args: Vec<&str> = args.split(' ').collect();
        let taken = Settings::from_flags(&flags(&args));
        assert!(taken.is_ok(), "{args:?}: {taken:?}");
    }
}

#[test]
fn each_warm_flag_arrives_in_its_own_setting() {
    let given = flags(&[
        "--warm-interval-secs=11",
        "--warm-max-in-flight=12",
        "--warm-max-lists-in-flight=13",
        "--warm-max-resolves-in-flight=14",
        "--warm-max-creates-per-profile=15",
        "--warm-replay-window-secs=160",
        "--warm-max-idle-age-secs=1700",
        "--warm-resolve-ttl-secs=180",
        "--warm-resolve-spread-secs=9",
    ]);
    let secs = Duration::from_secs;
    assert_eq!(
        Settings::from_flags(&given).unwrap().warm,
        WarmSettings {
            interval: secs(11),
            max_in_flight: 12,
            max_lists_in_flight: 13,
            max_resolves_in_flight: 14,
            max_creates_per_profile: 15,
            replay_window: secs(160),
            max_idle_age: secs(1_700),
            resolve_ttl: secs(180),
            resolve_spread: secs(9),
        }
    );
}
