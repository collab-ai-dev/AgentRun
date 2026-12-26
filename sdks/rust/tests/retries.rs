//! Retries and error mapping against a local mock: which answers are retried, after how long,
//! with which key; how an error body becomes a typed error; an ambiguous create's attempts; an
//! operation's event stream.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::time::{Duration, Instant};

use agentrun_sdk::models::{
    CreateSandboxRequest, CreateSource, Operation, OperationKind, OperationState, Sandbox,
    boot_source,
};
use agentrun_sdk::{
    AmbiguousCreate, BodyCode, Client, DataPlaneCode, Error, ErrorExt, PublicCode, RetryPolicy,
    SandboxId, models,
};
use serde_json::json;
use support::{Counter, Mock, OPERATION, Reply, SANDBOX, error, ok, retry_after, status};

fn policy(attempts: u32) -> RetryPolicy {
    RetryPolicy {
        max_attempts: attempts,
        initial_backoff: Duration::from_millis(5),
        max_backoff: Duration::from_millis(20),
        max_retry_after: Duration::from_secs(5),
    }
}

fn client(mock: &Mock, attempts: u32) -> Client {
    Client::builder(mock.endpoint())
        .token("tenant-token")
        .retry_policy(policy(attempts))
        .build()
        .unwrap()
}

fn id() -> SandboxId {
    SandboxId::parse(SANDBOX).unwrap()
}

fn record(id: &str) -> serde_json::Value {
    serde_json::to_value(Sandbox {
        sandbox_id: id.to_string(),
        ..Sandbox::default()
    })
    .unwrap()
}

fn create_request() -> CreateSandboxRequest {
    CreateSandboxRequest::new(CreateSource::BootSource(models::BootSource::new(
        boot_source::Kind::Boot,
        "t0a1b2c3/base".to_string(),
    )))
}

#[tokio::test]
async fn a_retryable_answer_is_retried_with_the_same_key_and_request_id() {
    let calls = Counter::default();
    let counting = calls.clone();
    let mock = Mock::start(move |_| match counting.next() {
        1 => retry_after(503, "owner_unavailable", 20),
        2 => retry_after(429, "rate_limited", 20),
        _ => ok(record(SANDBOX)),
    })
    .await;
    let started = Instant::now();
    let deleted = client(&mock, 4).delete_sandbox(&id()).await.unwrap();
    assert_eq!(deleted.sandbox_id, SANDBOX);
    assert!(started.elapsed() >= Duration::from_millis(40));
    let requests = mock.requests();
    assert_eq!(requests.len(), 3);
    let keys: Vec<_> = requests
        .iter()
        .map(|r| r.header("idempotency-key").unwrap().to_string())
        .collect();
    assert!(keys.iter().all(|key| *key == keys[0]), "{keys:?}");
    let ids: Vec<_> = requests
        .iter()
        .map(|r| r.header("x-agentrun-request-id").unwrap().to_string())
        .collect();
    assert!(ids.iter().all(|id| *id == ids[0]), "{ids:?}");
}

#[tokio::test]
async fn the_retry_after_header_alone_is_honored() {
    let calls = Counter::default();
    let counting = calls.clone();
    let mock = Mock::start(move |_| match counting.next() {
        1 => Reply::Json {
            status: 503,
            headers: vec![("retry-after", "1".to_string())],
            body: json!({"code": "restoring", "message": "m", "retryable": true,
                "request_id": "r"}),
        },
        _ => ok(record(SANDBOX)),
    })
    .await;
    let started = Instant::now();
    client(&mock, 2).get_sandbox(&id()).await.unwrap();
    assert!(started.elapsed() >= Duration::from_secs(1));
    assert_eq!(calls.get(), 2);
}

#[tokio::test]
async fn an_answer_that_is_not_retryable_is_returned_at_once_with_its_body() {
    let mock = Mock::start(|_| error(409, "lifecycle_conflict", false)).await;
    let error = client(&mock, 4).delete_sandbox(&id()).await.unwrap_err();
    assert_eq!(mock.requests().len(), 1);
    assert_eq!(error.status(), Some(409));
    assert_eq!(error.public_code(), Some(PublicCode::LifecycleConflict));
    assert_eq!(error.body().unwrap().message, "mock lifecycle_conflict");
    assert_eq!(error.request_id(), Some("0190a5b2c3d47e8f9a0b1c2d3e4f5a6b"));
    assert!(!error.is_retryable());
}

