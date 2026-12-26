use std::convert::Infallible;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use agentrun_identity::{NodeTag, RequestId, SandboxId};
use bytes::Bytes;
use http::{Response, StatusCode};
use http_body_util::Full;
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper_util::rt::TokioIo;
use parking_lot::Mutex;

use super::*;
use crate::error::ApiError;
use crate::owners::ControlPlane;

const ID: &str = "ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6";

type Seen = Arc<Mutex<Vec<(String, Option<String>)>>>;

const OWNER: &str = r#"{"sandbox_id":"ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6","data_plane_address":"http://10.0.0.2:8443"}"#;

fn error_body(code: &str) -> String {
    format!(
        r#"{{"code":"{code}","message":"no","retryable":false,"request_id":"0190d0d0000070008000000000000000"}}"#
    )
}

/// A server that answers each question with this status and body.
async fn always(
    status: u16,
    headers: Vec<(&'static str, &'static str)>,
    body: impl Into<String>,
) -> (String, Seen) {
    let body = body.into();
    let (address, seen) = serve(move |_| (status, headers.clone(), body.clone())).await;
    (format!("http://{address}"), seen)
}

/// The owner `api` finds for the test's sandbox.
async fn ask(api: &ApiClient) -> Result<String, ApiError> {
    api.owner(&SandboxId::parse(ID).unwrap(), &[], None)
        .await
        .map(|owner| owner.data_plane_address)
}

/// An address that counts its connections and never answers one.
async fn silent() -> (String, Arc<Mutex<usize>>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let dials = Arc::new(Mutex::new(0));
    let counted = Arc::clone(&dials);
    tokio::spawn(async move {
        let mut held = Vec::new();
        while let Ok((stream, _)) = listener.accept().await {
            *counted.lock() += 1;
            held.push(stream);
        }
    });
    (address, dials)
}

async fn serve(
    answer: impl Fn(&str) -> (u16, Vec<(&'static str, &'static str)>, String) + Send + Sync + 'static,
) -> (SocketAddr, Seen) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let seen: Seen = Arc::default();
    let answer = Arc::new(answer);
    let kept = Arc::clone(&seen);
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let answer = Arc::clone(&answer);
            let seen = Arc::clone(&kept);
            tokio::spawn(async move {
                let service = service_fn(move |request: http::Request<Incoming>| {
                    let answer = Arc::clone(&answer);
                    let seen = Arc::clone(&seen);
                    async move {
                        let target = request.uri().to_string();
                        let token = request
                            .headers()
                            .get("authorization")
                            .map(|v| v.to_str().unwrap().to_owned());
                        seen.lock().push((target.clone(), token));
                        let (status, headers, body) = answer(&target);
                        let mut response = Response::new(Full::new(Bytes::from(body)));
                        *response.status_mut() = StatusCode::from_u16(status).unwrap();
                        for (name, value) in headers {
                            response.headers_mut().insert(name, value.parse().unwrap());
                        }
                        Ok::<_, Infallible>(response)
                    }
                });
                let _ = hyper::server::conn::http1::Builder::new()
                    .serve_connection(TokioIo::new(stream), service)
                    .await;
            });
        }
    });
    (address, seen)
}

fn client(endpoints: Vec<String>) -> ApiClient {
    ApiClient::new(
        endpoints,
        "dp-token".to_owned(),
        Duration::from_secs(2),
        None,
    )
}

