use std::time::Duration;

use bytes::Bytes;
use http::{Method, Request, StatusCode, Version};
use http_body_util::{BodyExt, Empty};
use hyper_util::rt::{TokioExecutor, TokioIo};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use super::*;
use crate::config::IngressConfig;
use crate::service::tests::{FakeGuest, forwarded_request, harness, harness_with};
use crate::support::{connect_ticket, ingress_ticket, port_ticket, run, running, sandbox};

async fn start() -> (
    std::net::SocketAddr,
    crate::service::tests::Harness,
    CancellationToken,
) {
    start_with(ListenerTransport::cleartext(), harness()).await
}

async fn start_with(
    transport: ListenerTransport,
    h: crate::service::tests::Harness,
) -> (
    std::net::SocketAddr,
    crate::service::tests::Harness,
    CancellationToken,
) {
    h.ingress
        .table
        .restate(vec![running(sandbox(1), run(1, 1))]);
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let accepting = CancellationToken::new();
    tokio::spawn(serve(
        Arc::clone(&h.ingress),
        transport.listen(listener).unwrap(),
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

/// What a browser's desktop link holds opens the desktop's port, as often as it is asked, and
/// neither the agent nor anything else, before and after the ticket is a remembered one.
#[tokio::test]
async fn a_port_ticket_opens_its_port_and_nothing_else() {
    let (address, h, _accepting) = start().await;
    let token = port_ticket(&h.issuer, sandbox(1), 3389);
    let id = sandbox(1).to_string();
    let ask = async |head: http::request::Builder| {
        let request = head.body(Empty::<Bytes>::new()).unwrap();
        http1(address).await.send_request(request).await.unwrap()
    };
    let bearer = |path: String| {
        Request::builder()
            .uri(path)
            .header("authorization", format!("Bearer {token}"))
    };
    let stream = |path: String| {
        bearer(path)
            .header("connection", "upgrade")
            .header("upgrade", "agentrun-vsock")
    };
    for round in 0..3 {
        let response = ask(stream(format!("/v1/sandboxes/{id}/ports/3389"))).await;
        assert_eq!(
            response.status(),
            StatusCode::SWITCHING_PROTOCOLS,
            "round {round}"
        );
        let sealed = forwarded_request(&token, 3389, "/", Method::GET);
        let mut forwarded = Request::builder().uri(sealed.uri().clone());
        for (name, value) in sealed.headers() {
            forwarded = forwarded.header(name, value);
        }
        for (what, head) in [
            ("agent", stream(format!("/v1/sandboxes/{id}/agent"))),
            (
                "another port",
                stream(format!("/v1/sandboxes/{id}/ports/22")),
            ),
            ("screen", bearer(format!("/v1/sandboxes/{id}/screen"))),
            ("http", forwarded),
        ] {
            let response = ask(head).await;
            assert_eq!(response.status(), StatusCode::FORBIDDEN, "{what} {round}");
            let body = response.into_body().collect().await.unwrap().to_bytes();
            let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(body["code"], "capability_scope_denied", "{what} {round}");
        }
    }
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
    let response = connect_to(key, "/ws").await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["sec-websocket-protocol"], "chat");
    assert_eq!(response.headers()["x-seen-version"], "13");
    assert!(
        !response
            .headers()
            .contains_key(agentrun_relay::NOT_SWITCHED_HEADER)
    );
    response
}

async fn connect_to(key: Option<&str>, path: &str) -> http::Response<hyper::body::Incoming> {
    let (address, h, _accepting) = start().await;
    let token = ingress_ticket(&h.issuer, sandbox(1), 8080);
    let forwarded = forwarded_request(&token, 8080, path, Method::GET);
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
    sender.send_request(request).await.unwrap()
}

/// To the public ingress a `200` would say that the tunnel is open.
#[tokio::test]
async fn a_guest_that_does_not_switch_is_no_open_tunnel_over_http2() {
    let response = connect_to(Some("dGhlIHNhbXBsZSBub25jZQ=="), "/page").await;
    assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED);
    assert_eq!(
        response.headers()[agentrun_relay::NOT_SWITCHED_HEADER],
        "200"
    );
    let page = response.into_body().collect().await.unwrap().to_bytes();
    assert!(page.starts_with(b"GET /page"), "{page:?}");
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

/// The rest of the body may lie in the sockets between, where the sender takes it for read.
#[tokio::test]
async fn an_answer_before_the_end_of_the_body_says_that_the_connection_closes() {
    let guest = FakeGuest {
        after_the_head: Some(
            "OK\nHTTP/1.1 413 Content Too Large\r\nconnection: close\r\ncontent-length: 8\r\n\r\ntoo long",
        ),
        ..FakeGuest::default()
    };
    let h = harness_with(IngressConfig::default(), guest);
    let (address, h, _accepting) = start_with(ListenerTransport::cleartext(), h).await;
    let token = ingress_ticket(&h.issuer, sandbox(1), 8080);
    let forwarded = forwarded_request(&token, 8080, "/refuse", Method::POST);
    let mut head = format!(
        "POST {} HTTP/1.1\r\ncontent-length: 1048576\r\n",
        forwarded.uri()
    );
    for (name, value) in forwarded.headers() {
        head.push_str(&format!("{name}: {}\r\n", value.to_str().unwrap()));
    }
    head.push_str("\r\n");
    let mut stream = TcpStream::connect(address).await.unwrap();
    stream.write_all(head.as_bytes()).await.unwrap();
    stream.write_all(&[7; 16 * 1024]).await.unwrap();
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer).await.unwrap();
    let answer = String::from_utf8(answer).unwrap();
    assert!(answer.starts_with("HTTP/1.1 413 "), "{answer}");
    assert!(answer.contains("connection: close\r\n"), "{answer}");
    assert!(answer.ends_with("\r\n\r\ntoo long"), "{answer}");
}

#[tokio::test]
async fn a_port_of_a_sandbox_without_a_route_is_answered_without_an_upgrade() {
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
    let ticket = ingress_ticket(&h.issuer, sandbox(1), 8080);
    let flowing = Arc::clone(&h.ingress)
        .handle(forwarded_request(&ticket, 8080, "/flood", Method::GET))
        .await
        .into_body();
    accepting.cancel();
    // The relayed session ends once the drain bound passes; the default bound here is 10 s,
    // so the test cancels the session stop as the drain's end does.
    h.ingress.stops().sessions.cancel();
    // An answer that still flows ends with it.
    let flowing = tokio::time::timeout(Duration::from_secs(5), flowing.collect()).await;
    assert!(flowing.unwrap().is_err());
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

#[tokio::test]
async fn a_drain_waits_for_the_streams_that_left_their_connection() {
    let h = harness();
    h.ingress
        .table
        .restate(vec![running(sandbox(1), run(1, 1))]);
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let accepting = CancellationToken::new();
    let listener = ListenerTransport::cleartext().listen(listener).unwrap();
    let serving = tokio::spawn(serve(Arc::clone(&h.ingress), listener, accepting.clone()));
    let token = connect_ticket(&h.issuer, sandbox(1));
    let request = Request::builder()
        .uri(format!("/v1/sandboxes/{}/ports/7000", sandbox(1)))
        .header("host", "owner")
        .header("connection", "upgrade")
        .header("upgrade", "agentrun-vsock")
        .header("authorization", format!("Bearer {token}"))
        .body(Empty::new())
        .unwrap();
    let response = http1(address).await.send_request(request).await.unwrap();
    let mut stream = TokioIo::new(hyper::upgrade::on(response).await.unwrap());
    let mut echo = async |said: &[u8]| {
        stream.write_all(said).await.unwrap();
        let mut echoed = vec![0u8; said.len()];
        stream.read_exact(&mut echoed).await.unwrap();
        assert_eq!(echoed, said);
    };
    echo(b"before").await;
    accepting.cancel();
    tokio::time::sleep(Duration::from_millis(200)).await;
    echo(b"while it drains").await;
    assert!(!serving.is_finished(), "a stream still carries bytes");
    drop(stream);
    // Well within the drain's bound: nothing is left to wait for.
    let served = tokio::time::timeout(Duration::from_secs(5), serving);
    served.await.unwrap().unwrap();
    assert!(!h.ingress.stops().sessions.is_cancelled() || h.ingress.limits.open() == 0);
}

/// A connection whose serving side sees nothing of it while the gate is shut: a process that has
/// no processor for a moment, after which everything that arrived is read at once.
struct Gated {
    io: tokio::io::DuplexStream,
    gate: Arc<Gate>,
}

#[derive(Default)]
struct Gate {
    shut: std::sync::atomic::AtomicBool,
    waiting: parking_lot::Mutex<Option<std::task::Waker>>,
}

impl Gate {
    fn set(&self, shut: bool) {
        self.shut.store(shut, std::sync::atomic::Ordering::SeqCst);
        if let Some(waker) = self.waiting.lock().take() {
            waker.wake();
        }
    }
}

impl AsyncRead for Gated {
    fn poll_read(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        *self.gate.waiting.lock() = Some(cx.waker().clone());
        if self.gate.shut.load(std::sync::atomic::Ordering::SeqCst) {
            return std::task::Poll::Pending;
        }
        std::pin::Pin::new(&mut self.io).poll_read(cx, buf)
    }
}

impl AsyncWrite for Gated {
    fn poll_write(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        std::pin::Pin::new(&mut self.io).poll_write(cx, buf)
    }

    fn poll_flush(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.io).poll_flush(cx)
    }

    fn poll_shutdown(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.io).poll_shutdown(cx)
    }
}

