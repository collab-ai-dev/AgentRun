//! The gateway between a fake browser and a fake owner with a fake desktop guest behind it: the
//! first frame, the owner's port stream, the X.224 negotiation, the pinned TLS, the relay, the
//! refusals, revocation on close and fork, and the bounds.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use agentrun_desktop_protocol::{
    CertificatePin, CleanPathAnswer, CleanPathError, CleanPathPdu, CleanPathRequest,
    CleanPathResponse, DesktopProxyAccess, GatewayClose, NEGOTIATION_ERROR, RDCLEANPATH_VERSION_1,
    RDP_DESTINATION, Secret, TARGET_UNREACHABLE_ERROR, TLS_ALERT_BAD_CERTIFICATE,
    TLS_HANDSHAKE_FAILED_ERROR,
};
use agentrun_dp_desktop_gateway::{
    Assets, FileSettings, GUEST_ADDRESS, Gateway, SdkPortConnector, Settings,
};
use futures_util::{SinkExt, StreamExt};
use rcgen::{CertificateParams, KeyPair};
use rustls::ServerConfig;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Mutex, Notify};
use tokio_rustls::TlsAcceptor;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::{self, Message};

const ORIGIN: &str = "https://desktop.example.com";
const SANDBOX: &str = "ar1-t0a1b2c3-0000000000000000000000001-n0000001";
const TICKET: &str = "atk1.payload.signature";

/// An X.224 connection request asking for TLS, CredSSP and CredSSP with the early result.
const X224_REQUEST: [u8; 19] = [
    0x03, 0x00, 0x00, 0x13, 0x0e, 0xe0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x08, 0x00, 0x0b,
    0x00, 0x00, 0x00,
];

fn confirm(kind: u8, value: u32) -> Vec<u8> {
    let mut pdu = vec![
        0x03, 0x00, 0x00, 0x13, 0x0e, 0xd0, 0x00, 0x00, 0x12, 0x34, 0x00,
    ];
    pdu.extend([kind, 0x00, 0x08, 0x00]);
    pdu.extend(value.to_le_bytes());
    pdu
}

/// A guest listener's identity: a self-signed certificate, as the Windows helper makes one.
struct Identity {
    der: CertificateDer<'static>,
    key: PrivateKeyDer<'static>,
}

impl Identity {
    fn new() -> Arc<Self> {
        let key = KeyPair::generate().unwrap();
        let cert = CertificateParams::new(vec!["desktop".to_string()])
            .unwrap()
            .self_signed(&key)
            .unwrap();
        Arc::new(Identity {
            der: cert.der().clone(),
            key: PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key.serialize_der())),
        })
    }

    fn pin(&self) -> CertificatePin {
        CertificatePin::of_certificate(self.der.as_ref())
    }

    fn acceptor(&self) -> TlsAcceptor {
        let config =
            ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
                .with_safe_default_protocol_versions()
                .unwrap()
                .with_no_client_auth()
                .with_single_cert(vec![self.der.clone()], self.key.clone_key())
                .unwrap();
        TlsAcceptor::from(Arc::new(config))
    }
}

/// How the fake guest answers the X.224 request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Negotiation {
    /// Selects CredSSP.
    Nla,
    /// Selects plain TLS: no network-level authentication.
    TlsOnly,
    /// Refuses the negotiation.
    Failure,
    /// Answers a confirm over the handshake bound.
    Oversized,
}

/// The fake desktop guest behind the owner's port forwarder: the RDP listener's X.224 and TLS,
/// then an echo of every byte until it is told to revoke the transport.
struct Guest {
    identity: Mutex<Arc<Identity>>,
    negotiation: Mutex<Negotiation>,
    revoke: Notify,
    connections: AtomicUsize,
    live: AtomicUsize,
    requests: Mutex<Vec<Vec<u8>>>,
}

impl Guest {
    fn new() -> Arc<Self> {
        Arc::new(Guest {
            identity: Mutex::new(Identity::new()),
            negotiation: Mutex::new(Negotiation::Nla),
            revoke: Notify::new(),
            connections: AtomicUsize::new(0),
            live: AtomicUsize::new(0),
            requests: Mutex::new(Vec::new()),
        })
    }