#[tokio::test]
async fn the_node_table_and_an_owner_are_read_with_the_token() {
    let (address, seen) = serve(|target| {
        if target.starts_with("/internal/v1/data-plane/nodes") {
            (
                200,
                vec![],
                r#"{"nodes":[{"node_tag":"tagaaaaa","data_plane_address":"http://10.0.0.1:8443"}]}"#
                    .to_owned(),
            )
        } else {
            (
                200,
                vec![],
                format!(r#"{{"sandbox_id":"{ID}","data_plane_address":"http://10.0.0.2:8443"}}"#),
            )
        }
    })
    .await;
    let api = client(vec![format!("http://{address}/")]);
    let table = api.node_table(&[]).await.unwrap().table;
    assert_eq!(table.nodes[0].node_tag, "tagaaaaa");
    let sandbox = SandboxId::parse(ID).unwrap();
    let request_id = RequestId::parse("0190d0d0000070008000000000000000").unwrap();
    let owner = api
        .owner(
            &sandbox,
            &[
                NodeTag::parse("tagaaaaa").unwrap(),
                NodeTag::parse("tagbbbbb").unwrap(),
            ],
            Some(request_id),
        )
        .await
        .unwrap();
    assert_eq!(owner.data_plane_address, "http://10.0.0.2:8443");
    let seen = seen.lock();
    assert_eq!(seen[0].0, "/internal/v1/data-plane/nodes");
    assert_eq!(
        seen[1].0,
        format!("/internal/v1/data-plane/sandboxes/{ID}/owner?not_here=tagaaaaa&not_here=tagbbbbb")
    );
    assert!(
        seen.iter()
            .all(|(_, t)| t.as_deref() == Some("Bearer dp-token"))
    );
}

#[tokio::test]
async fn a_refusal_is_the_answer_with_its_wait() {
    let (address, _) = serve(|_| {
        (
            503,
            vec![("retry-after", "4")],
            r#"{"code":"restoring","message":"pending","retryable":true,"request_id":"0190d0d0000070008000000000000000"}"#
                .to_owned(),
        )
    })
    .await;
    let api = client(vec![format!("http://{address}")]);
    let error = api
        .owner(&SandboxId::parse(ID).unwrap(), &[], None)
        .await
        .unwrap_err();
    let ApiError::Refused {
        code, retry_after, ..
    } = error
    else {
        panic!("{error:?}");
    };
    assert_eq!(code, InternalErrorCode::Restoring);
    assert_eq!(retry_after, Some(Duration::from_secs(4)));
}

#[tokio::test]
async fn a_server_that_does_not_answer_passes_to_the_next() {
    let gone = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let dead = gone.local_addr().unwrap();
    drop(gone);
    let (broken, _) = serve(|_| (502, vec![], "bad gateway".to_owned())).await;
    let (address, seen) = serve(|_| (200, vec![], r#"{"nodes":[]}"#.to_owned())).await;
    let api = client(vec![
        format!("http://{dead}"),
        format!("http://{broken}"),
        format!("http://{address}"),
    ]);
    for _ in 0..3 {
        assert!(api.node_table(&[]).await.unwrap().table.nodes.is_empty());
    }
    assert_eq!(seen.lock().len(), 3);
    let none = client(vec![format!("http://{dead}")]);
    assert!(matches!(
        none.node_table(&[]).await,
        Err(ApiError::Unavailable { .. })
    ));
    let https = client(vec!["https://api.cell:2700".to_owned()]);
    assert!(matches!(
        https.node_table(&[]).await,
        Err(ApiError::Unavailable { .. })
    ));
}

#[tokio::test]
async fn an_answer_that_breaks_its_schema_is_unavailable() {
    let (address, _) = serve(|_| (200, vec![], r#"{"nodes":[{"node_tag":1}]}"#.to_owned())).await;
    let api = client(vec![format!("http://{address}")]);
    assert!(matches!(
        api.node_table(&[]).await,
        Err(ApiError::Unavailable { .. })
    ));
}

#[tokio::test]
async fn a_refusal_that_speaks_of_the_server_or_the_token_passes_to_the_next() {
    for (code, status) in [
        ("internal", 503),
        ("unauthenticated", 401),
        ("forbidden", 403),
        ("quota_exceeded", 429),
    ] {
        let (a, seen_a) = always(status, vec![], error_body(code)).await;
        let (b, seen_b) = always(200, vec![], OWNER).await;
        let api = client(vec![a, b]);
        assert_eq!(ask(&api).await.unwrap(), "http://10.0.0.2:8443", "{code}");
        assert_eq!((seen_a.lock().len(), seen_b.lock().len()), (1, 1), "{code}");
        // The one that answered is asked first from now on.
        ask(&api).await.unwrap();
        assert_eq!((seen_a.lock().len(), seen_b.lock().len()), (1, 2), "{code}");
    }
}

#[tokio::test]
async fn a_refusal_of_the_sandbox_is_the_answer() {
    let (a, _) = always(
        503,
        vec![("retry-after", "3")],
        error_body("owner_unavailable"),
    )
    .await;
    let (b, seen) = always(200, vec![], OWNER).await;
    let refused = ask(&client(vec![a, b])).await.unwrap_err();
    assert_eq!(
        refused.class(),
        AnswerClass::Sandbox(Refusal::OwnerUnavailable)
    );
    assert_eq!(
        agentrun_error::ErrorExt::retry_after(&refused),
        Some(Duration::from_secs(3))
    );
    assert!(seen.lock().is_empty());
}

#[tokio::test]
async fn a_token_that_every_server_refuses_is_reported() {
    let (a, _) = always(401, vec![], error_body("unauthenticated")).await;
    let (b, _) = always(401, vec![], error_body("unauthenticated")).await;
    let api = client(vec![a, b]);
    let refused = ask(&api).await.unwrap_err();
    assert_eq!(refused.class(), AnswerClass::Credential);
    let first = api.credential_reported.lock().unwrap();
    ask(&api).await.unwrap_err();
    assert_eq!(*api.credential_reported.lock(), Some(first));
}

#[tokio::test(start_paused = true)]
async fn a_refused_token_is_reported_once_a_minute() {
    let api = client(Vec::new());
    let refused = ApiError::refused(InternalErrorCode::Forbidden, 403, None);
    api.report_credential(&refused);
    let first = api.credential_reported.lock().unwrap();
    tokio::time::advance(Duration::from_secs(59)).await;
    api.report_credential(&refused);
    assert_eq!(*api.credential_reported.lock(), Some(first));
    tokio::time::advance(Duration::from_secs(1)).await;
    api.report_credential(&refused);
    assert_ne!(*api.credential_reported.lock(), Some(first));
}

#[tokio::test]
async fn one_bound_covers_a_call_and_a_silent_server_spends_its_share_once() {
    let mut silent_ones = Vec::new();
    for _ in 0..3 {
        silent_ones.push(silent().await.0);
    }
    let api = ApiClient::new(
        silent_ones,
        "t".to_owned(),
        Duration::from_millis(300),
        None,
    );
    let started = std::time::Instant::now();
    assert_eq!(
        ask(&api).await.unwrap_err().class(),
        AnswerClass::Unanswered
    );
    assert!(started.elapsed() < Duration::from_millis(900));

    let (dead, dials) = silent().await;
    let (live, seen) = always(200, vec![], OWNER).await;
    let api = ApiClient::new(
        vec![dead, live],
        "t".to_owned(),
        Duration::from_millis(400),
        None,
    );
    for _ in 0..10 {
        ask(&api).await.unwrap();
    }
    assert_eq!((*dials.lock(), seen.lock().len()), (1, 10));
}

#[tokio::test]
async fn a_node_table_is_read_from_a_server_that_holds_one() {
    let (cold, _) = always(503, vec![], error_body("internal")).await;
    let (ready, _) = always(
        200,
        vec![],
        r#"{"nodes":[{"node_tag":"tagaaaaa","data_plane_address":"http://10.0.0.1:8443"}]}"#,
    )
    .await;
    // Not a refusal of a sandbox either: nothing about a node table is one.
    let (odd, _) = always(503, vec![], error_body("owner_unavailable")).await;
    let api = client(vec![cold, odd, ready]);
    let answer = api.node_table(&[]).await.unwrap();
    assert_eq!((answer.table.nodes.len(), answer.endpoint), (1, 2));
    let others = api.node_table(&[2]).await.unwrap_err();
    assert_eq!(others.class(), AnswerClass::Unanswered);
}