#[tokio::test]
async fn every_public_code_maps_to_its_typed_error() {
    for (status, code, retryable) in [
        (400, PublicCode::InvalidRequest, false),
        (400, PublicCode::UnsupportedCombination, false),
        (401, PublicCode::Unauthenticated, false),
        (403, PublicCode::Forbidden, false),
        (404, PublicCode::NotFound, false),
        (409, PublicCode::IdempotencyConflict, false),
        (409, PublicCode::ExplicitResumeRequired, false),
        (410, PublicCode::Gone, false),
        (422, PublicCode::SandboxNotReady, false),
        (500, PublicCode::Internal, false),
        (500, PublicCode::OperationOutcomeAmbiguous, false),
    ] {
        let mock = Mock::start(move |_| error(status, code.as_str(), retryable)).await;
        let error = client(&mock, 3).get_sandbox(&id()).await.unwrap_err();
        assert_eq!(error.public_code(), Some(code), "{error:?}");
        assert_eq!(error.status(), Some(status));
        assert_eq!(error.http_status().0, status);
        assert_eq!(mock.requests().len(), 1, "{code:?} is not retried");
    }
}

#[tokio::test]
async fn an_advised_wait_past_the_client_s_bound_is_returned() {
    let mock = Mock::start(|_| retry_after(429, "quota_exceeded", 60_000)).await;
    let error = client(&mock, 4).get_sandbox(&id()).await.unwrap_err();
    assert_eq!(mock.requests().len(), 1);
    assert_eq!(error.public_code(), Some(PublicCode::QuotaExceeded));
    assert_eq!(error.retry_after(), Some(Duration::from_secs(60)));
    assert!(error.is_retryable());
}

#[tokio::test]
async fn the_last_attempt_returns_the_last_error() {
    let mock = Mock::start(|_| retry_after(503, "capacity_unavailable", 1)).await;
    let error = client(&mock, 3).get_sandbox(&id()).await.unwrap_err();
    assert_eq!(mock.requests().len(), 3);
    assert_eq!(error.public_code(), Some(PublicCode::CapacityUnavailable));
}

#[tokio::test]
async fn a_create_is_retried_only_where_the_server_says_so() {
    let calls = Counter::default();
    let counting = calls.clone();
    let mock = Mock::start(move |_| match counting.next() {
        1 => retry_after(503, "capacity_unavailable", 5),
        _ => status(201, record(SANDBOX)),
    })
    .await;
    let created = client(&mock, 3)
        .create_sandbox(&create_request())
        .await
        .unwrap();
    assert_eq!(created.sandbox_id, SANDBOX);
    assert_eq!(calls.get(), 2);
    assert!(
        mock.requests()
            .iter()
            .all(|r| r.header("idempotency-key").is_none())
    );
}

#[tokio::test]
async fn a_create_that_may_have_been_sent_is_never_repeated() {
    let mock = Mock::start(|_| Reply::Hangup).await;
    let error = client(&mock, 4)
        .create_sandbox(&create_request())
        .await
        .unwrap_err();
    assert!(matches!(error, Error::Transport { .. }), "{error:?}");
    assert_eq!(mock.requests().len(), 1);
    assert!(error.is_retryable());

    let mock = Mock::start(|_| Reply::Text {
        status: 502,
        body: "<html>bad gateway</html>",
    })
    .await;
    let error = client(&mock, 4)
        .create_sandbox(&create_request())
        .await
        .unwrap_err();
    assert!(
        matches!(error, Error::UnexpectedAnswer { status: 502, .. }),
        "{error:?}"
    );
    assert_eq!(mock.requests().len(), 1);
}

#[tokio::test]
async fn a_safe_call_is_repeated_after_a_hangup_or_a_gateway_s_answer() {
    let calls = Counter::default();
    let counting = calls.clone();
    let mock = Mock::start(move |_| match counting.next() {
        1 => Reply::Hangup,
        2 => Reply::Text {
            status: 502,
            body: "bad gateway",
        },
        _ => ok(record(SANDBOX)),
    })
    .await;
    client(&mock, 4).get_sandbox(&id()).await.unwrap();
    assert_eq!(calls.get(), 3);
}

