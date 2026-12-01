use std::path::Path;
use std::time::{Duration, Instant};

use super::*;

const SHELL: &str = "/bin/sh";

#[test]
fn a_binary_s_output_is_both_its_streams() {
    let output = run_bounded(
        Path::new(SHELL),
        &["-c", "echo out; echo err >&2"],
        Duration::from_secs(20),
    )
    .unwrap();
    assert_eq!(output, "out\nerr\n");
}

#[test]
fn a_failing_binary_answers_why() {
    let error = run_bounded(
        Path::new(SHELL),
        &["-c", "echo broken >&2; exit 3"],
        Duration::from_secs(20),
    )
    .unwrap_err();
    assert!(error.contains("exited with"), "{error}");
    assert!(error.contains("broken"), "{error}");
    let missing = run_bounded(
        Path::new("/nonexistent/agentrun-probe"),
        &["--version"],
        Duration::from_secs(1),
    )
    .unwrap_err();
    assert!(missing.contains("does not start"), "{missing}");
}

#[test]
fn a_binary_past_its_deadline_is_killed() {
    let started = Instant::now();
    let error = run_bounded(
        Path::new(SHELL),
        &["-c", "sleep 30"],
        Duration::from_millis(100),
    )
    .unwrap_err();
    assert!(error.contains("ran past 100 ms"), "{error}");
    assert!(started.elapsed() < Duration::from_secs(20));
}

#[test]
fn a_binary_that_prints_much_does_not_block() {
    let output = run_bounded(
        Path::new(SHELL),
        &[
            "-c",
            "i=0; while [ $i -lt 20000 ]; do echo line-$i; i=$((i+1)); done",
        ],
        Duration::from_secs(60),
    )
    .unwrap();
    assert_eq!(output.lines().count(), 20_000);
}
