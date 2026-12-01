use std::sync::Arc;
use std::time::Duration;

use super::{Counter, ShardedCounter};
use crate::descriptor::Descriptor;
use crate::family::{MetricFamily, MetricKind, Sample};
use crate::label::LabelSet;

#[derive(Clone, Copy, crate::LabelSet)]
enum Outcome {
    Hit,
    Miss,
}

static READS: Counter = Counter::new(Descriptor::new("agentrun_test_reads_total", "Reads."));
static CLAIMS: Counter<Outcome, { Outcome::CARDINALITY }> = Counter::new(Descriptor::new(
    "agentrun_test_claims_total",
    "Claims by outcome.",
));
static BUSY: Counter = Counter::new(Descriptor::new(
    "agentrun_test_busy_seconds_total",
    "Busy time.",
));
static REQUESTS: ShardedCounter<16> =
    ShardedCounter::new(Descriptor::new("agentrun_test_requests_total", "Requests."));
static TAKES: ShardedCounter<8, Outcome, { Outcome::CARDINALITY }> = ShardedCounter::new(
    Descriptor::new("agentrun_test_takes_total", "Takes by outcome."),
);

fn readings(family: &dyn MetricFamily) -> Vec<(usize, u64)> {
    let mut out = Vec::new();
    family.visit(&mut |series, sample| match sample {
        Sample::Counter(value) => out.push((series, value)),
        other => panic!("a counter read {other:?}"),
    });
    out
}

#[test]
fn an_unlabelled_counter_adds() {
    READS.inc();
    READS.add(4);
    assert_eq!(READS.value(), 5);
    assert_eq!(READS.get(()), 5);
    assert_eq!(READS.kind(), MetricKind::Counter);
    assert!(READS.label_names().is_empty());
    assert_eq!(readings(&READS), vec![(0, 5)]);
}

#[test]
fn a_labelled_counter_keeps_one_cell_per_value() {
    CLAIMS.with(Outcome::Miss).inc();
    CLAIMS.with(Outcome::Miss).add(2);
    let hit = CLAIMS.with(Outcome::Hit);
    hit.inc();
    assert_eq!(CLAIMS.get(Outcome::Hit), 1);
    assert_eq!(CLAIMS.get(Outcome::Miss), 3);
    assert_eq!(CLAIMS.label_names(), &["outcome"]);
    assert_eq!(CLAIMS.label_value(1, 0), "miss");
    assert_eq!(readings(&CLAIMS), vec![(0, 1), (1, 3)]);
}

#[test]
fn a_seconds_counter_adds_nanoseconds() {
    BUSY.add_duration(Duration::from_millis(1500));
    CLAIMS.with(Outcome::Hit).add_duration(Duration::ZERO);
    assert_eq!(BUSY.value(), 1_500_000_000);
}

#[test]
fn a_sharded_counter_sums_every_thread() {
    let threads: Vec<_> = (0..8)
        .map(|_| {
            std::thread::spawn(|| {
                for _ in 0..1000 {
                    REQUESTS.inc();
                    TAKES.with(Outcome::Hit).inc();
                }
                TAKES.with(Outcome::Miss).add(2);
            })
        })
        .collect();
    for thread in threads {
        thread.join().unwrap();
    }
    assert_eq!(REQUESTS.value(), 8000);
    assert_eq!(TAKES.get(Outcome::Hit), 8000);
    assert_eq!(TAKES.get(Outcome::Miss), 16);
    assert_eq!(readings(&TAKES), vec![(0, 8000), (1, 16)]);
    assert_eq!(readings(&REQUESTS), vec![(0, 8000)]);
}

#[test]
fn a_counter_in_an_arc_is_shared() {
    let counter = Arc::new(Counter::<(), 1>::new(Descriptor::new(
        "agentrun_test_local_total",
        "Local.",
    )));
    let clone = Arc::clone(&counter);
    std::thread::spawn(move || clone.inc()).join().unwrap();
    assert_eq!(counter.value(), 1);
    assert_eq!(counter.descriptor().name(), "agentrun_test_local_total");
    assert!(format!("{counter:?}").contains("agentrun_test_local_total"));
}