#[tokio::test]
async fn a_refused_connection_is_a_retryable_transport_error() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    drop(listener);
    let client = Client::builder(format!("http://{address}"))
        .retry_policy(policy(2))
        .build()
        .unwrap();
    let error = client.create_sandbox(&create_request()).await.unwrap_err();
    assert!(matches!(error, Error::Transport { .. }), "{error:?}");
    assert!(error.is_retryable());
}

#[tokio::test]
async fn an_ambiguous_create_deletes_its_attempts() {
    const FIRST: &str = "ar1-t0a1b2c3-0000000000000000000000003-n0000001";
    const SECOND: &str = "ar1-t0a1b2c3-0000000000000000000000004-n0000002";
    let mock = Mock::start(|request| match request.method.as_str() {
        "POST" => Reply::Json {
            status: 500,
            headers: Vec::new(),
            body: json!({"code": "create_outcome_ambiguous", "message": "unknown",
                "retryable": false, "request_id": "r", "sandbox_ids": [FIRST, SECOND, "junk"]}),
        },
        _ if request.path.ends_with(FIRST) => ok(record(FIRST)),
        _ => error(404, "not_found", false),
    })
    .await;
    let error = client(&mock, 3)
        .create_sandbox(&create_request())
        .await
        .unwrap_err();
    let Error::CreateAmbiguous {
        deleted, remaining, ..
    } = &error
    else {
        panic!("{error:?}");
    };
    assert_eq!(deleted, &vec![FIRST.to_string(), SECOND.to_string()]);
    assert_eq!(remaining, &vec!["junk".to_string()]);
    assert_eq!(
        error.public_code(),
        Some(PublicCode::CreateOutcomeAmbiguous)
    );
    let deletes: Vec<_> = mock
        .requests()
        .into_iter()
        .filter(|r| r.method == "DELETE")
        .collect();
    assert_eq!(deletes.len(), 2);
    assert!(
        deletes
            .iter()
            .all(|r| r.header("idempotency-key").is_some())
    );
}

#[tokio::test]
async fn an_ambiguous_create_keeps_its_attempts_when_asked() {
    let mock = Mock::start(|_| Reply::Json {
        status: 500,
        headers: Vec::new(),
        body: json!({"code": "create_outcome_ambiguous", "message": "unknown",
            "retryable": false, "request_id": "r", "sandbox_ids": [SANDBOX]}),
    })
    .await;
    let client = Client::builder(mock.endpoint())
        .ambiguous_create(AmbiguousCreate::Keep)
        .build()
        .unwrap();
    let error = client.create_sandbox(&create_request()).await.unwrap_err();
    let Error::CreateAmbiguous {
        deleted, remaining, ..
    } = &error
    else {
        panic!("{error:?}");
    };
    assert!(deleted.is_empty());
    assert_eq!(remaining, &vec![SANDBOX.to_string()]);
    assert_eq!(mock.requests().len(), 1);
}

#[tokio::test]
async fn a_failed_create_lists_its_attempts_in_its_body() {
    let mock = Mock::start(|_| Reply::Json {
        status: 422,
        headers: Vec::new(),
        body: json!({"code": "sandbox_not_ready", "message": "probe failed",
            "retryable": false, "request_id": "r", "sandbox_ids": [SANDBOX]}),
    })
    .await;
    let error = client(&mock, 3)
        .create_sandbox(&create_request())
        .await
        .unwrap_err();
    assert_eq!(error.public_code(), Some(PublicCode::SandboxNotReady));
    assert_eq!(
        error.body().unwrap().sandbox_ids,
        Some(vec![SANDBOX.to_string()])
    );
    assert_eq!(mock.requests().len(), 1);
}

#[tokio::test]
async fn a_data_plane_code_in_an_api_answer_is_kept() {
    let mock = Mock::start(|_| error(429, "connection_limit", false)).await;
    let error = client(&mock, 3).get_sandbox(&id()).await.unwrap_err();
    assert_eq!(
        error.code(),
        Some(BodyCode::DataPlane(DataPlaneCode::ConnectionLimit))
    );
}