    async fn pin(&self) -> CertificatePin {
        self.identity.lock().await.pin()
    }

    /// A close or a fork: the copied certificate and key are replaced.
    async fn rotate(&self) {
        *self.identity.lock().await = Identity::new();
    }

    async fn serve(&self, mut stream: TcpStream) {
        self.connections.fetch_add(1, Ordering::SeqCst);
        let mut header = [0u8; 4];
        if stream.read_exact(&mut header).await.is_err() {
            return;
        }
        let len = usize::from(u16::from_be_bytes([header[2], header[3]]));
        let mut request = header.to_vec();
        request.resize(len.max(4), 0);
        if stream.read_exact(&mut request[4..]).await.is_err() {
            return;
        }
        self.requests.lock().await.push(request);
        let negotiation = *self.negotiation.lock().await;
        let answer = match negotiation {
            Negotiation::Nla => confirm(0x02, 0x2),
            Negotiation::TlsOnly => confirm(0x02, 0x1),
            Negotiation::Failure => confirm(0x03, 0x5),
            Negotiation::Oversized => {
                let mut pdu = vec![0x03, 0x00, 0x7f, 0xff];
                pdu.resize(0x7fff, 0);
                pdu
            }
        };
        if stream.write_all(&answer).await.is_err() || negotiation != Negotiation::Nla {
            return;
        }
        let acceptor = self.identity.lock().await.acceptor();
        let Ok(mut tls) = acceptor.accept(stream).await else {
            return;
        };
        self.live.fetch_add(1, Ordering::SeqCst);
        let mut buffer = vec![0u8; 64 << 10];
        loop {
            tokio::select! {
                read = tls.read(&mut buffer) => match read {
                    Ok(0) | Err(_) => break,
                    Ok(read) => {
                        if tls.write_all(&buffer[..read]).await.is_err() {
                            break;
                        }
                        let _ = tls.flush().await;
                    }
                },
                () = self.revoke.notified() => {
                    let _ = tls.shutdown().await;
                    break;
                }
            }
        }
        self.live.fetch_sub(1, Ordering::SeqCst);
    }
}

/// The fake owner: owner ingress's port route, which checks the ticket and answers `101` before
/// it hands the stream to the guest.
struct Owner {
    address: SocketAddr,
    guest: Arc<Guest>,
    requests: AtomicUsize,
    bearers: Mutex<Vec<String>>,
}

impl Owner {
    async fn start(guest: Arc<Guest>) -> Arc<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let owner = Arc::new(Owner {
            address: listener.local_addr().unwrap(),
            guest,
            requests: AtomicUsize::new(0),
            bearers: Mutex::new(Vec::new()),
        });
        let serving = Arc::clone(&owner);
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let owner = Arc::clone(&serving);
                tokio::spawn(async move { owner.handle(stream).await });
            }
        });
        owner
    }

    fn endpoint(&self) -> String {
        format!("http://{}", self.address)
    }

    async fn handle(&self, mut stream: TcpStream) {
        let mut head = Vec::new();
        let mut byte = [0u8; 1];
        while !head.ends_with(b"\r\n\r\n") && head.len() < 16 << 10 {
            if stream.read_exact(&mut byte).await.is_err() {
                return;
            }
            head.push(byte[0]);
        }
        self.requests.fetch_add(1, Ordering::SeqCst);
        let head = String::from_utf8(head).unwrap();
        let mut lines = head.split("\r\n");
        let request_line = lines.next().unwrap().to_string();
        let mut bearer = String::new();
        let mut upgrade = String::new();
        for line in lines {
            if let Some((name, value)) = line.split_once(':') {
                match name.to_ascii_lowercase().as_str() {
                    "authorization" => bearer = value.trim().to_string(),
                    "upgrade" => upgrade = value.trim().to_string(),
                    _ => {}
                }
            }
        }
        self.bearers.lock().await.push(bearer.clone());
        let expected = format!("GET /v1/sandboxes/{SANDBOX}/ports/3389 HTTP/1.1");
        if request_line != expected || upgrade != "agentrun-vsock" {
            let _ = stream
                .write_all(b"HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\n\r\n")
                .await;
            return;
        }
        if bearer != format!("Bearer {TICKET}") {
            let body = r#"{"code":"invalid_capability","message":"the ticket is invalid","retryable":false,"request_id":"00000000-0000-7000-8000-000000000000"}"#;
            let answer = format!(
                "HTTP/1.1 401 Unauthorized\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(answer.as_bytes()).await;
            return;
        }
        if stream
            .write_all(
                b"HTTP/1.1 101 Switching Protocols\r\nconnection: upgrade\r\nupgrade: agentrun-vsock\r\n\r\n",
            )
            .await
            .is_err()
        {
            return;
        }
        self.guest.serve(stream).await;
    }
}

