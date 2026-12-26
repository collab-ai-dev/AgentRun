//! A TLS owner: pooled HTTP/2 over mutual TLS, with an upgrade carried as an extended CONNECT
//! stream whose `200` the ingress answers the client as `101`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use agentrun_tls::{HopIdentity, PeerCertificates};
use bytes::Bytes;
use http::{Method, Request, Response};
use http_body_util::BodyExt;
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper_util::rt::{TokioExecutor, TokioIo};
use parking_lot::Mutex;
use rcgen::{
    BasicConstraints, CertificateParams, DnType, ExtendedKeyUsagePurpose, IsCa, Issuer, KeyPair,
    KeyUsagePurpose, SanType,
};
use support::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;

const HOST: &str = "ingress.example.com";

struct Pki {
    ca: String,
    issuer: Issuer<'static, KeyPair>,
}

impl Pki {
    fn new() -> Self {
        let mut params = CertificateParams::new(Vec::<String>::new()).unwrap();
        params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        params
            .distinguished_name
            .push(DnType::CommonName, "cell CA");
        params.key_usages = vec![
            KeyUsagePurpose::KeyCertSign,
            KeyUsagePurpose::CrlSign,
            KeyUsagePurpose::DigitalSignature,
        ];
        let key = KeyPair::generate().unwrap();
        let certificate = params.self_signed(&key).unwrap();
        Pki {
            ca: certificate.pem(),
            issuer: Issuer::new(params, key),
        }
    }

    fn identity(&self, name: &str) -> HopIdentity {
        let mut params = CertificateParams::new(vec!["localhost".to_owned()]).unwrap();
        params
            .subject_alt_names
            .push(SanType::IpAddress("127.0.0.1".parse().unwrap()));
        params.distinguished_name.push(DnType::CommonName, name);
        params.extended_key_usages = vec![
            ExtendedKeyUsagePurpose::ServerAuth,
            ExtendedKeyUsagePurpose::ClientAuth,
        ];
        let key = KeyPair::generate().unwrap();
        let certificate = params.signed_by(&key, &self.issuer).unwrap();
        HopIdentity::from_pem(
            certificate.pem().as_bytes(),
            key.serialize_pem().as_bytes(),
            self.ca.as_bytes(),
        )
        .unwrap()
    }
}

#[derive(Clone, Debug)]
struct TlsSeen {
    method: Method,
    protocol: Option<String>,
    version: http::Version,
    target: String,
    host: Option<String>,
    sealed: bool,
}

async fn answer(
    mut request: Request<Incoming>,
    seen: Arc<Mutex<Vec<TlsSeen>>>,
) -> Result<Response<OwnerBody>, std::io::Error> {
    let protocol = request
        .extensions()
        .get::<hyper::ext::Protocol>()
        .map(|p| p.as_str().to_owned());
    let target = request
        .uri()
        .path_and_query()
        .map(|p| p.as_str().to_owned())
        .unwrap_or_default();
    // An extended CONNECT stands for the GET with Upgrade it carries.
    let method = if request.method() == Method::CONNECT {
        "GET".to_owned()
    } else {
        request.method().to_string()
    };
    seen.lock().push(TlsSeen {
        method: request.method().clone(),
        protocol: protocol.clone(),
        version: request.version(),
        target: target.clone(),
        host: request
            .headers()
            .get("host")
            .map(|h| h.to_str().unwrap().to_owned()),
        sealed: sealed(&method, &target, request.headers()),
    });
    if protocol.is_some() {
        let upgrade = hyper::upgrade::on(&mut request);
        tokio::spawn(async move {
            if let Ok(upgraded) = upgrade.await {
                let mut io = TokioIo::new(upgraded);
                let mut buf = [0u8; 256];
                while let Ok(n) = io.read(&mut buf).await {
                    if n == 0 || io.write_all(&buf[..n]).await.is_err() {
                        break;
                    }
                }
            }
        });
        let mut response = respond(200, "");
        // The owner keeps the guest's accept value only for a key that crossed the hop, so an
        // ingress that drops the key gets no value to answer its client with.
        if request.headers().get("sec-websocket-key").is_some() && !target.ends_with("/no-accept") {
            response.headers_mut().insert(
                "sec-websocket-accept",
                "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=".parse().unwrap(),
            );
        }
        return Ok(response);
    }
    if target.ends_with("/flood") {
        return Ok(respond(200, "").map(|_| flood()));
    }
    Ok(respond(200, format!("tls {target}")))
}