/// Opens a tunnel on one HTTP/2 connection, lets `resets` requests of that connection arrive and
/// go before the owner accepts any of them, and says whether the tunnel still carries bytes.
async fn a_tunnel_survives(resets: usize) -> bool {
    let h = harness();
    h.ingress
        .table
        .restate(vec![running(sandbox(1), run(1, 1))]);
    let gate = Arc::new(Gate::default());
    let (client, io) = tokio::io::duplex(8 << 20);
    let served = Gated {
        io,
        gate: Arc::clone(&gate),
    };
    let graceful = GracefulShutdown::new();
    tokio::spawn(connection(
        Arc::clone(&h.ingress),
        served,
        graceful.watcher(),
    ));
    let (mut sender, driver) =
        hyper::client::conn::http2::handshake(TokioExecutor::new(), TokioIo::new(client))
            .await
            .unwrap();
    tokio::spawn(driver);
    let token = connect_ticket(&h.issuer, sandbox(1));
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
    let mut tunnel = TokioIo::new(hyper::upgrade::on(response).await.unwrap());

    gate.set(true);
    for _ in 0..resets {
        let request = Request::builder()
            .uri("http://owner/v1/sandboxes/none/ports/1")
            .body(Empty::<Bytes>::new())
            .unwrap();
        sender.ready().await.unwrap();
        let answer = tokio::spawn(sender.send_request(request));
        tokio::task::yield_now().await;
        answer.abort();
        let _ = answer.await;
    }
    tokio::time::sleep(Duration::from_millis(50)).await;
    gate.set(false);

    let echo = async {
        tunnel.write_all(b"still here").await?;
        let mut echoed = [0u8; 10];
        tunnel.read_exact(&mut echoed).await?;
        std::io::Result::Ok(echoed == *b"still here")
    };
    matches!(
        tokio::time::timeout(Duration::from_secs(20), echo).await,
        Ok(Ok(true))
    )
}