/// A CA certificate's PEM: the owner client trusts only it, so no test reads the host's roots.
fn owner_ca_pem() -> String {
    let key = KeyPair::generate().unwrap();
    let mut params = CertificateParams::new(Vec::<String>::new()).unwrap();
    params.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
    params.self_signed(&key).unwrap().pem()
}

struct Harness {
    gateway: Arc<Gateway<SdkPortConnector>>,
    address: SocketAddr,
    owner: Arc<Owner>,
    guest: Arc<Guest>,
    _assets: tempfile::TempDir,
}

impl Harness {
    async fn start(tune: impl FnOnce(&mut Settings)) -> Self {
        Harness::start_with_owner(tune, None).await
    }

    async fn start_with_owner(
        tune: impl FnOnce(&mut Settings),
        owner_endpoint: Option<String>,
    ) -> Self {
        let guest = Guest::new();
        let owner = Owner::start(Arc::clone(&guest)).await;
        let assets = tempfile::tempdir().unwrap();
        std::fs::write(assets.path().join("index.html"), "<!doctype html>").unwrap();
        let endpoint = owner_endpoint.unwrap_or_else(|| owner.endpoint());
        let text = format!(
            "browser_origin = {ORIGIN:?}\nowner_endpoints = [{endpoint:?}]\nassets_dir = {:?}\n",
            assets.path().display().to_string()
        );
        let mut settings = FileSettings::parse(&text).unwrap().settle().unwrap();
        settings.limits.io_timeout = Duration::from_secs(3);
        settings.limits.heartbeat = Duration::from_secs(2);
        tune(&mut settings);
        let loaded = Assets::load(
            &settings.assets_dir,
            settings.browser_origin.socket_origin(),
        )
        .unwrap();
        let connector = SdkPortConnector::new(
            &endpoint,
            Some(owner_ca_pem().as_bytes()),
            settings.limits.io_timeout,
        )
        .unwrap();
        let gateway = Gateway::new(settings, connector, loaded);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let router = gateway.router();
        tokio::spawn(async move {
            axum::serve(listener, router).await.unwrap();
        });
        Harness {
            gateway,
            address,
            owner,
            guest,
            _assets: assets,
        }
    }

    async fn access(&self) -> DesktopProxyAccess {
        DesktopProxyAccess {
            sandbox_id: SANDBOX.to_string(),
            data_plane_endpoint: self.owner.endpoint(),
            connect_ticket: Secret::new(TICKET),
            certificate_sha256: self.guest.pin().await,
        }
    }

    async fn browser(&self, origin: Option<&str>) -> Result<Browser, tungstenite::Error> {
        let stream = TcpStream::connect(self.address).await.unwrap();
        let mut request = format!("ws://{}/connect", self.address)
            .into_client_request()
            .unwrap();
        if let Some(origin) = origin {
            request
                .headers_mut()
                .insert("origin", origin.parse().unwrap());
        }
        tokio_tungstenite::client_async(request, stream)
            .await
            .map(|(socket, _)| socket)
    }

