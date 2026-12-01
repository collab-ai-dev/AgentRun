use std::time::{Duration, Instant};

use agentrun_identity::{BackendId, BackendKind};

use super::*;

fn id(n: u64) -> BackendId {
    BackendId::new(BackendKind::CloudHypervisor, 1, n).unwrap()
}

#[test]
fn a_restore_is_random_only_in_a_burst_of_local_files() {
    let advice = ReadAdvice::new(2);
    let first = advice.begin(true);
    assert!(!first.random());
    let second = advice.begin(true);
    assert!(second.random());
    let device = advice.begin(false);
    assert!(!device.random());
    assert_eq!(advice.unanswered(), 3);
    drop((first, second, device));
    assert_eq!(advice.unanswered(), 0);
    let off = ReadAdvice::new(0);
    assert!(!off.begin(true).random());
}

#[test]
fn normal_is_told_30_s_after_the_answer_one_vmm_per_10_ms() {
    let advice = ReadAdvice::new(1);
    let now = Instant::now();
    advice.answered(id(1), ApiClient::new("/a"), now);
    advice.answered(id(2), ApiClient::new("/b"), now);
    advice.answered(id(3), ApiClient::new("/c"), now);
    advice.forget(id(3));
    assert!(advice.next_due(now + Duration::from_secs(29)).is_none());
    let due = now + NORMAL_AFTER;
    assert_eq!(advice.next_due(due).unwrap().backend_id, id(1));
    assert!(advice.next_due(due + Duration::from_millis(5)).is_none());
    assert_eq!(
        advice.next_due(due + NORMAL_PACE).unwrap().backend_id,
        id(2)
    );
    assert_eq!(advice.waiting(), 0);
    assert!(advice.next_at().is_none());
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
