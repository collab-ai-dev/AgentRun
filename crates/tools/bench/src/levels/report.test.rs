use super::*;

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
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
    assert_eq!(population.samples_us[0], 100_000, "kept in the order taken");
}

#[test]
fn an_empty_population_reads_zero() {
    assert_eq!(Population::of(&[]), Population::default());
}

#[test]
fn the_text_names_each_population_and_phase() {
    let mut report = LevelReport::new(Level::Snapshot);
    report.authority = "shared".to_owned();
    report
        .populations
        .insert("create".to_owned(), Population::of(&[ms(10), ms(20)]));
    report.phases.insert(
        "vmm_restore".to_owned(),
        PhaseDelta {
            count: 1.0,
            total_ms: 7.5,
        },
    );
    report.rate_per_sec = Some(1909.0);
    let text = text(&report);
    assert!(text.starts_with("level snapshot: 2 in"), "{text}");
    assert!(text.contains("create: n 2 min 10.0 p50 10.0"), "{text}");
    assert!(text.contains("phase vmm_restore: 7.5 ms x1"), "{text}");
    assert!(text.contains("rate: 1909.0 a second"), "{text}");
}

#[test]
fn a_report_reads_back_as_written() {
    let mut report = LevelReport::new(Level::Warm);
    report
        .populations
        .insert("create".to_owned(), Population::of(&[ms(3)]));
    let json = serde_json::to_string(&report).unwrap();
    let back: LevelReport = serde_json::from_str(&json).unwrap();
    assert_eq!(back.level, Some(Level::Warm));
    assert_eq!(back.populations["create"].p50_us, 3_000);
}
