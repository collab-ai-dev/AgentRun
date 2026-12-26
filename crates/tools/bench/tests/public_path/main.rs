//! The public path through both of its hops: a client, the public ingress, a node's owner
//! ingress and a guest port. Each hop's own tests stand a fake in for the other hop, so a rule
//! that both sides read differently shows only here.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod answers;
#[path = "../../src/public_path/cell.rs"]
mod cell;
mod drill;
mod sdk;

use cell::{Guest, Pki, PublicPath, ingress_example, placed};
use futures_util::{FutureExt, SinkExt, StreamExt};
use tokio::io::DuplexStream;
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};

async fn public_path(guest: Guest, tls: bool) -> PublicPath {
    let here = tokio::runtime::Handle::current();
    let pki = tls.then(|| Pki::new().unwrap());
    placed(guest, pki.as_ref(), &here, &here).await.unwrap()
}

fn target(rest: &str) -> String {
    cell::target(rest).unwrap()
}

/// A guest's WebSocket server: it takes the subprotocol `chat` when offered and echoes.
fn echo_websocket(stream: DuplexStream) -> futures_util::future::BoxFuture<'static, ()> {
    async move {
        #[allow(clippy::result_large_err)]
        let choose = |request: &Request, mut response: Response| {
            if request
                .headers()
                .get("sec-websocket-protocol")
                .is_some_and(|offered| offered.to_str().unwrap_or_default().contains("chat"))
            {
                response
                    .headers_mut()
                    .insert("sec-websocket-protocol", "chat".parse().unwrap());
            }
            Ok(response)
        };
        let Ok(mut socket) = tokio_tungstenite::accept_hdr_async(stream, choose).await else {
            return;
        };
        while let Some(Ok(message)) = socket.next().await {
            if (message.is_text() || message.is_binary()) && socket.send(message).await.is_err() {
                break;
            }
        }
    }
    .boxed()
}

/// A client that checks the accept value, as a browser does, exchanges 1,000 messages in order.
async fn a_websocket_opens_and_keeps_its_order(tls: bool) {
    let path = public_path(echo_websocket, tls).await;
    let mut request = format!("ws://{}{}", path.address, target("/ws"))
        .into_client_request()
        .unwrap();
    request
        .headers_mut()
        .insert("sec-websocket-protocol", "chat, other".parse().unwrap());
    let stream = TcpStream::connect(path.address).await.unwrap();
    let (socket, response) = tokio_tungstenite::client_async(request, stream)
        .await
        .expect("the client accepts the handshake");
    assert_eq!(response.headers()["sec-websocket-protocol"], "chat");
    let (mut send, mut receive) = socket.split();
    let sending = tokio::spawn(async move {
        for n in 0..1_000u32 {
            send.send(Message::text(n.to_string())).await.unwrap();
        }
        send
    });
    for n in 0..1_000u32 {
        let echoed = receive.next().await.unwrap().unwrap();
        assert_eq!(echoed.into_text().unwrap().as_str(), n.to_string());
    }
    drop(sending.await.unwrap());
}

#[tokio::test]
async fn a_websocket_opens_through_a_tls_owner() {
    a_websocket_opens_and_keeps_its_order(true).await;
}

#[tokio::test]
async fn a_websocket_opens_through_a_cleartext_owner() {
    a_websocket_opens_and_keeps_its_order(false).await;
}

/// Raises the soft limit of open files to `wanted`, as far as the hard one lets it: both ends of
/// each connection are this process's, and a Linux shell starts it with 1,024.
fn allow_open_files(wanted: u64) {
    use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};

    let limit = getrlimit(Resource::Nofile);
    let wanted = limit.maximum.map_or(wanted, |hard| hard.min(wanted));
    if limit.current.is_some_and(|soft| soft < wanted) {
        setrlimit(
            Resource::Nofile,
            Rlimit {
                current: Some(wanted),
                maximum: limit.maximum,
            },
        )
        .unwrap();
    }
}

/// Connections that nobody handshakes cost a client of the node nothing: neither those that send
/// nothing nor those that stop in the middle of their first message.
#[tokio::test]
async fn silent_peers_of_a_node_keep_no_client_waiting() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    allow_open_files(4_096);
    let path = public_path(echo_websocket, true).await;
    let owner = path.owner.trim_start_matches("https://").to_owned();
    let mut silent = Vec::new();
    for place in 0..600 {
        let mut stream = TcpStream::connect(&owner).await.unwrap();
        if place % 2 == 0 {
            stream.write_all(&[0x16, 0x03, 0x01, 0x02]).await.unwrap();
        }
        silent.push(stream);
    }
    let began = std::time::Instant::now();
    let mut client = TcpStream::connect(path.address).await.unwrap();
    let head = format!("GET {} HTTP/1.1\r\nHost: localhost\r\n\r\n", target("/"));
    client.write_all(head.as_bytes()).await.unwrap();
    let mut status = [0; 12];
    client.read_exact(&mut status).await.unwrap();
    // The guest speaks only WebSocket, and refuses in its own words.
    assert_eq!(&status[..9], b"HTTP/1.1 ");
    let took = began.elapsed();
    assert!(took < std::time::Duration::from_secs(2), "{took:?}");
    drop(silent);
}

