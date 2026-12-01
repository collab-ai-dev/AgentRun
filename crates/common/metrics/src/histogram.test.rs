use std::time::Duration;

use super::{Histogram, ShardedHistogram, bucket_of, raw_edges};
use crate::descriptor::Descriptor;
use crate::family::{HistogramSample, MetricFamily, MetricKind, Sample};
use crate::label::LabelSet;

#[derive(Clone, Copy, crate::LabelSet)]
enum Phase {
    Boot,
    Restore,
}

const WAIT_EDGES: [f64; 3] = [0.001, 0.01, 0.1];
const PERMILLE_EDGES: [f64; 4] = [10.0, 50.0, 100.0, 1000.0];

static WAIT: Histogram<3> = Histogram::new(
    Descriptor::new("agentrun_test_wait_seconds", "Waits."),
    &WAIT_EDGES,
);
static WRITTEN: Histogram<4> = Histogram::new(
    Descriptor::new("agentrun_test_written_permille", "Written share."),
    &PERMILLE_EDGES,
);
static PHASES: Histogram<3, Phase, { Phase::CARDINALITY }> = Histogram::new(
    Descriptor::new("agentrun_test_phase_seconds", "Phases."),
    &WAIT_EDGES,
);
static SHARDED: ShardedHistogram<8, 3, Phase, { Phase::CARDINALITY }> = ShardedHistogram::new(
    Descriptor::new("agentrun_test_sharded_phase_seconds", "Phases."),
    &WAIT_EDGES,
);
static SHARDED_PLAIN: ShardedHistogram<1, 3> = ShardedHistogram::new(
    Descriptor::new("agentrun_test_padded_seconds", "Padded."),
    &WAIT_EDGES,
);

fn histograms(family: &dyn MetricFamily) -> Vec<(Vec<u64>, u64, u64, u64)> {
    let mut out = Vec::new();
    family.visit(&mut |_, sample| match sample {
        Sample::Histogram(HistogramSample {
            counts,
            overflow,
            sum,
            ..
        }) => {
            let count = HistogramSample {
                edges: &[],
                counts,
                overflow,
                sum,
            }
            .count();
            out.push((counts.to_vec(), overflow, sum, count));
        }
        other => panic!("a histogram read {other:?}"),
    });
    out
}

#[test]
fn raw_edges_scale_and_round() {
    assert_eq!(
        raw_edges(&WAIT_EDGES, 1_000_000_000),
        [1_000_000, 10_000_000, 100_000_000]
    );
    assert_eq!(
        raw_edges(&[0.00001, 2.5], 1_000_000_000),
        [10_000, 2_500_000_000]
    );
    assert_eq!(raw_edges(&[0.0, 10.0], 1), [0, 10]);
}

#[test]
#[should_panic(expected = "bucket edges rise strictly")]
fn falling_edges_are_refused() {
    let _ = raw_edges(std::hint::black_box(&[1.0, 0.5]), 1);
}

#[test]
#[should_panic(expected = "two bucket edges round to one raw value")]
fn edges_that_collapse_at_the_scale_are_refused() {
    let _ = raw_edges(std::hint::black_box(&[0.1, 0.2]), 1);
}

#[test]
#[should_panic(expected = "a bucket edge is a finite number, zero or more")]
fn a_negative_edge_is_refused() {
    let _ = raw_edges(std::hint::black_box(&[-1.0]), 1);
}

#[test]
fn an_observation_lands_in_the_first_edge_at_or_above_it() {
    let edges = [10u64, 50, 100];
    assert_eq!(bucket_of(&edges, 0), 0);
    assert_eq!(bucket_of(&edges, 10), 0);
    assert_eq!(bucket_of(&edges, 11), 1);
    assert_eq!(bucket_of(&edges, 100), 2);
    assert_eq!(bucket_of(&edges, 101), 3);
}

#[test]
fn an_unlabelled_histogram_counts_buckets_and_sum() {
    WAIT.observe_duration(Duration::from_micros(500));
    WAIT.observe_duration(Duration::from_millis(1));
    WAIT.observe_duration(Duration::from_millis(5));
    WAIT.observe_duration(Duration::from_secs(2));
    assert_eq!(WAIT.count(), 4);
    assert_eq!(WAIT.sum(), 2_006_500_000);
    assert_eq!(
        histograms(&WAIT),
        vec![(vec![2, 1, 0], 1, 2_006_500_000, 4)]
    );
    assert_eq!(WAIT.kind(), MetricKind::Histogram);
}

#[test]
fn a_plain_histogram_counts_raw_units() {
    WRITTEN.observe(10);
    WRITTEN.observe(11);
    WRITTEN.observe(1000);
    WRITTEN.observe(1001);
    assert_eq!(histograms(&WRITTEN), vec![(vec![1, 1, 0, 1], 1, 2022, 4)]);
}

#[test]
fn a_labelled_histogram_keeps_one_series_per_value() {
    PHASES
        .with(Phase::Restore)
        .observe_duration(Duration::from_millis(20));
    PHASES.with(Phase::Restore).observe(1);
    assert_eq!(PHASES.count_of(Phase::Restore), 2);
    assert_eq!(PHASES.sum_of(Phase::Restore), 20_000_001);
    assert_eq!(PHASES.count_of(Phase::Boot), 0);
    assert_eq!(PHASES.label_names(), &["phase"]);
    assert_eq!(
        histograms(&PHASES),
        vec![(vec![0, 0, 0], 0, 0, 0), (vec![1, 0, 1], 0, 20_000_001, 2)]
    );
}

#[test]
fn a_sharded_histogram_sums_every_thread() {
    let threads: Vec<_> = (0..8)
        .map(|_| {
            std::thread::spawn(|| {
                for _ in 0..100 {
                    SHARDED
                        .with(Phase::Boot)
                        .observe_duration(Duration::from_millis(2));
                    SHARDED_PLAIN.observe(1);
                }
            })
        })
        .collect();
    for thread in threads {
        thread.join().unwrap();
    }
    SHARDED.with(Phase::Restore).observe(1);
    SHARDED_PLAIN.observe_duration(Duration::from_secs(1));
    assert_eq!(SHARDED.count_of(Phase::Boot), 800);
    assert_eq!(SHARDED.sum_of(Phase::Boot), 1_600_000_000);
    assert_eq!(SHARDED.count_of(Phase::Restore), 1);
    assert_eq!(SHARDED_PLAIN.count(), 801);
    assert_eq!(SHARDED_PLAIN.sum(), 1_000_000_800);
    assert_eq!(
        histograms(&SHARDED),
        vec![
            (vec![0, 800, 0], 0, 1_600_000_000, 800),
            (vec![1, 0, 0], 0, 1, 1)
        ]
    );
}
