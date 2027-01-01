use agentrun_vmm_driver::device_burst::DEVICE_BURST_RESTORES;

use super::*;

/// The bound of an advice call.
const BOUND: Duration = Duration::from_secs(1);

#[test]
fn a_restore_of_local_files_is_random_in_a_burst() {
    let advice = ReadAdvice::new(2, BOUND);
    let first = advice.begin(&[]);
    assert!(!first.random());
    let second = advice.begin(&[]);
    assert!(second.random());
    let device = advice.begin(&[7]);
    assert!(!device.random());
    assert_eq!(advice.unanswered(), 3);
    // The VM of a restore keeps its place past the restore itself.
    let kept = second;
    drop((first, device));
    assert_eq!(advice.unanswered(), 1);
    drop(kept);
    assert_eq!(advice.unanswered(), 0);
    let off = ReadAdvice::new(0, BOUND);
    assert!(!off.begin(&[]).random());
}

#[test]
fn a_memory_of_devices_is_random_once_each_of_them_is_crowded() {
    let advice = ReadAdvice::new(10, BOUND);
    let held: Vec<_> = (1..DEVICE_BURST_RESTORES)
        .map(|_| advice.begin(&[7]))
        .collect();
    assert!(held.iter().all(|slot| !slot.random()));
    assert!(advice.begin(&[7]).random(), "the 64th, itself included");
    // One of its devices has it alone.
    assert!(!advice.begin(&[7, 8]).random());
    // The restores that were answered count no more.
    drop(held);
    assert!(!advice.begin(&[7]).random());
    assert_eq!(advice.unanswered(), 0);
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
