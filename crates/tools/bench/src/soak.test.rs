use super::*;

/// The memory of a process over an hour, a sample every ten seconds: 400 MiB, a breath of the
/// population and of the allocator, and `leak` bytes for each of 200 creates a second.
fn an_hour_of_memory(leak: f64) -> Series {
    let mut series = Series::default();
    for i in 0..360u32 {
        let at = f64::from(i) * 10.0;
        let breath = f64::from((i * 7_919) % 13) - 6.0;
        series.push(at, 400e6 + breath * 0.4e6 + leak * 200.0 * at);
    }
    series
}

#[test]
fn sixty_four_bytes_for_each_create_are_seen_within_an_hour() {
    let memory = Rule::Share(0.02);
    let whole = judge(&an_hour_of_memory(0.0), memory, 1_200.0);
    assert_eq!(whole.verdict, Verdict::Holds, "{whole:?}");
    let leaking = judge(&an_hour_of_memory(64.0), memory, 1_200.0);
    assert_eq!(leaking.verdict, Verdict::Grows, "{leaking:?}");
    let leaked = 64.0 * 200.0 * 3_600.0;
    assert!((leaking.per_hour / leaked - 1.0).abs() < 0.1, "{leaking:?}");
}

/// What is there before the judged part is a warm-up: caches fill, pools reach their depth.
#[test]
fn a_rise_that_ends_with_the_warm_up_is_none() {
    let mut series = Series::default();
    for i in 0..90 {
        let at = f64::from(i) * 10.0;
        series.push(at, 1_000.0 + at.min(300.0) * 10.0);
    }
    assert_eq!(
        judge(&series, Rule::Count(0.0), 0.0).verdict,
        Verdict::Grows
    );
    assert_eq!(
        judge(&series, Rule::Count(0.0), 300.0).verdict,
        Verdict::Holds
    );
}

/// What ended is kept for a quarter of an hour, so the memory of a sound cell rises that long. The
/// warm-up of a run may be shorter; a leak is one that goes on.
#[test]
fn memory_that_rises_until_the_first_ends_are_let_go_holds() {
    let run = |leak: f64, until: f64| {
        let mut series = Series::default();
        for i in 0..=(until as u32 / 10) {
            let at = f64::from(i) * 10.0;
            series.push(at, 280e6 + at.min(900.0) * 200e3 + at * leak);
        }
        judge(&series, Rule::Share(0.02), 100.0).verdict
    };
    assert_eq!(run(0.0, 1_800.0), Verdict::Holds);
    assert_eq!(run(600e3, 1_800.0), Verdict::Grows);
    assert_eq!(run(0.0, 1_500.0), Verdict::TooShort);
}

#[test]
fn a_count_that_breathes_holds_and_one_that_steps_up_grows() {
    let (mut breathes, mut steps) = (Series::default(), Series::default());
    for i in 0..60 {
        let at = f64::from(i) * 10.0;
        breathes.push(at, 300.0 + f64::from(i % 5) - 2.0);
        steps.push(at, 300.0 + f64::from(i / 6));
    }
    let rule = Rule::Count(2.0);
    assert_eq!(judge(&breathes, rule, 0.0).verdict, Verdict::Holds);
    assert_eq!(judge(&steps, rule, 0.0).verdict, Verdict::Grows);
    assert_eq!(
        judge(&steps, Rule::History, 0.0).verdict,
        Verdict::NotJudged
    );
}

/// One late sample is no trend, and a handful of samples is no run.
#[test]
fn an_outlier_and_a_short_run_claim_nothing() {
    let mut series = Series::default();
    for i in 0..30 {
        series.push(f64::from(i) * 10.0, if i == 29 { 9_000.0 } else { 300.0 });
    }
    assert_eq!(
        judge(&series, Rule::Count(1.0), 0.0).verdict,
        Verdict::Holds
    );
    let mut few = Series::default();
    few.push(0.0, 1.0);
    few.push(10.0, 500.0);
    assert_eq!(
        judge(&few, Rule::Count(1.0), 0.0).verdict,
        Verdict::TooShort
    );
    let mut noisy = Series::default();
    for i in 0..20 {
        noisy.push(
            f64::from(i),
            if i % 2 == 0 {
                0.0
            } else {
                100.0 + f64::from(i)
            },
        );
    }
    assert_eq!(
        judge(&noisy, Rule::Count(1.0), 0.0).verdict,
        Verdict::TooShort
    );
}

/// A gauge that nobody had set before the leak began rises from zero.
#[test]
fn a_size_that_appears_late_was_zero_before() {
    let mut sizes = Sizes::default();
    for i in 0..40 {
        let at = f64::from(i) * 60.0;
        sizes.sample(at, "memory", Rule::Share(0.02), 100.0);
        if i >= 10 {
            sizes.sample(at, "streams", Rule::Count(0.0), f64::from(i - 9));
        }
    }
    let slopes = sizes.judge(0.0);
    assert_eq!(slopes["memory"].verdict, Verdict::Holds);
    assert_eq!(slopes["streams"].verdict, Verdict::Grows);
    let growing = growing(&slopes);
    assert_eq!(growing.len(), 1);
    assert!(growing[0].starts_with("streams rose from"), "{growing:?}");
}

/// Memory is judged by a run that outlasts what fills after a start, and by nothing shorter.
#[test]
fn half_a_minute_says_nothing_of_memory_and_all_of_a_count() {
    let mut rising = Series::default();
    for i in 0..30 {
        rising.push(f64::from(i), 100.0 + f64::from(i) * 5.0);
    }
    let verdict = |rule| judge(&rising, rule, 0.0).verdict;
    assert_eq!(
        verdict(rule_of("agentrun_resident_bytes")),
        Verdict::TooShort
    );
    assert_eq!(verdict(rule_of("agentrun_open_streams")), Verdict::Grows);
    // A disk's use first reads 0, until the node has measured it: no count of anything.
    assert_eq!(
        verdict(rule_of("agentrun_disk_used_ppm")),
        Verdict::TooShort
    );
    let log = rule_of("agentrun_store_wal_bytes{shard=\"1\"}");
    assert_eq!(verdict(log), Verdict::NotJudged);
    let peak = rule_of("agentrun_restores_held_peak");
    assert_eq!(verdict(peak), Verdict::NotJudged);
}

#[test]
fn only_what_counts_something_is_a_size() {
    let scrape = crate::levels::metrics::parse(
        "agentrun_sandboxes{state=\"running\"} 3\nagentrun_creates_total 900\n\
         agentrun_wait_seconds_bucket{le=\"1\"} 4\nagentrun_wait_seconds_count 4\n\
         agentrun_oldest_seconds 12\nagentrun_store_epoch 7\nagentrun_host_cpus_busy 2705\n\
         agentrun_sandbox_host_bytes_largest 8192\n\
         agentrun_sandbox_memory_bytes{sandbox_id=\"a\",tenant_id=\"b\"} 9\n",
    );
    let sizes: Vec<(String, f64)> = counts_of(&scrape).collect();
    assert_eq!(
        sizes,
        [("agentrun_sandboxes{state=\"running\"}".to_owned(), 3.0)]
    );
}
