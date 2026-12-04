use super::Summary;

#[test]
fn nearest_rank_percentiles() {
    let samples: Vec<f64> = (1..=100).rev().map(f64::from).collect();
    let summary = Summary::of(&samples).unwrap();
    assert_eq!(summary.min, 1.0);
    assert_eq!(summary.p50, 50.0);
    assert_eq!(summary.p90, 90.0);
    assert_eq!(summary.p99, 99.0);
    assert_eq!(summary.max, 100.0);
    assert!((summary.mean - 50.5).abs() < 1e-12);
}

#[test]
fn a_p99_of_thirty_samples_is_the_slowest() {
    let samples: Vec<f64> = (1..=30).map(f64::from).collect();
    let summary = Summary::of(&samples).unwrap();
    assert_eq!(summary.p99, 30.0);
    assert_eq!(summary.p50, 15.0);
}

#[test]
fn one_sample_and_none() {
    let summary = Summary::of(&[7.0]).unwrap();
    assert_eq!(
        (summary.min, summary.p50, summary.p99, summary.max),
        (7.0, 7.0, 7.0, 7.0)
    );
    assert!(Summary::of(&[]).is_none());
}
