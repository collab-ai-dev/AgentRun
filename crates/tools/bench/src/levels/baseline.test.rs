use std::time::Duration;

use super::*;
use crate::host::StallPpm;
use crate::levels::args::Level;
use crate::levels::report::{DensityFigures, Population};

fn report(level: Level, p50_ms: u64) -> LevelReport {
    let mut report = LevelReport::new(level);
    report.host_key = "h".to_owned();
    report.authority = "exclusive".to_owned();
    report.commit = Some("c".to_owned());
    report.stall_ppm = Some(StallPpm { cpu: 100, io: 10 });
    report.populations.insert(
        "create".to_owned(),
        Population::of(&[Duration::from_millis(p50_ms)]),
    );
    report
}

/// Ten reports whose wall p50 runs 100 to 109 ms: a band of 95.5 to 113.5 ms.
fn ten(level: Level) -> Vec<LevelReport> {
    (100..110).map(|ms| report(level, ms)).collect()
}

fn built(level: Level) -> Baseline {
    let mut baseline = Baseline::default();
    record(&ten(level), &mut baseline).unwrap();
    baseline
}

#[test]
fn a_band_is_the_range_widened_by_half_on_each_side() {
    let band = Band::of(&[100.0, 110.0, 104.0], Worse::Higher).unwrap();
    assert_eq!((band.min, band.max), (100.0, 110.0));
    assert_eq!((band.low, band.high), (95.0, 115.0));
    assert!(Band::of(&[], Worse::Higher).is_none());
}

#[test]
fn a_latency_is_slower_past_the_high_edge_and_faster_past_the_low() {
    let band = Band::of(&[100.0, 110.0], Worse::Higher).unwrap();
    assert_eq!(band.judge(115.0), Verdict::Within);
    assert_eq!(band.judge(115.1), Verdict::Slower);
    assert_eq!(band.judge(94.9), Verdict::Faster);
    assert!(Verdict::Slower.fails() && Verdict::Missing.fails());
    assert!(!Verdict::Faster.fails() && !Verdict::Within.fails());
}

#[test]
fn a_rate_is_slower_past_the_low_edge() {
    let band = Band::of(&[1900.0, 2000.0], Worse::Lower).unwrap();
    assert_eq!(band.judge(1849.0), Verdict::Slower);
    assert_eq!(band.judge(2051.0), Verdict::Faster);
}

#[test]
fn a_baseline_needs_ten_exclusive_reports() {
    let nine: Vec<LevelReport> = ten(Level::Template).into_iter().take(9).collect();
    assert!(build(&nine).unwrap_err().contains("at least 10"));
    let mut reports = ten(Level::Template);
    reports[3].authority = "shared".to_owned();
    assert!(build(&reports).unwrap_err().contains("exclusive"));
    assert!(build(&[]).is_err());
}

#[test]
fn a_baseline_is_of_one_level_one_host_key_and_one_commit() {
    let mut reports = ten(Level::Template);
    reports[1].level = Some(Level::Snapshot);
    assert!(build(&reports).unwrap_err().contains("level"));
    let mut reports = ten(Level::Template);
    reports[2].host_key = "other".to_owned();
    assert!(build(&reports).unwrap_err().contains("host"));
    let mut reports = ten(Level::Template);
    reports[4].commit = Some("d".to_owned());
    assert!(build(&reports).unwrap_err().contains("commit"));
}

#[test]
fn a_baseline_holds_the_wall_p50_and_p90_and_the_highest_stall() {
    let baseline = built(Level::Template);
    let entry = &baseline.hosts["h"]["template"];
    assert_eq!(entry.reports, 10);
    assert_eq!(entry.commit.as_deref(), Some("c"));
    let p50 = entry.metrics["wall_p50_us"];
    assert_eq!((p50.min, p50.max), (100_000.0, 109_000.0));
    assert_eq!((p50.low, p50.high), (95_500.0, 113_500.0));
    assert!(entry.metrics.contains_key("wall_p90_us"));
    assert_eq!(entry.stall_ppm, Some(StallPpm { cpu: 100, io: 10 }));
}

#[test]
fn a_run_within_its_band_passes_and_one_past_it_regresses() {
    let baseline = built(Level::Template);
    assert!(compare(&report(Level::Template, 113), &baseline).passed());
    let slow = compare(&report(Level::Template, 114), &baseline);
    assert_eq!(slow.regressions.len(), 2, "{slow:?}");
    let fast = compare(&report(Level::Template, 50), &baseline);
    assert!(fast.passed());
    assert_eq!(fast.faster.len(), 2, "{fast:?}");
}

