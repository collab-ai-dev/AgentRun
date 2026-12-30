use super::*;

/// The bound of an advice call.
const BOUND: Duration = Duration::from_secs(1);

#[test]
fn a_restore_is_random_only_in_a_burst_of_local_files() {
    let advice = ReadAdvice::new(2, BOUND);
    let first = advice.begin(true);
    assert!(!first.random());
    let second = advice.begin(true);
    assert!(second.random());
    let device = advice.begin(false);
    assert!(!device.random());
    assert_eq!(advice.unanswered(), 3);
    // The VM of a restore keeps its place past the restore itself.
    let kept = second;
    drop((first, device));
    assert_eq!(advice.unanswered(), 1);
    drop(kept);
    assert_eq!(advice.unanswered(), 0);
    let off = ReadAdvice::new(0, BOUND);
    assert!(!off.begin(true).random());
}

#[test]
fn the_metrics_count() {
    let before = METRICS.advice_failures();
    METRICS.advice_failed();
    assert_eq!(METRICS.advice_failures(), before + 1);
    let random = METRICS.restore_reads(AdviceLabel::Random);
    METRICS.restore_read(true);
    assert_eq!(METRICS.restore_reads(AdviceLabel::Random), random + 1);
}
