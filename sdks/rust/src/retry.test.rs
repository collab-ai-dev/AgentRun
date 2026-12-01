use http::HeaderValue;

use super::*;

fn body(retryable: bool, retry_after_ms: Option<u64>) -> ErrorBody {
    let mut value = serde_json::json!({
        "code": if retryable { "capacity_unavailable" } else { "invalid_request" },
        "message": "m",
        "retryable": retryable,
        "request_id": "r",
    });
    if let Some(ms) = retry_after_ms {
        value["retry_after_ms"] = ms.into();
    }
    serde_json::from_value(value).unwrap()
}

fn policy() -> RetryPolicy {
    RetryPolicy {
        max_attempts: 4,
        initial_backoff: Duration::from_millis(100),
        max_backoff: Duration::from_millis(1000),
        max_retry_after: Duration::from_secs(10),
    }
}

#[test]
fn backoff_doubles_up_to_its_maximum() {
    let policy = policy();
    assert_eq!(policy.backoff(1), Duration::from_millis(100));
    assert_eq!(policy.backoff(2), Duration::from_millis(200));
    assert_eq!(policy.backoff(3), Duration::from_millis(400));
    assert_eq!(policy.backoff(4), Duration::from_millis(800));
    assert_eq!(policy.backoff(5), Duration::from_millis(1000));
    assert_eq!(policy.backoff(64), Duration::from_millis(1000));
    assert_eq!(RetryPolicy::NONE.max_attempts, 1);
    assert_eq!(RetryPolicy::default().max_attempts, 4);
}

#[test]
fn jitter_stays_in_the_upper_half_of_the_backoff() {
    let policy = policy();
    for random in [0, 1, 7, 49_999, 50_000, u64::MAX] {
        let wait = jittered(&policy, 1, random);
        assert!(
            wait >= Duration::from_millis(50) && wait <= Duration::from_millis(100),
            "{wait:?}"
        );
    }
}

#[test]
fn a_retryable_answer_waits_what_it_advises() {
    let body = body(true, Some(1500));
    let verdict = judge(
        &policy(),
        Replay::Unsent,
        1,
        Failure::Answer {
            status: 503,
            body: Some(&body),
            retry_after: Some(Duration::from_millis(1500)),
        },
        0,
    );
    assert_eq!(verdict, Verdict::Retry(Duration::from_millis(1500)));
}

#[test]
fn a_retryable_answer_without_advice_backs_off() {
    let body = body(true, None);
    let verdict = judge(
        &policy(),
        Replay::Safe,
        2,
        Failure::Answer {
            status: 503,
            body: Some(&body),
            retry_after: None,
        },
        0,
    );
    assert_eq!(verdict, Verdict::Retry(Duration::from_millis(100)));
}

#[test]
fn an_advised_wait_past_the_bound_returns_the_error() {
    let body = body(true, None);
    let verdict = judge(
        &policy(),
        Replay::Safe,
        1,
        Failure::Answer {
            status: 429,
            body: Some(&body),
            retry_after: Some(Duration::from_secs(11)),
        },
        0,
    );
    assert_eq!(verdict, Verdict::Stop);
}

#[test]
fn an_answer_that_is_not_retryable_is_never_retried() {
    let body = body(false, None);
    let verdict = judge(
        &policy(),
        Replay::Safe,
        1,
        Failure::Answer {
            status: 400,
            body: Some(&body),
            retry_after: None,
        },
        0,
    );
    assert_eq!(verdict, Verdict::Stop);
}

#[test]
fn an_answer_without_a_body_is_retried_only_where_it_is_passing() {
    let answer = |status| Failure::Answer {
        status,
        body: None,
        retry_after: None,
    };
    assert!(matches!(
        judge(&policy(), Replay::Safe, 1, answer(503), 0),
        Verdict::Retry(_)
    ));
    assert!(matches!(
        judge(&policy(), Replay::Safe, 1, answer(429), 0),
        Verdict::Retry(_)
    ));
    assert!(matches!(
        judge(&policy(), Replay::Unsent, 1, answer(429), 0),
        Verdict::Retry(_)
    ));
    assert_eq!(
        judge(&policy(), Replay::Unsent, 1, answer(502), 0),
        Verdict::Stop
    );
    assert_eq!(
        judge(&policy(), Replay::Safe, 1, answer(500), 0),
        Verdict::Stop
    );
    assert_eq!(
        judge(&policy(), Replay::Safe, 1, answer(404), 0),
        Verdict::Stop
    );
}

#[test]
fn a_failure_before_sending_is_retried_for_every_call() {
    assert!(matches!(
        judge(&policy(), Replay::Unsent, 1, Failure::Connect, 0),
        Verdict::Retry(_)
    ));
    assert!(matches!(
        judge(&policy(), Replay::Safe, 3, Failure::Connect, 0),
        Verdict::Retry(_)
    ));
}

#[test]
fn a_failure_after_sending_is_retried_only_where_a_repeat_is_safe() {
    assert!(matches!(
        judge(&policy(), Replay::Safe, 1, Failure::Sent, 0),
        Verdict::Retry(_)
    ));
    assert_eq!(
        judge(&policy(), Replay::Unsent, 1, Failure::Sent, 0),
        Verdict::Stop
    );
}

#[test]
fn the_last_attempt_stops() {
    assert_eq!(
        judge(&policy(), Replay::Safe, 4, Failure::Connect, 0),
        Verdict::Stop
    );
    assert_eq!(
        judge(&RetryPolicy::NONE, Replay::Safe, 1, Failure::Connect, 0),
        Verdict::Stop
    );
}

#[test]
fn the_body_s_milliseconds_win_over_the_header_s_seconds() {
    let mut headers = HeaderMap::new();
    headers.insert(http::header::RETRY_AFTER, HeaderValue::from_static("3"));
    let precise = body(true, Some(250));
    assert_eq!(
        advised_wait(Some(&precise), &headers),
        Some(Duration::from_millis(250))
    );
    let plain = body(true, None);
    assert_eq!(
        advised_wait(Some(&plain), &headers),
        Some(Duration::from_secs(3))
    );
    assert_eq!(advised_wait(None, &headers), Some(Duration::from_secs(3)));
    headers.insert(
        http::header::RETRY_AFTER,
        HeaderValue::from_static("Wed, 21 Oct 2015 07:28:00 GMT"),
    );
    assert_eq!(advised_wait(None, &headers), None);
    assert_eq!(advised_wait(None, &HeaderMap::new()), None);
}