#[test]
fn a_metric_the_run_lacks_is_missing_and_fails() {
    let mut reports = ten(Level::Snapshot);
    for one in &mut reports {
        one.phase_populations.insert(
            "agent_ready".to_owned(),
            Population::of(&[Duration::from_millis(3)]),
        );
    }
    let mut baseline = Baseline::default();
    record(&reports, &mut baseline).unwrap();
    let comparison = compare(&report(Level::Snapshot, 100), &baseline);
    assert_eq!(comparison.regressions.len(), 1, "{comparison:?}");
    assert!(comparison.regressions[0].contains("phase_agent_ready_p50_us"));
    assert!(comparison.regressions[0].contains("Missing"));
}

#[test]
fn a_metric_read_by_only_some_reports_builds_no_baseline() {
    let mut reports = ten(Level::Snapshot);
    reports[0].rate_per_sec = Some(1900.0);
    assert!(build(&reports).unwrap_err().contains("rate_per_sec"));
}

#[test]
fn a_rate_regresses_when_it_falls() {
    let mut reports = ten(Level::Snapshot);
    for (index, one) in reports.iter_mut().enumerate() {
        one.rate_per_sec = Some(1900.0 + index as f64 * 10.0);
    }
    let mut baseline = Baseline::default();
    record(&reports, &mut baseline).unwrap();
    let mut slow = report(Level::Snapshot, 105);
    slow.rate_per_sec = Some(1800.0);
    let comparison = compare(&slow, &baseline);
    assert_eq!(comparison.regressions.len(), 1, "{comparison:?}");
    assert!(comparison.regressions[0].contains("rate_per_sec"));
}

#[test]
fn a_host_key_or_level_the_baseline_lacks_is_not_judged() {
    let comparison = compare(&report(Level::Exec, 5), &built(Level::Template));
    assert!(comparison.passed());
    assert_eq!(comparison.checked.len(), 1);
    let mut elsewhere = report(Level::Template, 100);
    elsewhere.host_key = "burst".to_owned();
    assert!(compare(&elsewhere, &built(Level::Template)).passed());
}

#[test]
fn a_stall_past_the_baseline_s_is_not_within() {
    let baseline = built(Level::Template);
    let mut run = report(Level::Template, 100);
    assert_eq!(baseline.stall_within(&run), Some(true));
    run.stall_ppm = Some(StallPpm { cpu: 101, io: 10 });
    assert_eq!(baseline.stall_within(&run), Some(false));
    run.stall_ppm = None;
    assert_eq!(baseline.stall_within(&run), Some(false));
    assert_eq!(
        Baseline::default().stall_within(&report(Level::Template, 1)),
        None
    );
}

#[test]
fn density_counts_only_at_its_shape() {
    let mut counted = report(Level::Density, 10);
    counted.density = Some(DensityFigures {
        batch_size: 16,
        per_sandbox_bytes: vec![1 << 20],
        p50_bytes: 1 << 20,
        counts: true,
        ..DensityFigures::default()
    });
    assert!(metrics(&counted).contains_key("density_p50_bytes"));
    if let Some(density) = counted.density.as_mut() {
        density.counts = false;
    }
    assert!(!metrics(&counted).contains_key("density_p50_bytes"));
}

#[test]
fn a_restored_density_is_not_judged_by_a_booted_baseline() {
    let of = |start| {
        let mut one = report(Level::Density, 10);
        one.density = Some(DensityFigures {
            p50_bytes: 100 << 20,
            counts: true,
            start,
            ..DensityFigures::default()
        });
        one
    };
    let booted: Vec<LevelReport> = (0..MIN_REPORTS).map(|_| of(DensityStart::Boot)).collect();
    let mut baseline = Baseline::default();
    record(&booted, &mut baseline).unwrap();
    assert!(baseline.entry(&of(DensityStart::Boot)).is_some());
    assert!(baseline.entry(&of(DensityStart::Restore)).is_none());
}

#[test]
fn a_baseline_reads_back_and_refuses_another_schema() {
    let baseline = built(Level::Warm);
    let text = serde_json::to_string(&baseline).unwrap();
    assert_eq!(parse(&text).unwrap(), baseline);
    assert!(parse(r#"{"schema": 1}"#).is_err());
    assert_eq!(parse(r#"{"schema": 2}"#).unwrap(), Baseline::default());
}

#[test]
fn a_directory_of_baselines_reads_as_one_and_refuses_a_level_held_twice() {
    let dir = tempfile::tempdir().unwrap();
    let template = serde_json::to_string(&built(Level::Template)).unwrap();
    let warm = serde_json::to_string(&built(Level::Warm)).unwrap();
    std::fs::write(dir.path().join("template.json"), &template).unwrap();
    std::fs::write(dir.path().join("warm.json"), &warm).unwrap();
    std::fs::write(dir.path().join("README"), "not a baseline").unwrap();
    let merged = load(dir.path()).unwrap();
    assert_eq!(merged.hosts["h"].len(), 2);
    assert_eq!(
        load(&dir.path().join("warm.json")).unwrap(),
        built(Level::Warm)
    );
    std::fs::write(dir.path().join("again.json"), &template).unwrap();
    assert!(load(dir.path()).unwrap_err().contains("both hold"));
}