async fn tls_owner(identity: &HopIdentity) -> (SocketAddr, Arc<Mutex<Vec<TlsSeen>>>) {
    tls_owner_that(identity, Duration::ZERO, 0).await
}

/// A TLS owner that waits `pause` before each handshake, and closes its first `lost` connections
/// without one.
async fn tls_owner_that(
    identity: &HopIdentity,
    pause: Duration,
    lost: usize,
) -> (SocketAddr, Arc<Mutex<Vec<TlsSeen>>>) {
    let acceptor = TlsAcceptor::from(identity.server_config(PeerCertificates::Required));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let seen: Arc<Mutex<Vec<TlsSeen>>> = Arc::default();
    let kept = Arc::clone(&seen);
    tokio::spawn(async move {
        let mut accepted = 0;
        while let Ok((stream, _)) = listener.accept().await {
            accepted += 1;
            if accepted <= lost {
                continue;
            }
            let acceptor = acceptor.clone();
            let seen = Arc::clone(&kept);
            tokio::spawn(async move {
                tokio::time::sleep(pause).await;
                let Ok(tls) = acceptor.accept(stream).await else {
                    return;
                };
                let service = service_fn(move |request| answer(request, Arc::clone(&seen)));
                let _ = hyper::server::conn::http2::Builder::new(TokioExecutor::new())
                    .enable_connect_protocol()
                    .serve_connection(TokioIo::new(tls), service)
                    .await;
            });
        }
    });
    (address, seen)
}

#[tokio::test]
async fn a_tls_owner_is_reached_over_http2_and_an_upgrade_over_extended_connect() {
    let pki = Pki::new();
    let (address, seen) = tls_owner(&pki.identity("owner")).await;
    let control = FakeControl::default();
    control.route_tag_to(&format!("https://127.0.0.1:{}", address.port()));
    let h = start(
        control,
        Options {
            identity: Some(pki.identity("ingress")),
            ..Options::default()
        },
    )
    .await;

    let token = ticket(ID, 8080);
    let raw = get(h.address, HOST, &path_target(8080, "/api?q=1", &token), &[]).await;
    assert_eq!(raw.status, 200, "{raw:?}");
    assert_eq!(
        String::from_utf8(raw.body).unwrap(),
        format!("tls /internal/v1/ingress/{ID}/8080/api?q=1")
    );
    let plain = seen.lock().last().cloned().unwrap();
    assert_eq!(plain.version, http::Version::HTTP_2);
    assert_eq!(plain.method, Method::GET);
    assert_eq!(plain.host.as_deref(), Some(HOST));
    assert!(plain.sealed, "the owner opens the metadata over HTTP/2 too");

    let mut stream = tokio::net::TcpStream::connect(h.address).await.unwrap();
    let request = format!(
        "GET /sandbox/{ID}/8080/ws?cap={token} HTTP/1.1\r\nHost: {HOST}\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n"
    );
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        stream.read_exact(&mut byte).await.unwrap();
        head.push(byte[0]);
    }
    let head = String::from_utf8(head).unwrap().to_ascii_lowercase();
    assert!(head.starts_with("http/1.1 101"), "{head}");
    assert!(head.contains("upgrade: websocket"), "{head}");
    assert!(
        head.contains("sec-websocket-accept: s3pplmbitxaq9kygzzhzrbk+xoo="),
        "{head}"
    );
    let connect = seen.lock().last().cloned().unwrap();
    assert_eq!(connect.method, Method::CONNECT);
    assert_eq!(connect.protocol.as_deref(), Some("websocket"));
    assert_eq!(connect.target, format!("/internal/v1/ingress/{ID}/8080/ws"));
    assert!(
        connect.sealed,
        "an extended CONNECT is sealed as the GET it stands for"
    );
    stream.write_all(b"over h2").await.unwrap();
    let mut echoed = [0u8; 7];
    tokio::time::timeout(Duration::from_secs(5), stream.read_exact(&mut echoed))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(&echoed, b"over h2");
}