    /// A browser whose session is negotiated, and the gateway's response.
    async fn session(&self) -> (Browser, CleanPathResponse) {
        let mut browser = self.browser(Some(ORIGIN)).await.unwrap();
        let first = CleanPathRequest::new(&self.access().await, X224_REQUEST.to_vec()).unwrap();
        send(&mut browser, first.encode()).await;
        match answer(&mut browser).await {
            CleanPathAnswer::Response(response) => (browser, response),
            refused => panic!("refused: {refused:?}"),
        }
    }

    /// Sends `frame` as the first frame and answers the gateway's RDCleanPath refusal.
    async fn refused_with(&self, frame: Vec<u8>) -> CleanPathAnswer {
        let mut browser = self.browser(Some(ORIGIN)).await.unwrap();
        send(&mut browser, frame).await;
        let answer = answer(&mut browser).await;
        assert!(
            !matches!(answer, CleanPathAnswer::Response(_)),
            "not refused"
        );
        let close = closed(&mut browser).await;
        assert_eq!(close, Some(GatewayClose::Refused.code()));
        answer
    }

    /// Sends `frame` as the first frame and answers the gateway's RDCleanPath error.
    async fn refused(&self, frame: Vec<u8>) -> CleanPathError {
        match self.refused_with(frame).await {
            CleanPathAnswer::Error(error) => error,
            other => panic!("not a plain error: {other:?}"),
        }
    }

    async fn idle(&self) {
        assert!(
            self.gateway.drained(Duration::from_secs(5)).await,
            "sessions are still open"
        );
    }
}

type Browser = WebSocketStream<TcpStream>;

async fn send(browser: &mut Browser, bytes: Vec<u8>) {
    browser.send(Message::Binary(bytes.into())).await.unwrap();
}

/// The next binary message, pings and pongs skipped.
async fn binary(browser: &mut Browser) -> Vec<u8> {
    loop {
        let message = tokio::time::timeout(Duration::from_secs(5), browser.next())
            .await
            .expect("no message within 5 s")
            .expect("the socket ended")
            .expect("the socket failed");
        match message {
            Message::Binary(bytes) => return bytes.to_vec(),
            Message::Ping(_) | Message::Pong(_) => {}
            other => panic!("not a binary message: {other:?}"),
        }
    }
}

async fn answer(browser: &mut Browser) -> CleanPathAnswer {
    CleanPathAnswer::decode(&binary(browser).await).unwrap()
}

/// Reads until the socket closes; answers the close code. A binary message before the close is
/// a failure: the gateway sends no RDP byte after a relay ends.
async fn closed(browser: &mut Browser) -> Option<u16> {
    loop {
        let next = tokio::time::timeout(Duration::from_secs(10), browser.next())
            .await
            .expect("no close within 10 s");
        match next {
            None | Some(Err(_)) => return None,
            Some(Ok(Message::Close(frame))) => return frame.map(|frame| u16::from(frame.code)),
            Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
            Some(Ok(other)) => panic!("a message after the end: {other:?}"),
        }
    }
}

async fn echo(browser: &mut Browser, payload: &[u8]) {
    send(browser, payload.to_vec()).await;
    let mut received = Vec::new();
    while received.len() < payload.len() {
        received.extend(binary(browser).await);
    }
    assert_eq!(received, payload);
}

