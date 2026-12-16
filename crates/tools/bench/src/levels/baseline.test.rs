use std::time::Duration;

use super::*;
use crate::levels::args::Level;
use crate::levels::report::Population;

fn report(level: Level, p50_ms: u64) -> LevelReport {
    let mut report = LevelReport::new(level);
    report.host_key = "h".to_owned();
    report.authority = "exclusive".to_owned();
    report.arguments = serde_json::json!({"concurrency": 1});
    report.populations.insert(
        "create".to_owned(),
        Population::of(&[Duration::from_millis(p50_ms)]),
    );
    report
}

#[test]
fn a_run_within_its_tolerance_passes_and_one_past_it_regresses() {
    let mut baseline = Baseline::default();
    record(&report(Level::Template, 100), &mut baseline).unwrap();
    assert!(compare(&report(Level::Template, 109), &baseline).passed());
    let slow = compare(&report(Level::Template, 111), &baseline);
    assert_eq!(slow.regressions.len(), 2, "{slow:?}");
}

#[test]
fn a_rate_regresses_when_it_falls() {
    let mut baseline = Baseline::default();
    let mut fast = report(Level::Arrival, 10);
    fast.rate_per_sec = Some(100.0);
    record(&fast, &mut baseline).unwrap();
    let mut slow = report(Level::Arrival, 10);
    slow.rate_per_sec = Some(80.0);
    assert_eq!(compare(&slow, &baseline).regressions.len(), 1);
}

#[test]
fn a_host_or_level_the_baseline_lacks_is_not_compared() {
    let comparison = compare(&report(Level::Exec, 5), &Baseline::default());
    assert!(comparison.passed());
    assert_eq!(comparison.checked.len(), 1);
}

#[test]
fn no_snapshot_baseline_is_recorded_from_a_burst_nor_from_a_shared_run() {
    let mut burst = report(Level::Snapshot, 10);
    burst.arguments = serde_json::json!({"concurrency": 32});
    assert!(record(&burst, &mut Baseline::default()).is_err());
    let mut shared = report(Level::Template, 10);
    shared.authority = "shared".to_owned();
    assert!(record(&shared, &mut Baseline::default()).is_err());
}

#[test]
fn a_baseline_reads_back_and_refuses_another_schema() {
    let mut baseline = Baseline::default();
    record(&report(Level::Warm, 3), &mut baseline).unwrap();
    let text = serde_json::to_string(&baseline).unwrap();
    assert_eq!(parse(&text).unwrap(), baseline);
    assert!(parse(r#"{"schema": 2}"#).is_err());
    assert_eq!(parse(r#"{"schema": 1}"#).unwrap().tolerance_percent, 10.0);
}
