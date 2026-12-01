use agentrun_error::{BodyCode, PublicCode};

use super::*;

#[test]
fn an_error_body_becomes_a_typed_api_error() {
    let mut headers = HeaderMap::new();
    headers.insert(http::header::RETRY_AFTER, HeaderValue::from_static("2"));
    let body = br#"{"code":"rate_limited","message":"slow down","retryable":true,
        "request_id":"0190a5b2c3d47e8f9a0b1c2d3e4f5a6b","extra_field":1}"#;
    let error = answer_error(429, &headers, body);
    assert_eq!(error.status(), Some(429));
    assert_eq!(
        error.code(),
        Some(BodyCode::Public(PublicCode::RateLimited))
    );
    assert_eq!(
        agentrun_error::ErrorExt::retry_after(&error),
        Some(Duration::from_secs(2))
    );
    assert_eq!(error.body().unwrap().message, "slow down");
}

#[test]
fn an_answer_without_an_error_body_keeps_a_bounded_text() {
    let error = answer_error(502, &HeaderMap::new(), "é".repeat(400).as_bytes());
    let Error::UnexpectedAnswer { status, text, .. } = &error else {
        panic!("{error:?}");
    };
    assert_eq!(*status, 502);
    assert!(text.len() <= 512 && text.chars().all(|c| c == 'é'));
    let error = answer_error(404, &HeaderMap::new(), br#"{"code":"no_such_code"}"#);
    assert!(matches!(error, Error::UnexpectedAnswer { .. }));
}

#[test]
fn a_fresh_key_is_a_valid_unique_key() {
    let a = fresh_key().unwrap();
    let b = fresh_key().unwrap();
    assert_ne!(a, b);
    assert!(a.as_str().starts_with("sdk-"));
    assert_eq!(a.as_str().len(), 36);
}

#[tokio::test]
async fn the_builder_refuses_what_cannot_be_sent() {
    let error = Client::builder("ftp://x").build().unwrap_err();
    assert!(matches!(error, Error::InvalidEndpoint { .. }));
    let error = Client::builder("http://x")
        .token("bad\ntoken")
        .build()
        .unwrap_err();
    assert!(matches!(
        error,
        Error::InvalidArgument { what: "token", .. }
    ));
    let error = Client::builder("http://x").token("  ").build().unwrap_err();
    assert!(matches!(
        error,
        Error::InvalidArgument { what: "token", .. }
    ));
    let error = Client::builder("http://x")
        .retry_policy(RetryPolicy {
            max_attempts: 0,
            ..RetryPolicy::default()
        })
        .build()
        .unwrap_err();
    assert!(matches!(error, Error::InvalidArgument { .. }));
    let error = Client::builder("http://x")
        .root_certificates_pem(b"nothing")
        .unwrap_err();
    assert!(matches!(error, Error::Tls { .. }));
}

#[tokio::test]
async fn debug_never_prints_the_token() {
    let builder = Client::builder("http://127.0.0.1:1").token("s3cret-token");
    assert!(!format!("{builder:?}").contains("s3cret"));
    let client = builder.build().unwrap();
    let text = format!("{client:?}");
    assert!(!text.contains("s3cret"), "{text}");
    assert!(text.contains("<redacted>"), "{text}");
    assert_eq!(client.endpoint().to_string(), "http://127.0.0.1:1");
}

#[tokio::test]
async fn a_named_key_replaces_the_fresh_one() {
    let client = Client::builder("http://127.0.0.1:1").build().unwrap();
    let fresh = client.mutation_key().unwrap();
    assert!(fresh.as_str().starts_with("sdk-"));
    let key = IdempotencyKey::parse("mine-1").unwrap();
    let keyed = client.with_idempotency_key(key.clone());
    assert_eq!(keyed.mutation_key().unwrap(), key);
    let call = keyed
        .keyed(Method::DELETE, "/v1/x".to_string(), &[200])
        .unwrap();
    assert_eq!(call.key, Some(key));
    assert_eq!(call.replay, Replay::Safe);
    let call = client.call(Method::GET, "/v1/x".to_string(), &[200]);
    assert!(call.key.is_none());
}

#[tokio::test]
async fn a_request_carries_every_header_the_contract_names() {
    let client = Client::builder("https://api.example.com/p")
        .token("t0k")
        .user_agent("test-agent/1")
        .build()
        .unwrap();
    let mut call = client
        .keyed(Method::POST, "/v1/sandboxes/x:pause".to_string(), &[200])
        .unwrap();
    call.query = "a=1".to_string();
    call.last_event_id = Some(7);
    let call = Client::json_body(call, &serde_json::json!({"kind": "memory"})).unwrap();
    let request_id = RequestId::new_v7();
    let request = client.request(&call, &request_id).unwrap();
    assert_eq!(request.method(), Method::POST);
    assert_eq!(
        request.uri().to_string(),
        "https://api.example.com/p/v1/sandboxes/x:pause?a=1"
    );
    let headers = request.headers();
    assert_eq!(headers[AUTHORIZATION], "Bearer t0k");
    assert!(headers[AUTHORIZATION].is_sensitive());
    assert_eq!(headers[USER_AGENT], "test-agent/1");
    assert_eq!(headers[REQUEST_ID_HEADER], request_id.to_string());
    assert_eq!(
        headers[IDEMPOTENCY_KEY_HEADER],
        call.key.as_ref().unwrap().as_str()
    );
    assert_eq!(headers[CONTENT_TYPE], "application/json");
    assert_eq!(headers[ACCEPT], "application/json");
    assert_eq!(headers["last-event-id"], "7");
}
