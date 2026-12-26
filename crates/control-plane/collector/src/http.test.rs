use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use agentrun_internal_api::models::{ObjectReachAnswer, ObjectReachQuery};
use agentrun_tls::AddressRule;
use axum::Router;
use axum::body::Bytes;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post};
use http::Method;
use parking_lot::Mutex;

use super::*;
use crate::error::CallError;

async fn serve(router: Router) -> SocketAddr {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });
    address
}

#[derive(Default)]
struct Seen {
    authorization: Option<String>,
    content_type: Option<String>,
    body: Vec<u8>,
}

fn at(origin: &str, path: &'static str) -> InternalUrl {
    agentrun_internal_api::path::InternalPath::new(path).at(origin)
}

#[tokio::test]
async fn a_call_sends_its_token_and_body_and_decodes_the_answer() {
    let seen = Arc::new(Mutex::new(Seen::default()));
    let kept = Arc::clone(&seen);
    let router = Router::new().route(
        "/reach",
        post(move |headers: HeaderMap, body: Bytes| {
            let kept = Arc::clone(&kept);
            async move {
                let mut seen = kept.lock();
                seen.authorization = headers
                    .get("authorization")
                    .and_then(|v| v.to_str().ok())
                    .map(str::to_owned);
                seen.content_type = headers
                    .get("content-type")
                    .and_then(|v| v.to_str().ok())
                    .map(str::to_owned);
                seen.body = body.to_vec();
                r#"{"reached":["blobs/sha256:0101010101010101010101010101010101010101010101010101010101010101"]}"#
            }
        }),
    );
    let address = serve(router).await;
    let caller = HttpCaller::new(None, Duration::from_secs(5));
    let key = format!("blobs/sha256:{}", "01".repeat(32));
    let answer: ObjectReachAnswer = caller
        .call(
            "a reach question",
            Method::POST,
            &at(&format!("http://{address}"), "/reach"),
            "secret-token",
            Some(&ObjectReachQuery::new(vec![key.clone()])),
        )
        .await
        .unwrap();
    assert_eq!(answer.reached, vec![key.clone()]);
    let seen = seen.lock();
    assert_eq!(seen.authorization.as_deref(), Some("Bearer secret-token"));
    assert_eq!(seen.content_type.as_deref(), Some("application/json"));
    let sent: serde_json::Value = serde_json::from_slice(&seen.body).unwrap();
    assert_eq!(sent, serde_json::json!({"keys": [key]}));
}

#[tokio::test]
async fn a_refusal_carries_its_internal_code() {
    let router = Router::new().route(
        "/x",
        get(|| async {
            (
                StatusCode::CONFLICT,
                r#"{"code":"lifecycle_conflict","message":"fence 3 is not current","retryable":false,"request_id":"0190d0d0000070008000000000000000"}"#,
            )
        }),
    );
    let address = serve(router).await;
    let caller = HttpCaller::new(None, Duration::from_secs(5));
    let error = caller
        .call::<ObjectReachAnswer, ()>(
            "a read",
            Method::GET,
            &at(&format!("http://{address}"), "/x"),
            "t",
            None,
        )
        .await
        .unwrap_err();
    assert_eq!(error.refusal_code(), Some("lifecycle_conflict"));
    let CallError::Refused {
        status, message, ..
    } = &error
    else {
        panic!("{error:?}");
    };
    assert_eq!(*status, 409);
    assert!(message.contains("fence 3"));
}

#[tokio::test]
async fn an_error_without_a_body_keeps_its_status() {
    let router = Router::new().route(
        "/x",
        get(|| async { (StatusCode::BAD_GATEWAY, "upstream") }),
    );
    let address = serve(router).await;
    let caller = HttpCaller::new(None, Duration::from_secs(5));
    let error = caller
        .call_empty(
            "a release",
            Method::GET,
            &at(&format!("http://{address}"), "/x"),
            "t",
        )
        .await
        .unwrap_err();
    assert!(
        matches!(error, CallError::Status { status: 502, .. }),
        "{error:?}"
    );
}

