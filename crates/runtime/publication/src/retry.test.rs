use std::time::Duration;

use super::*;

#[test]
fn a_retryable_failure_waits_fifteen_seconds_jittered_by_half() {
    let policy = RetryPolicy::default();
    assert_eq!(
        policy.after(FailureClass::Retryable, 0.0),
        Some(Duration::from_millis(7_500))
    );
    assert_eq!(
        policy.after(FailureClass::Retryable, 0.5),
        Some(Duration::from_secs(15))
    );
    let most = policy.after(FailureClass::Retryable, 0.999_999).unwrap();
    assert!(most < Duration::from_millis(22_500), "{most:?}");
}

#[test]
fn a_blocked_job_is_asked_again_and_a_terminal_one_never() {
    let policy = RetryPolicy::default();
    assert_eq!(
        policy.after(FailureClass::Blocked, 0.3),
        Some(Duration::from_secs(300))
    );
    assert_eq!(policy.after(FailureClass::Terminal, 0.3), None);
}

#[test]
fn a_policy_waits_at_least_a_second() {
    let policy = RetryPolicy::new(Duration::ZERO, Duration::ZERO);
    assert_eq!(policy.retry_after, Duration::from_secs(1));
    assert_eq!(policy.reprobe_after, Duration::from_secs(1));
}

#[test]
fn jitter_draws_spread_over_the_unit_interval() {
    let mut jitter = Jitter::new();
    let draws: Vec<f64> = (0..1_000).map(|_| jitter.draw()).collect();
    assert!(draws.iter().all(|d| (0.0..1.0).contains(d)));
    let low = draws.iter().filter(|d| **d < 0.5).count();
    assert!((350..650).contains(&low), "{low} of 1,000 below one half");
    let mut sorted = draws.clone();
    sorted.sort_by(f64::total_cmp);
    sorted.dedup();
    assert!(sorted.len() > 990, "draws repeat");
}

#[test]
fn two_sources_draw_apart() {
    let a: Vec<f64> = {
        let mut j = Jitter::new();
        (0..8).map(|_| j.draw()).collect()
    };
    let b: Vec<f64> = {
        let mut j = Jitter::new();
        (0..8).map(|_| j.draw()).collect()
    };
    assert_ne!(a, b);
}
