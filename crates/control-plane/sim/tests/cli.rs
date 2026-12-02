//! The command line: the mobility workload runs under a seed, prints its report and answers
//! whether every invariant held.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::process::Command;

fn sim(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_agentrun-sim"))
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn the_mobility_workload_runs_from_the_command_line() {
    let ran = sim(&[
        "--workload",
        "mobility-workload",
        "--seed",
        "3",
        "--sandboxes",
        "6",
        "--json",
    ]);
    assert!(
        ran.status.success(),
        "{}",
        String::from_utf8_lossy(&ran.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&ran.stdout).unwrap();
    assert_eq!(report["seed"], 3);
    assert_eq!(report["violations"], serde_json::json!([]));
    assert!(report["committed"].as_u64().unwrap() + report["abandoned"].as_u64().unwrap() > 0);
    // The same seed is the same run.
    let again = sim(&[
        "--workload",
        "mobility-workload",
        "--seed",
        "3",
        "--sandboxes",
        "6",
        "--json",
    ]);
    assert_eq!(ran.stdout, again.stdout);
}

#[test]
fn an_unknown_workload_is_refused() {
    let ran = sim(&["--workload", "no-such-workload"]);
    assert_eq!(ran.status.code(), Some(2));
}
