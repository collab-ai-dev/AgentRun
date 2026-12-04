use super::*;

#[test]
fn each_reason_is_set_and_cleared_by_itself() {
    let fence = AdmissionFence::new();
    assert!(!fence.is_closed());
    assert!(fence.close(FenceReason::Recovering));
    assert!(!fence.close(FenceReason::Recovering), "already set");
    fence.close(FenceReason::Drain);
    assert_eq!(
        fence.reasons(),
        vec![FenceReason::Drain, FenceReason::Recovering]
    );
    assert!(fence.clear(FenceReason::Recovering));
    assert!(fence.is_closed(), "the drain stays");
    assert!(fence.has(FenceReason::Drain));
    assert!(!fence.clear(FenceReason::Unaccounted), "never set");
    fence.set(FenceReason::Drain, false);
    assert!(!fence.is_closed());
}

#[test]
fn every_reason_has_its_text() {
    let texts: Vec<_> = FenceReason::ALL.iter().map(|r| r.as_str()).collect();
    assert_eq!(
        texts,
        [
            "drain",
            "unreserved",
            "recovering",
            "unaccounted",
            "store_degraded",
            "tag_conflict"
        ]
    );
    assert_eq!(DrainProgress::Empty.as_str(), "empty");
}
