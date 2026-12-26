use std::time::Duration;

use agentrun_internal_api::models::{
    InternalErrorCode, NodeContactQuery, NodeInstanceKey, ReapLease, ReapLeaseClaim,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::*;
use crate::api::{HttpApiServers, MigratorApi};
use crate::nodes::{HttpNodes, NodeApi, NodeTarget};
use crate::store::{HttpStore, StoreApi};
use agentrun_secret_file::{NodeTokens, Token};

/// Answers one request with `answer` and hands back the request's text.
async fn serve_once(answer: String) -> (String, tokio::task::JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let task = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut buf = vec![0u8; 65536];
        let mut read = 0;
        loop {
            let n = socket.read(&mut buf[read..]).await.unwrap();
            read += n;
            let text = String::from_utf8_lossy(&buf[..read]).to_string();
            if let Some(end) = text.find("\r\n\r\n") {
                let length = text
                    .lines()
                    .find_map(|l| {
                        l.to_ascii_lowercase()
                            .strip_prefix("content-length:")
                            .map(|v| v.trim().parse::<usize>().unwrap())
                    })
                    .unwrap_or(0);
                if read >= end + 4 + length || n == 0 {
                    socket.write_all(answer.as_bytes()).await.unwrap();
                    return text;
                }
            }
        }
    });
    (base, task)
}

fn response(status: &str, headers: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n{headers}\r\n{body}",
        body.len()
    )
}

#[tokio::test]
async fn a_claim_goes_to_its_route_with_the_bearer_and_decodes() {
    let lease = ReapLease {
        cell_id: "default".to_owned(),
        granted: true,
        holder: "a".to_owned(),
        fence: 3,
        lease_until: 10,
        observer_resumed_at: 5,
    };
    let (base, task) = serve_once(response(
        "200 OK",
        "",
        &serde_json::to_string(&lease).unwrap(),
    ))
    .await;
    let store = HttpStore::new(
        HttpClient::new(None),
        &base,
        Token::parse("secret-token-0001").unwrap(),
        Duration::from_secs(5),
    );
    let claim = ReapLeaseClaim {
        holder: "a".to_owned(),
        lease_ttl_secs: 15,
        release: None,
    };
    let got = store.claim_tenure("default", &claim).await.unwrap();
    assert_eq!(got, lease);
    let request = task.await.unwrap();
    assert!(
        request.starts_with("PUT /internal/v1/reap-leases/default HTTP/1.1"),
        "{request}"
    );
    assert!(
        request
            .to_ascii_lowercase()
            .contains("authorization: bearer secret-token")
    );
    assert!(request.contains("\"lease_ttl_secs\":15"));
}

#[tokio::test]
async fn a_refusal_reads_its_error_body_and_retry_after() {
    let body = r#"{"code":"lifecycle_conflict","message":"no","retryable":true,"request_id":"0190e1f0000070008000000000000000"}"#;
    let (base, _task) = serve_once(response(
        "503 Service Unavailable",
        "retry-after: 3\r\n",
        body,
    ))
    .await;
    let store = HttpStore::new(
        HttpClient::new(None),
        &base,
        Token::parse("token-of-the-worker").unwrap(),
        Duration::from_secs(5),
    );
    let e = store.archived_counts().await.unwrap_err();
    assert!(e.is(InternalErrorCode::LifecycleConflict));
    assert_eq!(e.status(), Some(503));
    assert_eq!(
        agentrun_error::ErrorExt::retry_after(&e),
        Some(Duration::from_secs(3))
    );
}

#[tokio::test]
async fn an_answer_that_breaks_its_model_does_not_read() {
    // The second names no tenant, and the first and the count beside it are not used either.
    for broken in [
        r#"{"tenants":[{"tenant_id":1}]}"#,
        r#"{"tenants":[{"tenant_id":"tenant01","archived":2},{"tenant_id":"No Tenant","archived":1}]}"#,
    ] {
        let (base, _task) = serve_once(response("200 OK", "", broken)).await;
        let store = HttpStore::new(
            HttpClient::new(None),
            &base,
            Token::parse("token-of-the-worker").unwrap(),
            Duration::from_secs(5),
        );
        let e = store.archived_counts().await.unwrap_err();
        assert!(e.unknown());
        assert!(matches!(e, CallError::Decode { .. }), "{broken}: {e:?}");
    }
}

#[tokio::test]
async fn a_silent_peer_times_out() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let _hold = tokio::spawn(async move {
        let (_socket, _) = listener.accept().await.unwrap();
        tokio::time::sleep(Duration::from_secs(5)).await;
    });
    let store = HttpStore::new(
        HttpClient::new(None),
        &base,
        Token::parse("token-of-the-worker").unwrap(),
        Duration::from_millis(200),
    );
    let e = store.archived_counts().await.unwrap_err();
    assert!(matches!(e, CallError::TimedOut { .. }));
}