#[tokio::test]
async fn an_upgrade_without_an_accept_value_is_not_answered_as_an_open_websocket() {
    let pki = Pki::new();
    let (address, _seen) = tls_owner(&pki.identity("owner")).await;
    let control = FakeControl::default();
    control.route_tag_to(&format!("https://127.0.0.1:{}", address.port()));
    let h = start(
        control,
        Options {
            identity: Some(pki.identity("ingress")),
            ..Options::default()
        },
    )
    .await;
    let raw = get(
        h.address,
        HOST,
        &path_target(8080, "/no-accept", &ticket(ID, 8080)),
        &[
            "Upgrade: websocket",
            "Connection: Upgrade",
            "Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==",
            "Sec-WebSocket-Version: 13",
        ],
    )
    .await;
    assert_eq!(raw.status, 504, "{raw:?}");
    assert_eq!(raw.code(), "outcome_unknown");
}

#[tokio::test]
async fn a_tls_owner_without_an_identity_is_passed_over() {
    let pki = Pki::new();
    let (address, seen) = tls_owner(&pki.identity("owner")).await;
    let control = FakeControl::default();
    control.route_tag_to(&format!("https://127.0.0.1:{}", address.port()));
    let h = start(control, Options::default()).await;
    let raw = get(
        h.address,
        HOST,
        &path_target(8080, "/", &ticket(ID, 8080)),
        &[],
    )
    .await;
    assert_eq!(raw.status, 503);
    assert_eq!(raw.code(), "owner_unavailable");
    assert!(seen.lock().is_empty());
}

/// Counts the connections to an address where nobody speaks TLS: `keeps` holds each open in
/// silence, else it is closed at once.
async fn no_tls(keeps: bool) -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!(
        "https://127.0.0.1:{}",
        listener.local_addr().unwrap().port()
    );
    let dials = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&dials);
    tokio::spawn(async move {
        let mut held = Vec::new();
        while let Ok((stream, _)) = listener.accept().await {
            counted.fetch_add(1, Ordering::SeqCst);
            if keeps {
                held.push(stream);
            }
        }
    });
    (origin, dials)
}

#[tokio::test]
async fn a_client_that_leaves_during_the_shared_dial_fails_no_other() {
    let pki = Pki::new();
    let (address, seen) =
        tls_owner_that(&pki.identity("owner"), Duration::from_millis(200), 0).await;
    let control = FakeControl::default();
    control.route_tag_to(&format!("https://127.0.0.1:{}", address.port()));
    let h = start(
        control,
        Options {
            identity: Some(pki.identity("ingress")),
            connect_timeout: Duration::from_secs(2),
            ..Options::default()
        },
    )
    .await;
    let target = path_target(8080, "/", &ticket(ID, 8080));
    let mut first = tokio::net::TcpStream::connect(h.address).await.unwrap();
    first
        .write_all(format!("GET {target} HTTP/1.1\r\nHost: {HOST}\r\n\r\n").as_bytes())
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    let others: Vec<_> = (0..15)
        .map(|_| {
            let (address, target) = (h.address, target.clone());
            tokio::spawn(async move { get(address, HOST, &target, &[]).await })
        })
        .collect();
    tokio::time::sleep(Duration::from_millis(30)).await;
    drop(first);
    for other in others {
        let raw = other.await.unwrap();
        assert_eq!(raw.status, 200, "{raw:?}");
    }
    assert_eq!(h.control.asked(), 0, "the owner was well the whole time");
    assert!(h.ingress.owners().peers().is_empty());
    assert_eq!(seen.lock().len(), 15);
}

