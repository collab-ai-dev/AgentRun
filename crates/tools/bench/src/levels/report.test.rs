use super::*;
use crate::host::{Stall, StallLine};

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

fn with_create(level: Level, samples: &[u64]) -> LevelReport {
    let mut report = LevelReport::new(level);
    let spans: Vec<Duration> = samples.iter().copied().map(ms).collect();
    report
        .populations
        .insert("create".to_owned(), Population::of(&spans));
    report
}

#[test]
fn a_population_is_nearest_rank_and_keeps_every_sample_in_order() {
    let samples: Vec<Duration> = (1..=100).rev().map(ms).collect();
    let population = Population::of(&samples);
    assert_eq!(population.count, 100);
    assert_eq!(population.min_us, 1_000);
    assert_eq!(population.p50_us, 50_000);
    assert_eq!(population.p90_us, 90_000);
    assert_eq!(population.p99_us, 99_000);
    assert_eq!(population.max_us, 100_000);
    assert_eq!(population.mean_us, 50_500);
    assert_eq!(population.samples_us[0], 100_000, "kept in the order taken");
}

#[test]
fn the_p99_of_thirty_samples_is_the_slowest() {
    let samples: Vec<Duration> = (1..=30).map(ms).collect();
    let population = Population::of(&samples);
    assert_eq!(population.p99_us, 30_000);
    assert_eq!(population.p90_us, 27_000);
    assert_eq!(population.p50_us, 15_000);
}

#[test]
fn an_empty_population_reads_zero() {
    assert_eq!(Population::of(&[]), Population::default());
}

#[test]
fn one_sample_is_every_percentile() {
    let population = Population::of(&[ms(7)]);
    assert_eq!(
        (population.min_us, population.p50_us, population.p99_us),
        (7_000, 7_000, 7_000)
    );
}

#[test]
fn a_new_report_names_its_level_and_schema() {
    let report = LevelReport::new(Level::Template);
    assert_eq!(report.schema, SCHEMA);
    assert_eq!(report.level, Some(Level::Template));
    assert_eq!(report.boot_marks, 0, "the node exposes no boot marks");
}

#[test]
fn the_wall_of_a_level_is_its_own_population() {
    let mut exec = LevelReport::new(Level::Exec);
    exec.populations
        .insert("exec".to_owned(), Population::of(&[ms(2)]));
    assert_eq!(exec.wall().unwrap().p50_us, 2_000);
    let mut supply = with_create(Level::Supply, &[5]);
    supply
        .populations
        .insert("batch".to_owned(), Population::of(&[ms(90)]));
    assert_eq!(supply.wall().unwrap().p50_us, 90_000);
    assert_eq!(with_create(Level::Warm, &[1]).wall().unwrap().p50_us, 1_000);
    assert!(LevelReport::new(Level::Warm).wall().is_none());
}

#[test]
fn a_target_is_met_at_or_under_it() {
    let mut report = with_create(Level::Snapshot, &[40, 50, 60]);
    assert_eq!(report.judge_target(Some(50.0)), Some(true));
    assert_eq!(report.target_ms, Some(50.0));
    assert_eq!(report.judge_target(Some(49.9)), Some(false));
}

#[test]
fn no_target_or_no_sample_is_not_judged() {
    let mut report = with_create(Level::Supply, &[40]);
    assert_eq!(report.judge_target(None), None);
    let mut empty = LevelReport::new(Level::Warm);
    assert_eq!(empty.judge_target(Some(1.0)), None);
    assert_eq!(empty.target_met, None);
}

#[test]
fn the_text_names_each_population_and_phase() {
    let mut report = LevelReport::new(Level::Snapshot);
    report.authority = "shared".to_owned();
    report
        .populations
        .insert("create".to_owned(), Population::of(&[ms(10), ms(20)]));
    report.phases.insert(
        "restore".to_owned(),
        PhaseDelta {
            count: 1.0,
            total_ms: 7.5,
        },
    );
    report.rate_per_sec = Some(1909.0);
    let text = text(&report);
    assert!(text.starts_with("level snapshot: 2 in"), "{text}");
    assert!(text.contains("create: n 2 min 10.0 p50 10.0"), "{text}");
    assert!(text.contains("phase restore: 7.5 ms x1"), "{text}");
    assert!(text.contains("rate: 1909.0 a second"), "{text}");
    assert!(text.contains("(shared)"), "{text}");
}

#[test]
fn the_text_names_the_commit() {
    let mut report = LevelReport::new(Level::Warm);
    report.authority = "exclusive".to_owned();
    report.commit = Some("abc123".to_owned());
    assert!(text(&report).starts_with("level warm: 0 in 0 ms (exclusive, abc123)"));
}