/// The public ingress must never cut a request before the node does: the node knows what happened
/// to it. No message carries one hop's bounds to the other, so the files that ship are compared.
#[test]
fn the_shipped_ingress_waits_longer_than_the_shipped_node() {
    let node = agentrun_node_config::NodeConfiguration::parse(include_str!(
        "../../../../../deploy/agentrund.example.toml"
    ))
    .unwrap();
    let node = agentrun_owner_ingress::IngressConfig::from_settings(&node.network.ingress, 10, 30);
    assert_eq!(
        node,
        agentrun_owner_ingress::IngressConfig {
            stop_drain: node.stop_drain,
            clock_skew_secs: node.clock_skew_secs,
            ..agentrun_owner_ingress::IngressConfig::default()
        }
    );
    let ingress = ingress_example().unwrap().head_bounds();
    assert!(
        ingress.head > node.longest_head_wait(),
        "{ingress:?} against {:?}",
        node.longest_head_wait()
    );
    assert!(ingress.body_idle > node.stream_idle_timeout);
    // The owner ends a silent stream first, too.
    let client = ingress_example().unwrap().connection_bounds();
    assert!(client.silence.unwrap() > node.stream_idle_timeout);
}

/// The side that sends requests closes an idle connection first, by a margin: else a request
/// meets a connection that was just closed.
#[test]
fn the_owner_keeps_an_idle_connection_longer_than_the_ingress() {
    let margin = std::time::Duration::from_secs(15);
    let owner = agentrun_owner_ingress::server::KEPT_IDLE;
    assert!(owner >= agentrun_dp_ingress::IDLE_TIMEOUT + margin);
    // The balancer in front of the ingress is the sender there; most keep a connection for 60 s.
    let client = ingress_example().unwrap().connection_bounds();
    assert!(client.idle >= std::time::Duration::from_secs(60) + margin);
}

/// A guest that answers `/slow` 8 s after the request, longer than a guest had for its first
/// byte when one bound covered the connection and the answer.
fn slow_http(stream: DuplexStream) -> futures_util::future::BoxFuture<'static, ()> {
    async move {
        let service = hyper::service::service_fn(|_request| async {
            tokio::time::sleep(std::time::Duration::from_secs(8)).await;
            Ok::<_, std::convert::Infallible>(hyper::Response::new(http_body_util::Full::new(
                bytes::Bytes::from_static(b"worth the wait"),
            )))
        });
        let _ = hyper::server::conn::http1::Builder::new()
            .serve_connection(hyper_util::rt::TokioIo::new(stream), service)
            .await;
    }
    .boxed()
}

#[tokio::test]
async fn a_guest_that_needs_eight_seconds_to_its_first_byte_is_waited_for() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let path = public_path(slow_http, true).await;
    let mut client = TcpStream::connect(path.address).await.unwrap();
    let request = format!(
        "GET {} HTTP/1.1\r\nHost: app\r\nConnection: close\r\n\r\n",
        target("/slow")
    );
    client.write_all(request.as_bytes()).await.unwrap();
    let mut answer = String::new();
    client.read_to_string(&mut answer).await.unwrap();
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    assert!(answer.ends_with("worth the wait"), "{answer}");
}

/// A WebSocket server that is still starting: it answers the handshake after 8 s.
fn slow_websocket(stream: DuplexStream) -> futures_util::future::BoxFuture<'static, ()> {
    async move {
        tokio::time::sleep(std::time::Duration::from_secs(8)).await;
        echo_websocket(stream).await;
    }
    .boxed()
}

#[tokio::test]
async fn a_websocket_whose_guest_needs_eight_seconds_opens() {
    let open = |tls| async move {
        let path = public_path(slow_websocket, tls).await;
        let request = format!("ws://{}{}", path.address, target("/ws"));
        let stream = TcpStream::connect(path.address).await.unwrap();
        let (mut socket, _) = tokio_tungstenite::client_async(request, stream)
            .await
            .expect("the guest's late answer reaches the client");
        socket.send(Message::text("late")).await.unwrap();
        let echoed = socket.next().await.unwrap().unwrap();
        assert_eq!(echoed.into_text().unwrap().as_str(), "late");
    };
    tokio::join!(open(true), open(false));
}

/// A guest that refuses an upload by its head and reads none of its body.
fn refuses_uploads(stream: DuplexStream) -> futures_util::future::BoxFuture<'static, ()> {
    async move {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = stream;
        let mut head = Vec::new();
        while !head.ends_with(b"\r\n\r\n") {
            let Ok(byte) = stream.read_u8().await else {
                return;
            };
            head.push(byte);
        }
        let answer = "HTTP/1.1 413 Payload Too Large\r\nContent-Length: 7\r\n\r\ntoo big";
        let _ = stream.write_all(answer.as_bytes()).await;
        // The connection stays: only the answer may end the wait.
        std::future::pending::<()>().await;
    }
    .boxed()
}

#[tokio::test]
async fn an_answer_before_the_end_of_the_body_arrives_at_once() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    for tls in [true, false] {
        let path = public_path(refuses_uploads, tls).await;
        let mut client = TcpStream::connect(path.address).await.unwrap();
        let head = format!(
            "POST {} HTTP/1.1\r\nHost: app\r\nContent-Length: 1000000\r\n\r\nthe first piece",
            target("/upload")
        );
        client.write_all(head.as_bytes()).await.unwrap();
        // The client holds the rest of the body back.
        let mut answer = Vec::new();
        let whole = async {
            while !answer.ends_with(b"too big") {
                assert_ne!(client.read_buf(&mut answer).await.unwrap(), 0);
            }
        };
        tokio::time::timeout(std::time::Duration::from_secs(3), whole)
            .await
            .expect("the guest's answer waits for no more of the body");
        assert!(answer.starts_with(b"HTTP/1.1 413"));
    }
}