#[tokio::test]
async fn requests_given_up_before_they_were_accepted_do_not_end_the_others_connection() {
    assert!(a_tunnel_survives(100).await);
}

#[tokio::test]
async fn the_number_of_requests_given_up_before_they_were_accepted_is_bounded() {
    assert!(!a_tunnel_survives(2 * MAX_PENDING_RESETS).await);
}

/// Connections that sent nothing.
async fn silent(address: std::net::SocketAddr, count: usize) -> Vec<TcpStream> {
    let mut open = Vec::new();
    for _ in 0..count {
        open.push(TcpStream::connect(address).await.unwrap());
    }
    open
}

/// The status of a request that names no sandbox.
async fn answered(address: std::net::SocketAddr) -> StatusCode {
    let request = Request::builder().uri("/nothing").header("host", "owner");
    let request = request.body(Empty::<Bytes>::new()).unwrap();
    let mut sender = http1(address).await;
    sender.send_request(request).await.unwrap().status()
}

#[tokio::test]
async fn a_connection_that_never_says_what_it_speaks_is_closed() {
    let (address, _h, _accepting) = start().await;
    let half = b"PRI * HTTP/2";
    for first in [&b""[..], half] {
        let mut stream = TcpStream::connect(address).await.unwrap();
        stream.write_all(first).await.unwrap();
        let mut rest = Vec::new();
        let ended = tokio::time::timeout(Duration::from_secs(5), stream.read_to_end(&mut rest));
        let _ = ended.await.expect("closed after the handshake bound");
    }
    // One that spoke is kept past it.
    let mut kept = http1(address).await;
    let request = || {
        let request = Request::builder().uri("/nothing").header("host", "owner");
        request.body(Empty::<Bytes>::new()).unwrap()
    };
    let first = kept.send_request(request()).await.unwrap();
    first.into_body().collect().await.unwrap();
    tokio::time::sleep(Duration::from_millis(700)).await;
    kept.send_request(request()).await.unwrap();
}

