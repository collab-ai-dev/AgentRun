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
fn the_interval_must_be_below_the_lease() {
    assert!(Settings::from_flags(&flags(&["--interval-secs", "15"])).is_err());
    assert!(Settings::from_flags(&flags(&["--interval-secs", "0"])).is_err());
}

#[test]
fn the_call_timeout_must_be_below_the_lease() {
    assert!(Settings::from_flags(&flags(&["--call-timeout-secs", "15"])).is_err());
    assert!(Settings::from_flags(&flags(&["--call-timeout-secs", "0"])).is_err());
}

#[test]
fn tombstones_are_kept_at_least_a_day() {
    assert!(Settings::from_flags(&flags(&["--tombstone-retention-secs", "86399"])).is_err());
}

#[test]
fn the_warm_bounds_are_checked() {
    assert!(Settings::from_flags(&flags(&["--warm-replay-window-secs", "19"])).is_err());
    assert!(Settings::from_flags(&flags(&["--warm-max-idle-age-secs", "60"])).is_err());
    assert!(Settings::from_flags(&flags(&["--warm-max-idle-age-secs", "0"])).is_ok());
    assert!(Settings::from_flags(&flags(&["--warm-resolve-ttl-secs", "5"])).is_err());
    assert!(Settings::from_flags(&flags(&["--warm-resolve-ttl-secs", "0"])).is_ok());
    assert!(Settings::from_flags(&flags(&["--warm-resolve-spread-secs", "11"])).is_err());
}

#[test]
fn the_fork_child_deadline_covers_a_start() {
    assert!(Settings::from_flags(&flags(&["--fork-child-deadline-secs", "60"])).is_err());
}
