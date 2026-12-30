#![allow(clippy::unwrap_used, clippy::expect_used)]

//! `agentrun-bench-control` over small loads: what its calls answer, that a call's time is the
//! store's, and that a run which measured something else says so. No time is judged by itself.

use std::process::{Command, Output};

use serde_json::Value;

const BIN: &str = env!("CARGO_BIN_EXE_agentrun-bench-control");
/// The directory of `initdb` and `pg_ctl`; the PostgreSQL case runs only where it is named.
const POSTGRES_BIN: &str = "AGENTRUN_TEST_POSTGRES_BIN";

fn store_calls(args: &[&str]) -> (Output, Value) {
    checked("store-calls", args)
}

/// A small run of one subcommand.
fn checked(command: &str, args: &[&str]) -> (Output, Value) {
    let output = Command::new(BIN)
        .args([command, "--check"])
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

/// Runs a subcommand sound and broken: the exit code and the report must tell them apart.
fn sound_and_broken(command: &str, args: &[&str], said: &str) -> Value {
    let (output, report) = checked(command, args);
    assert_eq!(output.status.code(), Some(0), "{report:#}");
    assert_eq!(report["unsound"], serde_json::json!([]));
    assert_eq!(report["schema"], 2);
    let (output, broken) = checked(command, &[args, &["--broken"]].concat());
    assert_eq!(output.status.code(), Some(1), "{broken:#}");
    let unsound = broken["unsound"].as_array().unwrap();
    assert!(
        unsound
            .iter()
            .any(|what| what.as_str().unwrap().contains(said)),
        "{unsound:?}"
    );
    report
}

/// Every call of every case was taken, and each sent a statement.
fn whole_load(report: &Value) {
    let cases = report["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 8);
    for case in cases {
        let calls = case["calls"].as_array().unwrap();
        assert!(!calls.is_empty(), "{case:#}");
        for call in calls {
            assert!(call["count"].as_u64().unwrap() > 0, "{call}");
            assert!(call["statements"][0].as_u64().unwrap() > 0, "{call}");
        }
    }
}

#[test]
fn a_store_that_refuses_a_step_of_a_life_is_an_unsound_load() {
    let sqlite = ["--backend", "sqlite"];
    let report = sound_and_broken("store-load", &sqlite, "calls failed: confirm");
    whole_load(&report);
    let refused = Command::new(BIN)
        .args(["store-load", "--backend", "sqlite", "--cases", "lief"])
        .output();
    assert_eq!(refused.unwrap().status.code(), Some(2));
}

#[test]
fn both_databases_take_every_call_of_the_load() {
    let Some(bin) = std::env::var_os(POSTGRES_BIN) else {
        eprintln!("not run: {POSTGRES_BIN} names no PostgreSQL");
        return;
    };
    let bin = bin.to_str().unwrap();
    let (output, report) = checked(
        "store-load",
        &["--backend", "postgres", "--postgres-bin", bin],
    );
    assert_eq!(output.status.code(), Some(0), "{report:#}");
    whole_load(&report);
}

/// The number of registrations is what was asked, and each follower holds the last of each node.
#[test]
fn a_follower_that_lost_a_registration_is_unsound() {
    let sqlite = ["--backend", "sqlite"];
    let report = sound_and_broken("registrations", &sqlite, "holds 19 of 20 nodes");
    assert_eq!(report["registration"]["calls"], 80);
    assert_eq!(report["metrics"].as_object().unwrap().len(), 7);
}

#[test]
fn postgres_loses_no_registration_to_a_follower() {
    let Some(bin) = std::env::var_os(POSTGRES_BIN) else {
        eprintln!("not run: {POSTGRES_BIN} names no PostgreSQL");
        return;
    };
    let bin = bin.to_str().unwrap();
    let args = ["--backend", "postgres", "--postgres-bin", bin];
    let (output, report) = checked("registrations", &args);
    assert_eq!(output.status.code(), Some(0), "{report:#}");
    assert_eq!(report["registration"]["calls"], 80);
}

/// The commits beside the reports are as many as the ones alone, and the store holds what the
/// nodes told last.
#[test]
fn a_store_that_holds_another_list_than_was_told_is_unsound() {
    let sqlite = ["--backend", "sqlite"];
    let report = sound_and_broken(
        "version-reports",
        &sqlite,
        "another list than was told of 1 sandboxes",
    );
    for phase in ["alone", "beside"] {
        for kind in ["archive", "version"] {
            assert_eq!(report[phase][kind]["calls"], 10, "{phase} {kind}");
        }
    }
    assert!(report["report"]["calls"].as_u64().unwrap() > 0);
}

#[test]
fn postgres_takes_commits_beside_the_reports() {
    let Some(bin) = std::env::var_os(POSTGRES_BIN) else {
        eprintln!("not run: {POSTGRES_BIN} names no PostgreSQL");
        return;
    };
    let bin = bin.to_str().unwrap();
    let args = ["--backend", "postgres", "--postgres-bin", bin];
    let (output, report) = checked("version-reports", &args);
    assert_eq!(output.status.code(), Some(0), "{report:#}");
    assert_eq!(report["beside"]["version"]["calls"], 10);
}

#[test]
fn a_view_that_lost_a_change_is_unsound() {
    let report = sound_and_broken("view", &[], "changes of a publish were Written");
    let metrics = report["metrics"].as_object().unwrap();
    for figure in ["memory", "publish", "renew", "find", "walk", "remove"] {
        assert!(
            metrics[&format!("5000/{figure}")]["value"]
                .as_f64()
                .unwrap()
                > 0.0
        );
    }
}

#[test]
fn a_stock_rule_that_refills_nothing_is_unsound() {
    let report = sound_and_broken("stock", &[], "nothing was refilled");
    // The count rule serves what its count covers, and no other host would answer otherwise.
    let misses = |name: &str| report["metrics"][name]["value"].as_f64().unwrap();
    assert_eq!(misses("steady/4/count/misses"), 0.0);
    assert_eq!(misses("bursts/4/count/misses"), 192.0);
    // A recorded pattern: three takes in the first second, of which a count of four misses none.
    let dir = tempfile::tempdir().unwrap();
    let takes = dir.path().join("takes");
    std::fs::write(&takes, "0\n0.4\n0.9\n30\n").unwrap();
    let (_, report) = checked("stock", &["--takes", takes.to_str().unwrap()]);
    assert_eq!(report["outcomes"][0]["pattern"], "recorded");
    assert_eq!(report["outcomes"][0]["takes"], 4);
    assert_eq!(report["outcomes"][0]["misses"], 0);
}

#[test]
fn a_metric_that_lost_an_increment_is_unsound() {
    let report = sound_and_broken("metrics", &[], "threads grew by");
    assert_eq!(report["cells"].as_array().unwrap().len(), 8);
}
