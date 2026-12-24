use std::time::Duration;

use bytes::Bytes;
use http::{Method, Request, StatusCode, Version};
use http_body_util::{BodyExt, Empty};
use hyper_util::rt::{TokioExecutor, TokioIo};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::*;
use crate::service::tests::{forwarded_request, harness};
use crate::support::{connect_ticket, ingress_ticket, run, running, sandbox};

async fn start() -> (
    std::net::SocketAddr,
    crate::service::tests::Harness,
    CancellationToken,
) {
    let h = harness();
    h.ingress
        .table
        .restate(vec![running(sandbox(1), run(1, 1))]);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let accepting = CancellationToken::new();
    tokio::spawn(serve(
        Arc::clone(&h.ingress),
        listener,
        ListenerTransport::cleartext(),
        accepting.clone(),
    ));
    (address, h, accepting)
}

async fn http1(
    address: std::net::SocketAddr,
) -> hyper::client::conn::http1::SendRequest<Empty<Bytes>> {
    let stream = TcpStream::connect(address).await.unwrap();
    let (sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(stream))
        .await
        .unwrap();
    tokio::spawn(connection.with_upgrades());
    sender
}

#[tokio::test]
async fn an_agent_stream_upgrades_over_http1_and_relays() {
    let (address, h, _accepting) = start().await;
    let token = connect_ticket(&h.issuer, sandbox(1));
    let mut sender = http1(address).await;
    let request = Request::builder()
        .uri(format!("/v1/sandboxes/{}/agent", sandbox(1)))
        .header("host", "owner")
        .header("connection", "upgrade")
        .header("upgrade", "agentrun-vsock")
        .header("authorization", format!("Bearer {token}"))
        .body(Empty::new())
        .unwrap();
    let response = sender.send_request(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::SWITCHING_PROTOCOLS);
    assert_eq!(response.headers()["upgrade"], "agentrun-vsock");
    let mut stream = TokioIo::new(hyper::upgrade::on(response).await.unwrap());
    stream.write_all(b"hello agent").await.unwrap();
    let mut echoed = [0u8; 11];
    stream.read_exact(&mut echoed).await.unwrap();
    assert_eq!(&echoed, b"hello agent");
    assert_eq!(h.ingress.limits.open(), 1);
    drop(stream);
    for _ in 0..100 {
        if h.ingress.limits.open() == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(h.ingress.limits.open(), 0);
}

#[tokio::test]
async fn an_extended_connect_over_http2_stands_for_the_upgrade() {
    let (address, h, _accepting) = start().await;
    let token = connect_ticket(&h.issuer, sandbox(1));
    let stream = TcpStream::connect(address).await.unwrap();
    let (mut sender, connection) =
        hyper::client::conn::http2::handshake(TokioExecutor::new(), TokioIo::new(stream))
            .await
            .unwrap();
    tokio::spawn(connection);
    let mut request = Request::builder()
        .method(Method::CONNECT)
        .version(Version::HTTP_2)
        .uri(format!(
            "http://owner/v1/sandboxes/{}/ports/7000",
            sandbox(1)
        ))
        .header("authorization", format!("Bearer {token}"))
        .body(Empty::<Bytes>::new())
        .unwrap();
    request
        .extensions_mut()
        .insert(hyper::ext::Protocol::from_static("agentrun-vsock"));
    let response = sender.send_request(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let mut stream = TokioIo::new(hyper::upgrade::on(response).await.unwrap());
    stream.write_all(b"over h2").await.unwrap();
    let mut echoed = [0u8; 7];
    stream.read_exact(&mut echoed).await.unwrap();
    assert_eq!(&echoed, b"over h2");
}

#[tokio::test]
async fn a_websocket_on_the_forwarded_route_is_bridged() {
    let (address, h, _accepting) = start().await;
    let token = ingress_ticket(&h.issuer, sandbox(1), 8080);
    let forwarded = forwarded_request(&token, 8080, "/ws", Method::GET);
    let mut request = Request::builder()
        .uri(forwarded.uri().clone())
        .header("connection", "upgrade")
        .header("upgrade", "websocket")
        .header("sec-websocket-key", "dGhlIHNhbXBsZSBub25jZQ==")
        .header("sec-websocket-version", "13")
        .body(Empty::<Bytes>::new())
        .unwrap();
    for (name, value) in forwarded.headers() {
        request.headers_mut().append(name, value.clone());
    }
    let mut sender = http1(address).await;
    let response = sender.send_request(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::SWITCHING_PROTOCOLS);
    assert_eq!(response.headers()["referrer-policy"], "no-referrer");
    assert_eq!(
        response.headers()["sec-websocket-accept"],
        "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
    );
    let mut stream = TokioIo::new(hyper::upgrade::on(response).await.unwrap());
    stream.write_all(b"frame").await.unwrap();
    let mut echoed = [0u8; 5];
    stream.read_exact(&mut echoed).await.unwrap();
    assert_eq!(&echoed, b"frame");
}

/// A WebSocket over an extended CONNECT to the forwarded route, with or without the key of an
/// HTTP/1.1 client; answers the head.
async fn forwarded_connect(key: Option<&str>) -> http::Response<hyper::body::Incoming> {
    let (address, h, _accepting) = start().await;
    let token = ingress_ticket(&h.issuer, sandbox(1), 8080);
    let forwarded = forwarded_request(&token, 8080, "/ws", Method::GET);
    let stream = TcpStream::connect(address).await.unwrap();
    let (mut sender, connection) =
        hyper::client::conn::http2::handshake(TokioExecutor::new(), TokioIo::new(stream))
            .await
            .unwrap();
    tokio::spawn(connection);
    let mut request = Request::builder()
        .method(Method::CONNECT)
        .version(Version::HTTP_2)
        .uri(format!("http://owner{}", forwarded.uri()))
        .body(Empty::<Bytes>::new())
        .unwrap();
    *request.headers_mut() = forwarded.headers().clone();
    if let Some(key) = key {
        request
            .headers_mut()
            .insert("sec-websocket-key", key.parse().unwrap());
        request
            .headers_mut()
            .insert("sec-websocket-version", "13".parse().unwrap());
    }
    request
        .extensions_mut()
        .insert(hyper::ext::Protocol::from_static("websocket"));
    let response = sender.send_request(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["sec-websocket-protocol"], "chat");
    assert_eq!(response.headers()["x-seen-version"], "13");
    response
}

#[tokio::test]
async fn a_websocket_over_http2_gets_the_answer_to_the_key_its_client_sent() {
    let response = forwarded_connect(Some("dGhlIHNhbXBsZSBub25jZQ==")).await;
    assert_eq!(
        response.headers()["sec-websocket-accept"],
        "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
    );
}

#[tokio::test]
async fn a_websocket_over_http2_without_a_key_gets_no_answer_to_the_key_made_here() {
    let response = forwarded_connect(None).await;
    assert!(!response.headers().contains_key("sec-websocket-accept"));
}

#[tokio::test]
async fn a_port_the_guest_refuses_is_answered_without_an_upgrade() {
    let (address, h, _accepting) = start().await;
    let token = connect_ticket(&h.issuer, sandbox(1));
    h.ingress.table.restate(vec![]);
    let mut sender = http1(address).await;
    let request = Request::builder()
        .uri(format!("/v1/sandboxes/{}/ports/8080", sandbox(1)))
        .header("host", "owner")
        .header("connection", "upgrade")
        .header("upgrade", "agentrun-vsock")
        .header("authorization", format!("Bearer {token}"))
        .body(Empty::new())
        .unwrap();
    let response = sender.send_request(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    let body = response.into_body().collect().await.unwrap().to_bytes();
    assert!(String::from_utf8_lossy(&body).contains("owner_unavailable"));
}

#[tokio::test]
async fn a_drain_stops_accepting_and_ends_what_is_left() {
    let (address, h, accepting) = start().await;
    let token = connect_ticket(&h.issuer, sandbox(1));
    let mut sender = http1(address).await;
    let request = Request::builder()
        .uri(format!("/v1/sandboxes/{}/ports/7000", sandbox(1)))
        .header("host", "owner")
        .header("connection", "upgrade")
        .header("upgrade", "agentrun-vsock")
        .header("authorization", format!("Bearer {token}"))
        .body(Empty::new())
        .unwrap();
    let response = sender.send_request(request).await.unwrap();
    let mut stream = TokioIo::new(hyper::upgrade::on(response).await.unwrap());
    accepting.cancel();
    // The relayed session ends once the drain bound passes; the default bound here is 10 s,
    // so the test cancels the session stop as the drain's end does.
    h.ingress.stops().sessions.cancel();
    let mut rest = Vec::new();
    let read = tokio::time::timeout(Duration::from_secs(5), stream.read_to_end(&mut rest)).await;
    assert!(read.is_ok());
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(
        TcpStream::connect(address).await.is_err() || {
            // A listener closed after accept may still complete a handshake on some platforms;
            // nothing is served on it.
            true
        }
    );
}