#[test]
fn the_text_names_the_named_phases_and_the_pool() {
    let mut report = with_create(Level::Template, &[400]);
    report
        .phase_populations
        .insert("vm_start".to_owned(), Population::of(&[ms(120)]));
    report.pool_served.insert("hit".to_owned(), 29);
    report.pool_served.insert("miss".to_owned(), 1);
    let text = text(&report);
    assert!(
        text.contains("named phase vm_start: n 1 min 120.0 p50 120.0"),
        "{text}"
    );
    assert!(text.contains("pool: hit 29, miss 1"), "{text}");
}

#[test]
fn the_text_names_the_burst() {
    let mut report = with_create(Level::Snapshot, &[10]);
    report.burst = Some(BurstFigures {
        samples: 256,
        concurrency: 32,
        window_ms: 120.0,
        wall_ms: 135.5,
        rate_per_sec: Some(2125.0),
        pool_available_at_start: None,
    });
    assert!(text(&report).contains("burst: 256 at 32 in flight, window 120.0 ms, wall 135.5 ms"));
}

#[test]
fn the_text_names_the_density_and_whether_it_counts() {
    let mut report = LevelReport::new(Level::Density);
    report.density = Some(DensityFigures {
        batch_size: 16,
        per_sandbox_bytes: vec![300 << 20, 310 << 20, 305 << 20],
        p50_bytes: 305 << 20,
        counts: true,
        ..DensityFigures::default()
    });
    let counted = text(&report);
    assert!(
        counted.contains("density: 305.0 MiB a sandbox (p50 of 3 batch(es) of 16)"),
        "{counted}"
    );
    assert!(!counted.contains("does not count"));
    if let Some(density) = report.density.as_mut() {
        density.counts = false;
        density.leaf_p50_bytes = Some(120 << 20);
    }
    let text = text(&report);
    assert!(text.contains("305.0 MiB a sandbox, 120.0 in its leaf (p50"));
    assert!(text.contains("does not count"));
}

#[test]
fn the_text_names_each_offered_rate() {
    let mut report = LevelReport::new(Level::Arrival);
    report.rates.insert(
        "25".to_owned(),
        RateFigures {
            offered_per_sec: 25.0,
            answered_per_sec: 24.8,
            served_from: BTreeMap::from([("warm".to_owned(), 30)]),
            moved: BTreeMap::new(),
        },
    );
    assert!(text(&report).contains("rate 25: offered 25.0, answered 24.8 a second; warm 30"));
}

#[test]
fn the_text_names_the_target_and_the_stall() {
    let mut report = with_create(Level::Template, &[600]);
    report.judge_target(Some(500.0));
    report.stall_ppm = Some(StallPpm { cpu: 12, io: 3 });
    let text = text(&report);
    assert!(text.contains("target: p50 500 ms missed"), "{text}");
    assert!(text.contains("stall: cpu 12 ppm, io 3 ppm"), "{text}");
}

#[test]
fn the_text_carries_each_note() {
    let mut report = LevelReport::new(Level::Warm);
    report.notes.push("a note".to_owned());
    assert!(text(&report).ends_with("  note: a note"));
}

#[test]
fn a_report_reads_back_as_written() {
    let mut report = with_create(Level::Warm, &[3]);
    report.pressure_at_start = Some(Pressure {
        cpu: Some(Stall {
            some: StallLine {
                total_us: 5,
                ..StallLine::default()
            },
            full: None,
        }),
        io: None,
    });
    report.baseline = Some(Comparison::default());
    let json = serde_json::to_string(&report).unwrap();
    let back: LevelReport = serde_json::from_str(&json).unwrap();
    assert_eq!(back.level, Some(Level::Warm));
    assert_eq!(back.populations["create"].p50_us, 3_000);
    assert_eq!(back.pressure_at_start, report.pressure_at_start);
    assert_eq!(back.baseline, Some(Comparison::default()));
}

#[test]
fn an_older_report_reads_with_its_new_fields_empty() {
    let old = r#"{"schema": 1, "level": "template", "authority": "shared",
        "populations": {"create": {"count": 1, "min_us": 5, "p50_us": 5, "p90_us": 5,
        "p99_us": 5, "max_us": 5, "mean_us": 5, "samples_us": [5]}}}"#;
    let report: LevelReport = serde_json::from_str(old).unwrap();
    assert_eq!(report.level, Some(Level::Template));
    assert!(report.phase_populations.is_empty());
    assert!(report.density.is_none());
    assert_eq!(report.stall_ppm, None);
}

#[test]
fn a_level_s_name_in_a_report_is_snake_case() {
    let report = LevelReport::new(Level::SandboxedExec);
    let json = serde_json::to_value(&report).unwrap();
    assert_eq!(json["level"], "sandboxed_exec");
}

#[test]
fn the_text_of_a_report_with_no_level_says_so() {
    let report = LevelReport::default();
    assert!(text(&report).starts_with("level unknown:"));
}
