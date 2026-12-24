#![allow(clippy::unwrap_used, clippy::expect_used)]

//! `agentrun-bench-control` over small loads: what its calls answer, that a call's time is the
//! store's, and that a run which measured something else says so. No time is judged by itself.

use std::process::{Command, Output};

use serde_json::Value;

const BIN: &str = env!("CARGO_BIN_EXE_agentrun-bench-control");
/// The directory of `initdb` and `pg_ctl`; the PostgreSQL case runs only where it is named.
const POSTGRES_BIN: &str = "AGENTRUN_TEST_POSTGRES_BIN";

fn store_calls(args: &[&str]) -> (Output, Value) {
    let output = Command::new(BIN)
        .args(["store-calls", "--check"])
        .args(args)
        .output()
        .unwrap();
    let report = serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        let said = String::from_utf8_lossy(&output.stderr);
        panic!("no report: {error}: {said}")
    });
    (output, report)
}

/// The median of each cell in microseconds, by its call.
fn medians(report: &Value) -> Vec<(String, f64)> {
    let cells = report["cells"].as_array().unwrap();
    let of = |cell: &Value| {
        let median = cell["rounds"][0]["p50_us"].as_f64().unwrap();
        (cell["call"].as_str().unwrap().to_owned(), median)
    };
    cells.iter().map(of).collect()
}

#[test]
fn each_call_is_answered_as_it_must_and_a_refused_one_is_counted_and_not_timed() {
    let (output, report) = store_calls(&["--backend", "sqlite"]);
    assert_eq!(output.status.code(), Some(0), "{report:#}");
    assert_eq!(report["unsound"], serde_json::json!([]));
    // One and eight callers, over no tombstone and 500: four cells of 16 lives and 64 reads, and
    // two of 8 sandboxes that eight callers resume at once.
    assert_eq!(
        report["counts"],
        serde_json::json!({
            "archive": [64, 0], "resume": [64, 64], "confirm": [64, 0], "kill": [64, 0],
            "read": [256, 0], "poll": [256, 0], "race": [16, 112],
        })
    );
    // What a report must say to be compared with another.
    assert_eq!(report["authority"], "not_authoritative");
    assert_eq!(report["build"]["binary_sha256"].as_str().unwrap().len(), 64);
    assert!(report["end"]["load"].is_array(), "{report:#}");
    let metrics = report["metrics"].as_object().unwrap();
    assert_eq!(metrics.len(), 60);
    let read = &metrics["read/8/500 tombstones/p99"];
    assert_eq!(
        (&read["unit"], &read["better"]),
        (&"us".into(), &"lower".into())
    );
}

#[test]
fn the_time_of_a_call_is_what_the_store_took() {
    const PLANTED_US: f64 = 20_000.0;
    let (_, plain) = store_calls(&["--backend", "sqlite"]);
    let (_, held) = store_calls(&["--backend", "sqlite", "--planted-us", "20000"]);
    for (call, median) in medians(&held) {
        assert!(
            median >= PLANTED_US,
            "{call}: {median} us holds no store call"
        );
    }
    // Without it the quickest cell is far below, on any host that runs tests at all.
    let quickest = medians(&plain)
        .into_iter()
        .fold(f64::INFINITY, |least, (_, median)| least.min(median));
    assert!(quickest < PLANTED_US, "{quickest} us");
}

#[test]
fn a_run_whose_refusal_was_accepted_is_unsound() {
    let (output, report) = store_calls(&["--backend", "sqlite", "--broken"]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        report["unsound"],
        serde_json::json!(["resume must be refused: it was accepted"])
    );
}

#[test]
fn flags_that_name_no_database_are_refused() {
    let refused = |args: &[&str]| {
        let output = Command::new(BIN).arg("store-calls").args(args).output();
        output.unwrap().status.code()
    };
    assert_eq!(refused(&["--backend", "postgres"]), Some(2));
    let sqlite = ["--backend", "sqlite"];
    assert_eq!(
        refused(&[&sqlite[..], &["--callers", "64"]].concat()),
        Some(2)
    );
    assert_eq!(refused(&[&sqlite[..], &["--lives", "0"]].concat()), Some(2));
}

#[test]
fn both_databases_accept_and_refuse_the_same_calls() {
    let Some(bin) = std::env::var_os(POSTGRES_BIN) else {
        eprintln!("not run: {POSTGRES_BIN} names no PostgreSQL");
        return;
    };
    let (_, sqlite) = store_calls(&["--backend", "sqlite"]);
    let bin = bin.to_str().unwrap();
    let (output, postgres) = store_calls(&["--backend", "postgres", "--postgres-bin", bin]);
    assert_eq!(output.status.code(), Some(0), "{postgres:#}");
    assert_eq!(postgres["counts"], sqlite["counts"]);
    assert_eq!(postgres["schema_left"], Value::Null);
}