#[tokio::test]
async fn an_https_url_without_an_identity_is_refused_locally() {
    let store = HttpStore::new(
        HttpClient::new(None),
        "https://store:1",
        Token::parse("token-of-the-worker").unwrap(),
        Duration::from_secs(1),
    );
    assert!(store.archived_counts().await.unwrap_err().unknown());
}

#[tokio::test]
async fn a_node_call_presents_that_node_s_own_token() {
    let operation = agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(7));
    let (base, task) = serve_once(response(
        "200 OK",
        "",
        &format!(r#"{{"operation_id":"{operation}","state":"building"}}"#),
    ))
    .await;
    let tokens =
        NodeTokens::parse("node-a=node-a-control-token node-b=node-b-control-token").unwrap();
    let nodes = HttpNodes::new(
        HttpClient::new(None),
        tokens,
        Duration::from_secs(5),
        Duration::from_secs(5),
    );
    let target = |node_id: &str| NodeTarget {
        node_id: node_id.to_owned(),
        instance_uid: agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1)),
        control_address: base.trim_start_matches("http://").to_owned(),
    };
    let build = nodes
        .toolkit_build(&target("node-b"), operation)
        .await
        .unwrap();
    assert_eq!(build.operation_id, operation);
    let request = task.await.unwrap();
    assert!(
        request.starts_with(&format!(
            "GET /internal/v1/toolkits/builds/{operation} HTTP/1.1"
        )),
        "the path spells the UUID as its text: {request}"
    );
    let lower = request.to_ascii_lowercase();
    assert!(
        lower.contains("authorization: bearer node-b-control-token"),
        "{request}"
    );
    assert!(!lower.contains("node-a-control-token"), "{request}");
    // A node without a token is not called: nothing is sent.
    let error = nodes
        .toolkit_build(&target("node-c"), operation)
        .await
        .unwrap_err();
    assert!(error.unknown(), "{error:?}");
}

/// Two of three are gone.
#[tokio::test]
async fn a_call_finds_the_one_api_server_that_is_up() {
    let mut bases = Vec::new();
    for _ in 0..2 {
        let gone = TcpListener::bind("127.0.0.1:0").await.unwrap();
        bases.push(format!("http://{}", gone.local_addr().unwrap()));
    }
    let up = TcpListener::bind("127.0.0.1:0").await.unwrap();
    bases.push(format!("http://{}", up.local_addr().unwrap()));
    let serving = tokio::spawn(async move {
        loop {
            let (mut socket, _) = up.accept().await.unwrap();
            let mut request = [0; 4096];
            assert!(socket.read(&mut request).await.unwrap() > 0);
            let answer = response("200 OK", "", "{}");
            socket.write_all(answer.as_bytes()).await.unwrap();
        }
    });
    let api = HttpApiServers::new(
        HttpClient::new(None),
        &bases,
        Token::parse("token-of-the-migrator").unwrap(),
        Duration::from_secs(60),
    );
    // One call after another starts at each of the three.
    for n in 0..6 {
        assert!(api.recover("a-sandbox").await.is_ok(), "call {n}");
    }
    serving.abort();
}

/// One is gone, and one is there and never answers.
#[tokio::test]
async fn every_api_server_is_asked_at_once_who_heard_a_node() {
    let node = NodeInstanceKey {
        node_id: "node-a".to_owned(),
        instance_uid: agentrun_identity::Uuid::from_bytes([7; 16]),
    };
    let body = format!(
        r#"{{"nodes":[{{"instance":{{"node_id":"node-a","instance_uid":"{}"}},"silent_ms":1200}}]}}"#,
        node.instance_uid
    );
    let (there, asked) = serve_once(response("200 OK", "", &body)).await;
    let gone = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let gone_at = format!("http://{}", gone.local_addr().unwrap());
    drop(gone);
    let hangs = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let hangs_at = format!("http://{}", hangs.local_addr().unwrap());
    let api = HttpApiServers::new(
        HttpClient::new(None),
        &[gone_at, format!("{there}/"), hangs_at],
        Token::parse("token-of-the-migrator").unwrap(),
        Duration::from_secs(60),
    );
    let query = NodeContactQuery {
        instances: vec![node.clone()],
    };
    let answers = api.heard(&query, Duration::from_millis(500)).await;
    assert_eq!(answers.len(), 3);
    assert!(answers[0].is_err() && answers[2].is_err(), "{answers:?}");
    let heard = answers[1].as_ref().unwrap();
    assert_eq!(heard.nodes[0].instance, node);
    assert_eq!(heard.nodes[0].silent_ms, Some(1_200));
    let request = asked.await.unwrap();
    assert!(
        request.starts_with("POST /internal/v1/nodes:heard "),
        "{request}"
    );
    assert!(request.contains("authorization: Bearer token-of-the-migrator"));
}
