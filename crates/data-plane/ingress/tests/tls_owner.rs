//! A TLS owner: pooled HTTP/2 over mutual TLS, with an upgrade carried as an extended CONNECT
//! stream whose `200` the ingress answers the client as `101`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use agentrun_tls::{HopIdentity, PeerCertificates};
use bytes::Bytes;
use http::{Method, Request, Response, StatusCode};
use http_body_util::Full;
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
) -> Result<Response<Full<Bytes>>, std::io::Error> {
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
        let mut response = Response::new(Full::new(Bytes::new()));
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
    let mut response = Response::new(Full::new(Bytes::from(format!("tls {target}"))));
    *response.status_mut() = StatusCode::OK;
    Ok(response)
}

async fn tls_owner(identity: &HopIdentity) -> (SocketAddr, Arc<Mutex<Vec<TlsSeen>>>) {
    let acceptor = TlsAcceptor::from(identity.server_config(PeerCertificates::Required));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let seen: Arc<Mutex<Vec<TlsSeen>>> = Arc::default();
    let kept = Arc::clone(&seen);
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let acceptor = acceptor.clone();
            let seen = Arc::clone(&kept);
            tokio::spawn(async move {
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
