use std::time::Duration;

use super::*;

#[test]
fn a_success_decodes_and_an_empty_body_is_none() {
    let ok: ApiResult<Option<serde_json::Value>> = decode_answer(200, None, br#"{"a":1}"#);
    assert_eq!(ok.unwrap().unwrap()["a"], 1);
    let empty: ApiResult<Option<serde_json::Value>> = decode_answer(204, None, b"");
    assert_eq!(empty.unwrap(), None);
}

#[test]
fn a_refusal_reads_its_body_and_its_wait() {
    let body = br#"{"code":"capacity_unavailable","message":"full","retryable":true,"request_id":"0190e1f0-0000-7000-8000-000000000000","retry_after_ms":2500}"#;
    let e = decode_answer::<serde_json::Value>(503, None, body).unwrap_err();
    assert_eq!(e.requeue(), Duration::from_millis(2500));
    let ApiError::Refused {
        code, retryable, ..
    } = &e
    else {
        panic!("refused");
    };
    assert_eq!(*code, Some(ErrorCode::CapacityUnavailable));
    assert!(retryable);
    let header = decode_answer::<serde_json::Value>(429, Some(Duration::from_secs(3)), b"not json")
        .unwrap_err();
    assert_eq!(header.requeue(), Duration::from_secs(3));
}

#[test]
fn absence_and_the_default_wait() {
    let gone = decode_answer::<serde_json::Value>(410, None, b"{}").unwrap_err();
    assert!(gone.absent());
    assert_eq!(gone.requeue(), Duration::from_secs(10));
    assert_eq!(
        ApiError::Transport("x".to_owned()).requeue(),
        Duration::from_secs(10)
    );
}

#[test]
fn escape_keeps_unreserved_bytes() {
    assert_eq!(
        escape("agentrun.io/operator-key=k8s:u:1"),
        "agentrun.io%2Foperator-key%3Dk8s%3Au%3A1"
    );
}