#[tokio::test]
async fn an_answer_that_breaks_its_schema_is_refused() {
    let router = Router::new().route("/x", get(|| async { r#"{"reached":[1]}"# }));
    let address = serve(router).await;
    let caller = HttpCaller::new(None, Duration::from_secs(5));
    let error = caller
        .call::<ObjectReachAnswer, ()>(
            "a read",
            Method::GET,
            &at(&format!("http://{address}"), "/x"),
            "t",
            None,
        )
        .await
        .unwrap_err();
    assert!(matches!(error, CallError::Decode { .. }), "{error:?}");
}

#[tokio::test]
async fn a_silent_peer_times_out() {
    let router = Router::new().route(
        "/x",
        axum::routing::delete(|| async {
            tokio::time::sleep(Duration::from_secs(5)).await;
            "{}"
        }),
    );
    let address = serve(router).await;
    let caller = HttpCaller::new(None, Duration::from_millis(200));
    assert_eq!(caller.timeout(), Duration::from_millis(200));
    let error = caller
        .call_empty(
            "a release",
            Method::DELETE,
            &at(&format!("http://{address}"), "/x"),
            "t",
        )
        .await
        .unwrap_err();
    assert!(matches!(error, CallError::TimedOut { .. }), "{error:?}");
}

#[tokio::test]
async fn a_peer_that_refuses_connections_is_a_send_failure() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    drop(listener);
    let caller = HttpCaller::new(None, Duration::from_secs(2));
    let error = caller
        .call_empty(
            "a release",
            Method::DELETE,
            &at(&format!("http://{address}"), "/x"),
            "t",
        )
        .await
        .unwrap_err();
    assert!(matches!(error, CallError::Send { .. }), "{error:?}");
}

/// A node says itself where it is, and its token goes there.
#[tokio::test]
async fn a_node_where_none_may_be_hears_nothing() {
    let asked = Arc::new(Mutex::new(0));
    let counted = Arc::clone(&asked);
    let answer = move || {
        *counted.lock() += 1;
        async { StatusCode::NO_CONTENT }
    };
    let router = Router::new().route("/x", axum::routing::delete(answer));
    let port = serve(router).await.port();
    let call = async |rule: AddressRule, host: &str| {
        let nodes = Arc::new(StatedNodes::new(Arc::new(rule), false));
        let caller = HttpCaller::to_nodes(None, nodes, Duration::from_secs(5));
        let to = at(&format!("http://{host}:{port}"), "/x");
        caller
            .call_empty("a release", Method::DELETE, &to, "t")
            .await
    };
    for host in ["127.0.0.1", "localhost"] {
        let refused = call(AddressRule::default(), host).await.unwrap_err();
        assert!(matches!(refused, CallError::Send { .. }), "{refused:?}");
        assert_eq!(*asked.lock(), 0, "{host}");
    }
    let own_host = AddressRule {
        own_host: true,
        ..AddressRule::default()
    };
    call(own_host, "localhost").await.unwrap();
    assert_eq!(*asked.lock(), 1);
}

#[tokio::test]
async fn an_https_peer_needs_an_identity_and_a_url_needs_a_scheme() {
    let caller = HttpCaller::new(None, Duration::from_secs(1));
    let error = caller
        .call_empty(
            "a release",
            Method::DELETE,
            &at("https://node.cell:7001", "/x"),
            "t",
        )
        .await
        .unwrap_err();
    assert!(matches!(error, CallError::NoIdentity { .. }), "{error:?}");
    let error = caller
        .call_empty(
            "a release",
            Method::DELETE,
            &at("node.cell:7001", "/x"),
            "t",
        )
        .await
        .unwrap_err();
    assert!(matches!(error, CallError::Url { .. }), "{error:?}");
    let error = caller
        .call_empty("a release", Method::DELETE, &at("not a url", ""), "t")
        .await
        .unwrap_err();
    assert!(matches!(error, CallError::Url { .. }), "{error:?}");
}
