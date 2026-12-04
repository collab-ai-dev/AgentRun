use std::convert::Infallible;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use agentrun_identity::{NodeTag, SandboxId};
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
    let table = api.node_table().await.unwrap();
    assert_eq!(table.nodes[0].node_tag, "tagaaaaa");
    let sandbox = SandboxId::parse(ID).unwrap();
    let owner = api
        .owner(
            &sandbox,
            &[
                NodeTag::parse("tagaaaaa").unwrap(),
                NodeTag::parse("tagbbbbb").unwrap(),
            ],
        )
        .await
        .unwrap();
    assert_eq!(owner.data_plane_address, "http://10.0.0.2:8443");
    let seen = seen.lock();
    assert_eq!(seen[0].0, "/internal/v1/data-plane/nodes");
    assert_eq!(
        seen[1].0,
        format!("/internal/v1/data-plane/sandboxes/{ID}/owner?not_here=tagaaaaa,tagbbbbb")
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
        .owner(&SandboxId::parse(ID).unwrap(), &[])
        .await
        .unwrap_err();
    let ApiError::Refused {
        code, retry_after, ..
    } = error
    else {
        panic!("{error:?}");
    };
    assert_eq!(code, "restoring");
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
        assert!(api.node_table().await.unwrap().nodes.is_empty());
    }
    assert_eq!(seen.lock().len(), 3);
    let none = client(vec![format!("http://{dead}")]);
    assert!(matches!(
        none.node_table().await,
        Err(ApiError::Unavailable { .. })
    ));
    let https = client(vec!["https://api.cell:2700".to_owned()]);
    assert!(matches!(
        https.node_table().await,
        Err(ApiError::Unavailable { .. })
    ));
}

#[tokio::test]
async fn an_answer_that_breaks_its_schema_is_unavailable() {
    let (address, _) = serve(|_| (200, vec![], r#"{"nodes":[{"node_tag":1}]}"#.to_owned())).await;
    let api = client(vec![format!("http://{address}")]);
    assert!(matches!(
        api.node_table().await,
        Err(ApiError::Unavailable { .. })
    ));
}