#[tokio::test]
async fn an_owner_that_starts_no_tls_costs_one_connect_bound() {
    let pki = Pki::new();
    let (hung, dials) = no_tls(true).await;
    let current = fake_owner().await;
    let control = FakeControl::default();
    control.route_tag_to(&hung);
    control.answer_owner(&current.origin());
    let h = start(
        control,
        Options {
            identity: Some(pki.identity("ingress")),
            connect_timeout: Duration::from_millis(300),
            ..Options::default()
        },
    )
    .await;
    let body = "x".repeat(1024);
    let target = path_target(8080, "/", &ticket(ID, 8080));
    let started = std::time::Instant::now();
    let raw = post(h.address, HOST, &target, &[], &body).await;
    let took = started.elapsed();
    assert_eq!(raw.status, 200, "{raw:?}");
    assert_eq!((current.count(), current.last().body.len()), (1, 1024));
    assert_eq!(dials.load(Ordering::SeqCst), 1);
    assert!(took >= Duration::from_millis(300), "{took:?}");
    assert!(took < Duration::from_millis(1_500), "{took:?}");
}

#[tokio::test]
async fn a_dead_node_is_dialled_once_for_all_its_sandboxes() {
    let pki = Pki::new();
    let (dead, dials) = no_tls(false).await;
    let current = fake_owner().await;
    let control = FakeControl::default();
    control.route_tag_to(&dead);
    control.answer_owner(&current.origin());
    let h = start(
        control,
        Options {
            identity: Some(pki.identity("ingress")),
            ..Options::default()
        },
    )
    .await;
    let started = std::time::Instant::now();
    for n in 0..60 {
        let raw = get(h.address, HOST, &target_of(&sibling(n)), &[]).await;
        assert_eq!(raw.status, 200, "{raw:?}");
    }
    // One dial starts the memory, and each second that passes ends it once.
    let seconds = usize::try_from(started.elapsed().as_secs()).unwrap();
    let dials = dials.load(Ordering::SeqCst);
    assert!(dials <= 1 + seconds, "{dials} dials in {seconds} s");
    assert_eq!(h.control.asked(), 60, "one question for each sandbox");
}

#[tokio::test]
async fn a_node_that_lost_one_connection_still_serves_all_its_sandboxes() {
    let pki = Pki::new();
    let (address, seen) = tls_owner_that(&pki.identity("owner"), Duration::ZERO, 1).await;
    let origin = format!("https://127.0.0.1:{}", address.port());
    let control = FakeControl::default();
    control.route_tag_to(&origin);
    control.answer_owner(&origin);
    let h = start(
        control,
        Options {
            identity: Some(pki.identity("ingress")),
            ..Options::default()
        },
    )
    .await;
    // The request that met the lost connection knows no other owner; the client sends it again.
    let raw = get(h.address, HOST, &target_of(&sibling(0)), &[]).await;
    assert_eq!(
        (raw.status, raw.code().as_str()),
        (503, "owner_unavailable")
    );
    for n in 0..60 {
        let raw = get(h.address, HOST, &target_of(&sibling(n)), &[]).await;
        assert_eq!(raw.status, 200, "{raw:?}");
    }
    assert_eq!(seen.lock().len(), 60);
}

/// The bytes that [`flood`] handed to its connection.
static FLOODED: AtomicUsize = AtomicUsize::new(0);

/// A body that does not end, as fast as it is read.
fn flood() -> OwnerBody {
    let (mut sender, body) = http_body_util::channel::Channel::<Bytes, std::io::Error>::new(1);
    tokio::spawn(async move {
        let piece = Bytes::from(vec![b'x'; 16 * 1024]);
        while sender.send_data(piece.clone()).await.is_ok() {
            FLOODED.fetch_add(piece.len(), Ordering::SeqCst);
        }
    });
    body.boxed()
}

