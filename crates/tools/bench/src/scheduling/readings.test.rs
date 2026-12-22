use std::time::Duration;

use agentrun_metrics::{Counter, Histogram};

use super::*;

const WAIT_EDGES: [f64; 3] = [0.001, 0.01, 0.1];

#[derive(Debug, Collection)]
#[metrics(prefix = "agentrun_bench_")]
struct Families {
    /// Things.
    things_total: Counter,
    /// Waits.
    #[metric(buckets = WAIT_EDGES)]
    wait_seconds: Histogram<3>,
}

#[test]
fn a_reading_counts_what_came_since_the_one_before() {
    let families = Families::new();
    families.things_total.add(3);
    families
        .wait_seconds
        .observe_duration(Duration::from_millis(50));
    let before = Readings::of(&families, "agentrun_bench_");
    families.things_total.add(2);
    for ms in [5, 5, 5, 500] {
        families
            .wait_seconds
            .observe_duration(Duration::from_millis(ms));
    }
    let since = Readings::of(&families, "agentrun_bench_").since(&before);
    assert_eq!(since.count("things_total"), 2);
    let spread = &since.spreads["wait_seconds"];
    assert_eq!(spread.count, 4);
    assert_eq!(spread.p50, Some(0.01));
    // The largest is past the last bucket: no bound is known.
    assert_eq!(spread.p99, None);
    assert!((since.total("wait_seconds") - 0.515).abs() < 1e-6);
}