#[tokio::test]
async fn a_session_negotiates_pinned_tls_and_relays_both_ways() {
    let harness = Harness::start(|_| {}).await;
    let (mut browser, response) = harness.session().await;
    assert_eq!(response.x224_connection_response, confirm(0x02, 0x2));
    let pin = harness.guest.pin().await;
    assert_eq!(response.server_cert_chain.len(), 1);
    assert!(response.matches(&pin));
    assert_eq!(response.server_addr, GUEST_ADDRESS);

    // The owner saw the ticket as a bearer on the RDP port route, and the guest the X.224 request
    // as the browser sent it.
    assert_eq!(
        *harness.owner.bearers.lock().await,
        vec![format!("Bearer {TICKET}")]
    );
    assert_eq!(
        *harness.guest.requests.lock().await,
        vec![X224_REQUEST.to_vec()]
    );
    assert_eq!(harness.gateway.sessions(), 1);

    echo(&mut browser, b"credssp bytes").await;
    let large: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
    echo(&mut browser, &large).await;

    browser.close(None).await.unwrap();
    harness.idle().await;
    assert_eq!(harness.guest.live.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn a_reconnect_opens_another_transport_to_the_retained_desktop() {
    let harness = Harness::start(|_| {}).await;
    for round in 0..3u8 {
        let (mut browser, _) = harness.session().await;
        echo(&mut browser, &[round; 16]).await;
        drop(browser);
        harness.idle().await;
    }
    assert_eq!(harness.guest.connections.load(Ordering::SeqCst), 3);
}

#[tokio::test]
async fn a_revoked_transport_ends_the_relay_with_a_fixed_reason_and_no_further_byte() {
    let harness = Harness::start(|_| {}).await;
    let (mut browser, _) = harness.session().await;
    echo(&mut browser, b"before").await;
    // The helper's fork or close disconnects the copied transport.
    harness.guest.revoke.notify_one();
    assert_eq!(
        closed(&mut browser).await,
        Some(GatewayClose::GuestClosed.code())
    );
    harness.idle().await;
}

#[tokio::test]
async fn after_a_close_or_fork_the_old_access_fails_the_pin() {
    let harness = Harness::start(|_| {}).await;
    let old = harness.access().await;
    let (mut browser, _) = harness.session().await;
    harness.guest.revoke.notify_one();
    assert_eq!(
        closed(&mut browser).await,
        Some(GatewayClose::GuestClosed.code())
    );
    // The revocation deleted the certificate; the desktop now serves another.
    harness.guest.rotate().await;
    let first = CleanPathRequest::new(&old, X224_REQUEST.to_vec()).unwrap();
    let error = harness.refused(first.encode()).await;
    assert_eq!(error.tls_alert_code, Some(TLS_ALERT_BAD_CERTIFICATE));
    assert_eq!(error.error_code, TLS_HANDSHAKE_FAILED_ERROR);
    // A child grant's descriptor carries the new pin, which connects.
    let (mut browser, response) = harness.session().await;
    assert!(response.matches(&harness.guest.pin().await));
    echo(&mut browser, b"new grant").await;
    harness.idle_after(browser).await;
}

impl Harness {
    async fn idle_after(&self, mut browser: Browser) {
        browser.close(None).await.unwrap();
        self.idle().await;
    }
}

#[tokio::test]
async fn only_the_configured_origin_opens_a_socket() {
    let harness = Harness::start(|_| {}).await;
    for origin in [
        None,
        Some("https://evil.example.com"),
        Some("https://desktop.example.com/"),
    ] {
        let refused = harness.browser(origin).await.unwrap_err();
        let tungstenite::Error::Http(response) = refused else {
            panic!("not an HTTP refusal: {refused:?}");
        };
        assert_eq!(response.status(), 403, "{origin:?}");
    }
    assert_eq!(harness.owner.requests.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn admission_is_bounded_and_released_when_a_session_ends() {
    let harness = Harness::start(|settings| settings.limits.max_connections = 1).await;
    let (browser, _) = harness.session().await;
    let refused = harness.browser(Some(ORIGIN)).await.unwrap_err();
    let tungstenite::Error::Http(response) = refused else {
        panic!("not an HTTP refusal: {refused:?}");
    };
    assert_eq!(response.status(), 503);
    assert_eq!(response.headers()["retry-after"], "1");
    harness.idle_after(browser).await;
    let (browser, _) = harness.session().await;
    harness.idle_after(browser).await;
}

fn request_pdu(access: &DesktopProxyAccess) -> CleanPathPdu {
    CleanPathPdu {
        version: RDCLEANPATH_VERSION_1,
        destination: Some(RDP_DESTINATION.to_string()),
        proxy_auth: Some(access.encode().unwrap()),
        x224_connection_pdu: Some(X224_REQUEST.to_vec()),
        ..CleanPathPdu::default()
    }
}

#[tokio::test]
async fn a_first_frame_that_breaks_the_contract_is_refused_before_the_owner() {
    let harness = Harness::start(|_| {}).await;
    let access = harness.access().await;
    let mut cases: Vec<(&str, Vec<u8>, CleanPathError)> = Vec::new();
    let bad_request = CleanPathError::http(400);
    cases.push(("garbage", b"not der".to_vec(), bad_request));
    let mut pdu = request_pdu(&access);
    pdu.destination = Some("10.0.0.5:3389".to_string());
    cases.push(("an arbitrary destination", pdu.encode(), bad_request));
    let mut pdu = request_pdu(&access);
    pdu.preconnection_blob = Some("vmconnect".to_string());
    cases.push(("a preconnection blob", pdu.encode(), bad_request));
    let mut pdu = request_pdu(&access);
    pdu.server_auth = Some("override".to_string());
    cases.push((
        "a server-authentication override",
        pdu.encode(),
        bad_request,
    ));
    let mut pdu = request_pdu(&access);
    pdu.server_addr = Some("10.0.0.5:3389".to_string());
    cases.push(("a server address", pdu.encode(), bad_request));
    let mut pdu = request_pdu(&access);
    pdu.server_cert_chain = Some(vec![b"chain".to_vec()]);
    cases.push(("a certificate chain", pdu.encode(), bad_request));
    let mut pdu = request_pdu(&access);
    pdu.proxy_auth = Some(Secret::new("{\"not\":\"an access\"}"));
    cases.push(("an invalid access", pdu.encode(), bad_request));
    let mut pdu = request_pdu(&access);
    pdu.proxy_auth = Some(Secret::new("x".repeat(17 << 10)));
    cases.push(("an oversized first frame", pdu.encode(), bad_request));
    let foreign = DesktopProxyAccess {
        data_plane_endpoint: "http://203.0.113.9:8443".to_string(),
        ..access.clone()
    };
    cases.push((
        "an unconfigured owner endpoint",
        request_pdu(&foreign).encode(),
        CleanPathError::http(403),
    ));
    let no_nla = [
        0x03, 0x00, 0x00, 0x13, 0x0e, 0xe0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x08, 0x00,
        0x01, 0x00, 0x00, 0x00,
    ];
    cases.push((
        "an X.224 request without NLA",
        CleanPathRequest::new(&access, no_nla.to_vec())
            .unwrap()
            .encode(),
        CleanPathError::negotiation(),
    ));
    for (name, frame, expected) in cases {
        assert_eq!(harness.refused(frame).await, expected, "{name}");
    }
    assert_eq!(harness.owner.requests.load(Ordering::SeqCst), 0);

    // A text first frame.
    let mut browser = harness.browser(Some(ORIGIN)).await.unwrap();
    browser.send(Message::Text("hello".into())).await.unwrap();
    let CleanPathAnswer::Error(error) = answer(&mut browser).await else {
        panic!("not refused");
    };
    assert_eq!(error, bad_request);
    harness.idle().await;
}

#[tokio::test]
async fn the_owner_verifies_the_ticket_and_its_refusal_reaches_the_browser() {
    let harness = Harness::start(|_| {}).await;
    let access = DesktopProxyAccess {
        connect_ticket: Secret::new("atk1.forged.ticket"),
        ..harness.access().await
    };
    let first = CleanPathRequest::new(&access, X224_REQUEST.to_vec()).unwrap();
    let error = harness.refused(first.encode()).await;
    assert_eq!(error, CleanPathError::http(401));
    assert_eq!(harness.owner.requests.load(Ordering::SeqCst), 1);
    assert_eq!(harness.guest.connections.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn an_unreachable_owner_is_a_gateway_error() {
    let closed = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", closed.local_addr().unwrap());
    drop(closed);
    let harness = Harness::start_with_owner(|_| {}, Some(endpoint.clone())).await;
    let access = DesktopProxyAccess {
        data_plane_endpoint: endpoint,
        ..harness.access().await
    };
    let first = CleanPathRequest::new(&access, X224_REQUEST.to_vec()).unwrap();
    assert_eq!(
        harness.refused(first.encode()).await,
        CleanPathError::http(502).with_code(TARGET_UNREACHABLE_ERROR)
    );
}

#[tokio::test]
async fn the_guest_must_select_nla_within_the_handshake_bound() {
    let harness = Harness::start(|_| {}).await;
    let first = CleanPathRequest::new(&harness.access().await, X224_REQUEST.to_vec())
        .unwrap()
        .encode();
    // A confirm that refuses reaches the browser beside a negotiation error, for its RDP client
    // to read why.
    for (negotiation, expected) in [
        (
            Negotiation::TlsOnly,
            CleanPathAnswer::NegotiationRefused {
                x224_connection_response: confirm(0x02, 0x1),
            },
        ),
        (
            Negotiation::Failure,
            CleanPathAnswer::NegotiationRefused {
                x224_connection_response: confirm(0x03, 0x5),
            },
        ),
        (
            Negotiation::Oversized,
            CleanPathAnswer::Error(CleanPathError::http(502)),
        ),
    ] {
        *harness.guest.negotiation.lock().await = negotiation;
        let answer = harness.refused_with(first.clone()).await;
        assert_eq!(answer, expected, "{negotiation:?}");
    }
    assert_eq!(CleanPathError::negotiation().error_code, NEGOTIATION_ERROR);
    assert_eq!(harness.guest.live.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn a_silent_browser_is_released_by_the_heartbeat() {
    let harness =
        Harness::start(|settings| settings.limits.heartbeat = Duration::from_millis(200)).await;
    let (mut browser, _) = harness.session().await;
    // The browser reads nothing, so it answers no ping.
    harness.idle().await;
    assert_eq!(
        closed(&mut browser).await,
        Some(GatewayClose::BrowserSilent.code())
    );
}

#[tokio::test]
async fn a_browser_that_answers_pings_stays_connected() {
    let harness =
        Harness::start(|settings| settings.limits.heartbeat = Duration::from_millis(100)).await;
    let (mut browser, _) = harness.session().await;
    for _ in 0..10 {
        // Reading answers the pings that arrived.
        let _ = tokio::time::timeout(Duration::from_millis(60), browser.next()).await;
    }
    echo(&mut browser, b"still here").await;
    harness.idle_after(browser).await;
}

#[tokio::test]
async fn a_message_over_the_bound_closes_the_relay() {
    let harness = Harness::start(|settings| settings.limits.message_bytes = 64 << 10).await;
    let (mut browser, _) = harness.session().await;
    let _ = browser
        .send(Message::Binary(vec![0u8; 100 << 10].into()))
        .await;
    assert_eq!(
        closed(&mut browser).await,
        Some(GatewayClose::MessageTooLarge.code())
    );
    harness.idle().await;
}

#[tokio::test]
async fn a_text_message_in_the_relay_is_refused() {
    let harness = Harness::start(|_| {}).await;
    let (mut browser, _) = harness.session().await;
    browser.send(Message::Text("rdp".into())).await.unwrap();
    assert_eq!(
        closed(&mut browser).await,
        Some(GatewayClose::UnsupportedMessage.code())
    );
    harness.idle().await;
}

#[tokio::test]
async fn a_stopping_gateway_closes_every_session() {
    let harness = Harness::start(|_| {}).await;
    let (mut browser, _) = harness.session().await;
    harness.gateway.stop();
    assert_eq!(
        closed(&mut browser).await,
        Some(GatewayClose::GatewayStopping.code())
    );
    harness.idle().await;
    let refused = harness.browser(Some(ORIGIN)).await.unwrap_err();
    assert!(matches!(refused, tungstenite::Error::Http(response) if response.status() == 503));
}

#[tokio::test]
async fn the_page_is_served_from_the_gateway() {
    let harness = Harness::start(|_| {}).await;
    let mut stream = TcpStream::connect(harness.address).await.unwrap();
    stream
        .write_all(b"GET / HTTP/1.1\r\nhost: gateway\r\nconnection: close\r\n\r\n")
        .await
        .unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).await.unwrap();
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    let lower = answer.to_ascii_lowercase();
    assert!(lower.contains("permissions-policy: camera=(), microphone=(), clipboard-read=()"));
    assert!(lower.contains("x-agentrun-request-id:"));
    assert!(answer.ends_with("<!doctype html>"));
}