/// An address that leads to `address`, and the count of its connections.
async fn counted(address: SocketAddr) -> (SocketAddr, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let front = listener.local_addr().unwrap();
    let accepted = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&accepted);
    tokio::spawn(async move {
        while let Ok((mut near, _)) = listener.accept().await {
            count.fetch_add(1, Ordering::SeqCst);
            tokio::spawn(async move {
                let mut far = tokio::net::TcpStream::connect(address).await.unwrap();
                let _ = tokio::io::copy_bidirectional(&mut near, &mut far).await;
            });
        }
    });
    (front, accepted)
}

/// A TLS cell with one owner, which counts its connections.
async fn one_tls_owner() -> (Harness, Arc<Mutex<Vec<TlsSeen>>>, Arc<AtomicUsize>) {
    let pki = Pki::new();
    let (address, seen) = tls_owner(&pki.identity("owner")).await;
    let (front, accepted) = counted(address).await;
    let control = FakeControl::default();
    control.route_tag_to(&format!("https://127.0.0.1:{}", front.port()));
    let options = Options {
        identity: Some(pki.identity("ingress")),
        ..Options::default()
    };
    (start(control, options).await, seen, accepted)
}

#[tokio::test]
async fn two_websockets_of_a_sandbox_share_one_connection_to_its_owner() {
    let (h, seen, accepted) = one_tls_owner().await;
    let target = path_target(8080, "/ws", &ticket(ID, 8080));
    let request = format!(
        "GET {target} HTTP/1.1\r\nHost: {HOST}\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n"
    );
    let mut open = Vec::new();
    for _ in 0..2 {
        let mut stream = tokio::net::TcpStream::connect(h.address).await.unwrap();
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut head = Vec::new();
        while !head.ends_with(b"\r\n\r\n") {
            head.push(stream.read_u8().await.unwrap());
        }
        assert!(head.starts_with(b"HTTP/1.1 101"));
        open.push(stream);
    }
    for (stream, said) in open.iter_mut().zip([b"one", b"two"]) {
        stream.write_all(said).await.unwrap();
    }
    for (stream, said) in open.iter_mut().zip([b"one", b"two"]).rev() {
        let mut echoed = [0; 3];
        stream.read_exact(&mut echoed).await.unwrap();
        assert_eq!(&echoed, said);
    }
    assert_eq!(seen.lock().len(), 2);
    assert_eq!(accepted.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn an_ingress_takes_no_more_of_an_answer_than_its_client_reads_and_one_window() {
    let (h, _seen, _accepted) = one_tls_owner().await;
    let target = path_target(8080, "/flood", &ticket(ID, 8080));
    let mut client = tokio::net::TcpStream::connect(h.address).await.unwrap();
    let request = format!("GET {target} HTTP/1.1\r\nHost: {HOST}\r\n\r\n");
    client.write_all(request.as_bytes()).await.unwrap();
    // One byte at a time, until the owner's side stands still.
    let mut held = usize::MAX;
    let began = std::time::Instant::now();
    while held != FLOODED.load(Ordering::SeqCst) || held == 0 {
        held = FLOODED.load(Ordering::SeqCst);
        client.read_u8().await.unwrap();
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(began.elapsed() < Duration::from_secs(10), "{held} bytes");
    }
    // What the sockets of this host hold between the three is in it.
    println!("{held} bytes on their way to a client that does not read");
    assert!(
        held < 4 * 1024 * 1024 + sockets_hold(),
        "{held} bytes on a host whose sockets hold {}",
        sockets_hold()
    );
}

/// What the kernel may hold of an answer on its two hops, where it lets a socket's buffers grow and
/// says how far (Linux: the last figure of `tcp_rmem` and `tcp_wmem`).
fn sockets_hold() -> usize {
    let most = |name: &str| {
        let bounds = std::fs::read_to_string(format!("/proc/sys/net/ipv4/{name}"));
        let last = bounds
            .ok()
            .and_then(|b| b.split_whitespace().last()?.parse().ok());
        last.unwrap_or(0usize)
    };
    2 * (most("tcp_rmem") + most("tcp_wmem"))
}