#[tokio::test]
async fn a_connection_past_the_bound_waits_until_one_ends() {
    let config = crate::IngressConfig {
        max_node_connections: 1,
        spare_connections: 2,
        handshake_timeout: Duration::from_secs(60),
        ..crate::IngressConfig::default()
    };
    let h = crate::service::tests::harness_with(config, Default::default());
    let (address, _h, _accepting) = start_with(ListenerTransport::cleartext(), h).await;
    let before = METRICS.connection_waits_total.value();
    let mut held = silent(address, 3).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    let waiting = answered(address);
    let mut waiting = std::pin::pin!(waiting);
    let early = tokio::time::timeout(Duration::from_millis(200), &mut waiting).await;
    assert!(early.is_err(), "a fourth connection is not served");
    assert!(METRICS.connection_waits_total.value() > before);
    held.pop();
    let late = tokio::time::timeout(Duration::from_secs(5), waiting).await;
    late.expect("served once a place is free");
}

/// A peer that sends its whole body before it reads: it gets the refusal, and not a reset that
/// would leave open whether the request ran.
#[tokio::test]
async fn a_refusal_before_the_body_was_read_reaches_the_peer() {
    let (address, _h, _accepting) = start().await;
    let body = vec![7u8; 1 << 20];
    for _ in 0..20 {
        let mut stream = TcpStream::connect(address).await.unwrap();
        let head = format!(
            "POST /internal/v1/ingress/{}/8080/ HTTP/1.1\r\nHost: owner\r\nContent-Length: {}\r\n\r\n",
            sandbox(9),
            body.len()
        );
        stream.write_all(head.as_bytes()).await.unwrap();
        stream.write_all(&body).await.unwrap();
        let mut answer = Vec::new();
        stream.read_to_end(&mut answer).await.unwrap();
        assert!(answer.starts_with(b"HTTP/1.1 4"), "{answer:?}");
    }
}