#[tokio::test]
async fn an_undeclared_success_or_an_undecodable_body_is_an_error() {
    let mock = Mock::start(|_| status(204, json!({}))).await;
    let error = client(&mock, 3).get_sandbox(&id()).await.unwrap_err();
    assert!(
        matches!(error, Error::UnexpectedAnswer { status: 204, .. }),
        "{error:?}"
    );
    let mock = Mock::start(|_| ok(json!({"sandbox_id": 5}))).await;
    let error = client(&mock, 3).get_sandbox(&id()).await.unwrap_err();
    assert!(
        matches!(
            error,
            Error::Decode {
                what: "Sandbox",
                ..
            }
        ),
        "{error:?}"
    );
    assert_eq!(mock.requests().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn an_attempt_past_the_request_timeout_is_a_timeout() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    // Accepts and never answers.
    tokio::spawn(async move {
        let mut held = Vec::new();
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            held.push(stream);
        }
    });
    let client = Client::builder(format!("http://{address}"))
        .retry_policy(RetryPolicy::NONE)
        .request_timeout(Duration::from_secs(2))
        .build()
        .unwrap();
    let error = client.get_sandbox(&id()).await.unwrap_err();
    assert!(matches!(error, Error::Timeout { .. }), "{error:?}");
}

fn operation(state: OperationState, revision: u64) -> Operation {
    Operation {
        operation_id: OPERATION.to_owned(),
        kind: OperationKind::Pause,
        state,
        revision,
        ..Operation::default()
    }
}

#[tokio::test]
async fn an_operation_s_events_are_its_snapshots() {
    let first = serde_json::to_string(&operation(OperationState::Running, 3)).unwrap();
    let second = serde_json::to_string(&operation(OperationState::Succeeded, 4)).unwrap();
    let body = format!(
        ": keep-alive\n\nevent: operation\nid: 3\ndata: {first}\n\n\
         event: operation\nid: 4\ndata: {second}\n\nevent: future_kind\ndata: x\n\n"
    );
    let mock = Mock::start(move |_| Reply::Typed {
        status: 200,
        content_type: "text/event-stream",
        body: body.clone(),
    })
    .await;
    let id = OPERATION;
    let mut events = client(&mock, 3)
        .operation_events(id, Some(2))
        .await
        .unwrap();
    let snapshot = events.next().await.unwrap().unwrap();
    assert_eq!(snapshot.revision, 3);
    assert_eq!(events.last_event_id(), Some(3));
    let snapshot = events.next().await.unwrap().unwrap();
    assert_eq!(snapshot.state, OperationState::Succeeded);
    assert!(agentrun_sdk::is_terminal(snapshot.state));
    assert!(events.next().await.is_none());
    assert_eq!(events.last_event_id(), Some(4));
    let recorded = mock.only();
    assert_eq!(
        recorded.target,
        format!("/v1/operations/{OPERATION}/events")
    );
    assert_eq!(recorded.header("last-event-id"), Some("2"));
    assert_eq!(recorded.header("accept"), Some("text/event-stream"));
}

#[tokio::test]
async fn the_events_of_an_operation_whose_end_is_known_are_none() {
    let mock = Mock::start(|_| Reply::Typed {
        status: 204,
        content_type: "text/event-stream",
        body: String::new(),
    })
    .await;
    let mut events = client(&mock, 3)
        .operation_events(OPERATION, Some(4))
        .await
        .unwrap();
    assert!(events.next().await.is_none());
}

#[tokio::test]
async fn a_last_event_id_ahead_of_the_operation_is_a_revision_gap_answer() {
    let mock = Mock::start(|_| error(409, "revision_gap", false)).await;
    let id = OPERATION;
    let error = client(&mock, 3)
        .operation_events(id, Some(99))
        .await
        .unwrap_err();
    assert_eq!(error.public_code(), Some(PublicCode::RevisionGap));
}

#[tokio::test]
async fn an_event_that_does_not_decode_ends_the_stream_with_an_error() {
    let mock = Mock::start(|_| Reply::Typed {
        status: 200,
        content_type: "text/event-stream",
        body: "event: operation\ndata: {\"nope\": 1}\n\n".to_string(),
    })
    .await;
    let id = OPERATION;
    let mut events = client(&mock, 3).operation_events(id, None).await.unwrap();
    assert!(matches!(
        events.next().await,
        Some(Err(Error::Decode { .. }))
    ));
    assert!(events.next().await.is_none());
}
