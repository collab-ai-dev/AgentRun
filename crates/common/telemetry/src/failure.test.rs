use super::*;

#[test]
fn a_failure_is_logged_first_then_reminded_then_recovered() {
    let tracker = FailureTracker::new("node watch", Duration::from_secs(60));
    let t0 = Instant::now();
    assert!(!tracker.failing());
    assert_eq!(tracker.note_failure(t0), FailureNote::First);
    assert!(tracker.failing());
    assert_eq!(
        tracker.note_failure(t0 + Duration::from_secs(1)),
        FailureNote::Quiet
    );
    assert_eq!(
        tracker.note_failure(t0 + Duration::from_secs(60)),
        FailureNote::Reminder {
            failures: 3,
            lasted: Duration::from_secs(60),
        }
    );
    assert_eq!(
        tracker.note_failure(t0 + Duration::from_secs(90)),
        FailureNote::Quiet
    );
    assert_eq!(
        tracker.note_failure(t0 + Duration::from_secs(120)),
        FailureNote::Reminder {
            failures: 5,
            lasted: Duration::from_secs(120),
        }
    );
    assert_eq!(
        tracker.note_success(t0 + Duration::from_secs(125)),
        Some(Recovery {
            failures: 5,
            lasted: Duration::from_secs(125),
        })
    );
    assert!(!tracker.failing());
    assert_eq!(tracker.note_success(t0 + Duration::from_secs(126)), None);
    // A new incident starts over.
    assert_eq!(
        tracker.note_failure(t0 + Duration::from_secs(127)),
        FailureNote::First
    );
}

#[test]
fn the_logging_helpers_keep_the_same_state() {
    let tracker = FailureTracker::new("policy refresh", Duration::from_secs(3600));
    tracker.failure(&"connection refused");
    tracker.failure(&"connection refused");
    assert!(tracker.failing());
    tracker.success();
    assert!(!tracker.failing());
    assert!(format!("{tracker:?}").contains("policy refresh"));
}

#[test]
fn a_repeated_error_logs_once_an_interval_with_the_count_held_back() {
    let rate = LogRate::new(Duration::from_secs(10));
    let t0 = Instant::now();
    assert_eq!(rate.admit(t0), Some(0));
    assert_eq!(rate.admit(t0 + Duration::from_secs(1)), None);
    assert_eq!(rate.admit(t0 + Duration::from_secs(9)), None);
    assert_eq!(rate.admit(t0 + Duration::from_secs(10)), Some(2));
    assert_eq!(rate.admit(t0 + Duration::from_secs(25)), Some(0));
    assert!(format!("{rate:?}").contains("interval"));
}
