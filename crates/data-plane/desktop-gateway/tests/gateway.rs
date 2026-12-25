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
use agentrun_dp_desktop_gateway::metrics::{METRICS, Step};
use agentrun_dp_desktop_gateway::{
    Assets, FileSettings, GUEST_ADDRESS, Gateway, OwnerEndpoints, OwnerSource, Owners, Peer, Phase,
    RelayEnd, SdkPortConnector, Settings,
};
use agentrun_http_server::{ServeBounds, Stop, TrustedProxies};
use futures_util::{SinkExt, StreamExt};
use rcgen::{CertificateParams, KeyPair};
use rustls::ServerConfig;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Mutex, Notify};
use tokio_rustls::TlsAcceptor;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::{self, Message};

const ORIGIN: &str = "https://desktop.example.com";
const SANDBOX: &str = "ar1-t0a1b2c3-0000000000000000000000001-n0000001";
const OTHER_SANDBOX: &str = "ar1-t0a1b2c3-0000000000000000000000002-n0000001";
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

/// What the guest does with its session beside giving back what it reads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Behaviour {
    /// Nothing else.
    #[default]
    Echo,
    /// Writes ten bytes, and then its stream breaks.
    TenBytesThenBreaks,
    /// Writes for as long as it is read, and reads.
    Flood,
    /// Writes a little every 50 ms, and reads nothing.
    Deaf,
}

/// The fake desktop guest behind the owner's port forwarder: the RDP listener's X.224 and TLS,
/// then an echo of every byte until it is told to revoke the transport.
struct Guest {
    identity: Mutex<Arc<Identity>>,
    negotiation: Mutex<Negotiation>,
    behaviour: Mutex<Behaviour>,
    revoke: Notify,
    /// The stream ends without a word of the guest.
    cut: Notify,
    /// Before the X.224 confirm, and before TLS.
    pace: Mutex<[Duration; 2]>,
    connections: AtomicUsize,
    live: AtomicUsize,
    /// What a flooding guest got rid of.
    written: AtomicUsize,
    requests: Mutex<Vec<Vec<u8>>>,
    /// What a guest that echoes read first inside its TLS.
    first_read: Mutex<Vec<u8>>,
}

impl Guest {
    fn new() -> Arc<Self> {
        Arc::new(Guest {
            identity: Mutex::new(Identity::new()),
            negotiation: Mutex::new(Negotiation::Nla),
            behaviour: Mutex::default(),
            revoke: Notify::new(),
            cut: Notify::new(),
            pace: Mutex::new([Duration::ZERO; 2]),
            connections: AtomicUsize::new(0),
            live: AtomicUsize::new(0),
            written: AtomicUsize::new(0),
            requests: Mutex::new(Vec::new()),
            first_read: Mutex::default(),
        })
    }

    async fn pin(&self) -> CertificatePin {
        self.identity.lock().await.pin()
    }

    /// A close or a fork: the copied certificate and key are replaced.
    async fn rotate(&self) {
        *self.identity.lock().await = Identity::new();
    }

    async fn serve<S: AsyncRead + AsyncWrite + Unpin>(&self, mut stream: S) {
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
        let [before_confirm, before_tls] = *self.pace.lock().await;
        tokio::time::sleep(before_confirm).await;
        if stream.write_all(&answer).await.is_err() || negotiation != Negotiation::Nla {
            return;
        }
        tokio::time::sleep(before_tls).await;
        let acceptor = self.identity.lock().await.acceptor();
        let Ok(mut tls) = acceptor.accept(stream).await else {
            return;
        };
        self.live.fetch_add(1, Ordering::SeqCst);
        let mut buffer = vec![0u8; 64 << 10];
        let behaviour = *self.behaviour.lock().await;
        match behaviour {
            Behaviour::Echo => {}
            Behaviour::TenBytesThenBreaks => {
                tls.write_all(&[7; 10]).await.unwrap();
                tls.flush().await.unwrap();
                tokio::time::sleep(Duration::from_millis(100)).await;
                self.live.fetch_sub(1, Ordering::SeqCst);
                return;
            }
            Behaviour::Flood => {
                let (mut read, mut write) = tokio::io::split(tls);
                let flood = async {
                    while write.write_all(&buffer).await.is_ok() {
                        self.written.fetch_add(buffer.len(), Ordering::SeqCst);
                    }
                };
                let mut sink = vec![0u8; 64 << 10];
                let drain = async { while read.read(&mut sink).await.is_ok_and(|n| n > 0) {} };
                tokio::join!(flood, drain);
                self.live.fetch_sub(1, Ordering::SeqCst);
                return;
            }
            Behaviour::Deaf => {
                while tls.write_all(&[7; 10]).await.is_ok() && tls.flush().await.is_ok() {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
                self.live.fetch_sub(1, Ordering::SeqCst);
                return;
            }
        }
        loop {
            tokio::select! {
                read = tls.read(&mut buffer) => match read {
                    Ok(0) | Err(_) => break,
                    Ok(read) => {
                        let mut first = self.first_read.lock().await;
                        if first.is_empty() {
                            first.extend_from_slice(&buffer[..read]);
                        }
                        drop(first);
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
                () = self.cut.notified() => break,
            }
        }
        self.live.fetch_sub(1, Ordering::SeqCst);
    }
}

/// The fake owner: owner ingress's port route, which checks the ticket and answers `101` before
/// it hands the stream to the guest.
struct Owner {
    address: SocketAddr,
    scheme: &'static str,
    guest: Arc<Guest>,
    requests: AtomicUsize,
    bearers: Mutex<Vec<String>>,
    heads: Mutex<Vec<String>>,
    /// Before the answer: the wake of a paused sandbox.
    wake: Mutex<Duration>,
    /// Requests whose client left before the answer.
    left: AtomicUsize,
}

impl Owner {
    async fn start(guest: Arc<Guest>, tls: Option<TlsAcceptor>) -> Arc<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let owner = Arc::new(Owner {
            address: listener.local_addr().unwrap(),
            scheme: if tls.is_some() { "https" } else { "http" },
            guest,
            requests: AtomicUsize::new(0),
            bearers: Mutex::new(Vec::new()),
            heads: Mutex::new(Vec::new()),
            wake: Mutex::new(Duration::ZERO),
            left: AtomicUsize::new(0),
        });
        let serving = Arc::clone(&owner);
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let owner = Arc::clone(&serving);
                let tls = tls.clone();
                tokio::spawn(async move {
                    match tls {
                        None => owner.handle(stream).await,
                        Some(tls) => {
                            if let Ok(stream) = tls.accept(stream).await {
                                owner.handle(stream).await;
                            }
                        }
                    }
                });
            }
        });
        owner
    }

    fn endpoint(&self) -> String {
        format!("{}://{}", self.scheme, self.address)
    }

    async fn handle<S: AsyncRead + AsyncWrite + Unpin>(&self, mut stream: S) {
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
        self.heads.lock().await.push(head.clone());
        let wake = *self.wake.lock().await;
        let mut byte = [0u8; 1];
        if let Ok(read) = tokio::time::timeout(wake, stream.read(&mut byte)).await {
            assert_eq!(read.unwrap_or(0), 0, "bytes before the answer");
            self.left.fetch_add(1, Ordering::SeqCst);
            return;
        }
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

/// The authority of the owners' certificates: the owner client trusts only it, so no test reads the
/// host's roots.
struct Authority {
    issuer: rcgen::Issuer<'static, KeyPair>,
    pem: String,
}

impl Authority {
    fn new() -> Self {
        let key = KeyPair::generate().unwrap();
        let mut params = CertificateParams::new(Vec::<String>::new()).unwrap();
        params.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
        let pem = params.self_signed(&key).unwrap().pem();
        Authority {
            issuer: rcgen::Issuer::new(params, key),
            pem,
        }
    }

    /// The TLS of an owner on this host.
    fn owner(&self) -> TlsAcceptor {
        let key = KeyPair::generate().unwrap();
        let params = CertificateParams::new(vec!["127.0.0.1".to_owned()]).unwrap();
        let certificate = params.signed_by(&key, &self.issuer).unwrap();
        let private = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key.serialize_der()));
        let config = ServerConfig::builder()
            .with_no_client_auth()
            .with_single_cert(vec![certificate.der().clone()], private)
            .unwrap();
        TlsAcceptor::from(Arc::new(config))
    }
}

struct Harness {
    gateway: Arc<Gateway<SdkPortConnector>>,
    address: SocketAddr,
    owner: Arc<Owner>,
    guest: Arc<Guest>,
    stop: Stop,
    _assets: tempfile::TempDir,
}

impl Harness {
    async fn start(tune: impl FnOnce(&mut Settings)) -> Self {
        Harness::start_with_owner(tune, None, None).await
    }

    /// Serves the page of `dir`, on the origin a browser on this host sees.
    async fn start_page(dir: &std::path::Path) -> Self {
        Harness::start_at(|_| {}, None, None, Some(dir)).await
    }

    async fn start_with_owner(
        tune: impl FnOnce(&mut Settings),
        owner_endpoint: Option<String>,
        owner_tls: Option<TlsAcceptor>,
    ) -> Self {
        Harness::start_at(tune, owner_endpoint, owner_tls, None).await
    }

    async fn start_at(
        tune: impl FnOnce(&mut Settings),
        owner_endpoint: Option<String>,
        owner_tls: Option<TlsAcceptor>,
        page: Option<&std::path::Path>,
    ) -> Self {
        // Its connections take the bound over: a kernel that holds megabytes for a slow viewer would
        // set the time of a test.
        let socket = tokio::net::TcpSocket::new_v4().unwrap();
        socket.set_send_buffer_size(64 << 10).unwrap();
        socket.bind("127.0.0.1:0".parse().unwrap()).unwrap();
        let listener = socket.listen(128).unwrap();
        let address = listener.local_addr().unwrap();
        let guest = Guest::new();
        let owner = Owner::start(Arc::clone(&guest), owner_tls).await;
        let assets = tempfile::tempdir().unwrap();
        std::fs::write(assets.path().join("index.html"), "<!doctype html>").unwrap();
        let endpoint = owner_endpoint.unwrap_or_else(|| owner.endpoint());
        let (origin, assets_dir) = match page {
            Some(dir) => (format!("http://{address}"), dir),
            None => (ORIGIN.to_string(), assets.path()),
        };
        let text = format!(
            "browser_origin = {origin:?}\nowner_endpoints = [{endpoint:?}]\nassets_dir = {:?}\n",
            assets_dir.display().to_string()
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
        let authority = Authority::new().pem;
        let connector =
            SdkPortConnector::new(Some(authority.as_bytes()), settings.limits.owner).unwrap();
        let owners = Owners::new(settings.owners.read().unwrap().unwrap());
        let gateway = Gateway::new(settings, owners, connector, loaded);
        let bounds = ServeBounds {
            connections: 512,
            head: Duration::from_secs(10),
            head_bytes: 16 << 10,
            idle: Duration::from_secs(75),
            stuck: Duration::from_secs(60),
        };
        let stop = Stop::default();
        tokio::spawn(agentrun_http_server::serve(
            listener,
            gateway.router(),
            bounds,
            stop.clone(),
            |peer: &SocketAddr, extensions: &mut http::Extensions| {
                extensions.insert(Peer(peer.ip()));
            },
        ));
        Harness {
            gateway,
            address,
            owner,
            guest,
            stop,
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
        self.browser_with("/connect", origin, &[]).await
    }

    /// The status of an upgrade that is refused.
    async fn refused_upgrade(&self, path: &str, headers: &[(&'static str, &str)]) -> u16 {
        match self.browser_with(path, Some(ORIGIN), headers).await {
            Err(tungstenite::Error::Http(response)) => response.status().as_u16(),
            other => panic!("not an HTTP refusal: {other:?}"),
        }
    }

    async fn browser_with(
        &self,
        path: &str,
        origin: Option<&str>,
        headers: &[(&'static str, &str)],
    ) -> Result<Browser, tungstenite::Error> {
        let stream = TcpStream::connect(self.address).await.unwrap();
        self.browser_over(stream, path, origin, headers).await
    }

    async fn browser_over(
        &self,
        stream: TcpStream,
        path: &str,
        origin: Option<&str>,
        headers: &[(&'static str, &str)],
    ) -> Result<Browser, tungstenite::Error> {
        let mut request = format!("ws://{}{path}", self.address)
            .into_client_request()
            .unwrap();
        if let Some(origin) = origin {
            request
                .headers_mut()
                .insert("origin", origin.parse().unwrap());
        }
        for (name, value) in headers {
            request.headers_mut().append(*name, value.parse().unwrap());
        }
        tokio_tungstenite::client_async(request, stream)
            .await
            .map(|(socket, _)| socket)
    }

    /// A browser whose session is negotiated, and the gateway's response.
    async fn session(&self) -> (Browser, CleanPathResponse) {
        self.session_with(None).await
    }

    /// A session of a browser whose kernel holds `unread` bytes at most for it.
    async fn session_with(&self, unread: Option<u32>) -> (Browser, CleanPathResponse) {
        let socket = tokio::net::TcpSocket::new_v4().unwrap();
        if let Some(bytes) = unread {
            socket.set_recv_buffer_size(bytes).unwrap();
        }
        let stream = socket.connect(self.address).await.unwrap();
        let mut browser = self
            .browser_over(stream, "/connect", Some(ORIGIN), &[])
            .await
            .unwrap();
        send(&mut browser, self.first().await).await;
        match answer(&mut browser).await {
            CleanPathAnswer::Response(response) => (browser, response),
            refused => panic!("refused: {refused:?}"),
        }
    }

    /// The first frame of a correct browser.
    async fn first(&self) -> Vec<u8> {
        let request = CleanPathRequest::new(&self.access().await, X224_REQUEST.to_vec());
        request.unwrap().encode()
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
            Some(Ok(Message::Close(frame))) => {
                // A browser answers a close by itself.
                let _ = browser.flush().await;
                return frame.map(|frame| u16::from(frame.code));
            }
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

/// A page has one origin, and a proxy that adds a second would let either count.
#[tokio::test]
async fn a_socket_has_one_origin_and_no_query() {
    let harness = Harness::start(|_| {}).await;
    let evil = "https://evil.example.com";
    assert_eq!(
        harness
            .refused_upgrade("/connect", &[("origin", evil)])
            .await,
        403
    );
    let refused = harness
        .browser_with("/connect", Some(evil), &[("origin", ORIGIN)])
        .await;
    assert!(matches!(refused, Err(tungstenite::Error::Http(response)) if response.status() == 403));
    assert_eq!(harness.refused_upgrade("/connect?ticket=x", &[]).await, 400);
}

#[tokio::test]
async fn sessions_are_bounded_and_their_places_come_back() {
    let harness = Harness::start(|settings| settings.limits.max_connections = 1).await;
    let (browser, _) = harness.session().await;
    // The owner is asked first: only an accepted ticket is worth a place.
    let refused = harness.refused(harness.first().await).await;
    assert_eq!(refused, CleanPathError::http(503));
    assert_eq!(harness.owner.requests.load(Ordering::SeqCst), 2);
    harness.idle_after(browser).await;
    let (browser, _) = harness.session().await;
    harness.idle_after(browser).await;

    let harness = Harness::start(|settings| settings.limits.max_sessions_per_sandbox = 1).await;
    let (browser, _) = harness.session().await;
    let refused = harness.refused(harness.first().await).await;
    assert_eq!(refused, CleanPathError::http(429));
    harness.idle_after(browser).await;
}

/// Sockets that say nothing take nothing from the sessions, and each is gone after the time of a
/// first frame.
#[tokio::test]
async fn silent_sockets_hold_no_session_and_not_for_long() {
    let harness = Harness::start(|settings| {
        settings.limits.max_negotiating = 8;
        settings.limits.first_frame = Duration::from_millis(600);
    })
    .await;
    let mut silent = Vec::new();
    for _ in 0..8 {
        silent.push(harness.browser(Some(ORIGIN)).await.unwrap());
    }
    assert_eq!(harness.gateway.sessions(), 0);
    assert_eq!(harness.refused_upgrade("/connect", &[]).await, 503);
    for mut browser in silent {
        let CleanPathAnswer::Error(error) = answer(&mut browser).await else {
            panic!("not refused");
        };
        assert_eq!(error, CleanPathError::http(504));
    }
    let (browser, _) = harness.session().await;
    harness.idle_after(browser).await;
}

/// Behind a proxy that names its clients one of them has a share of the places.
#[tokio::test]
async fn one_client_holds_a_share_of_the_negotiations() {
    let harness = Harness::start(|settings| {
        settings.trusted_proxies = TrustedProxies::new(vec!["127.0.0.0/8".parse().unwrap()]);
    })
    .await;
    let one = [("x-forwarded-for", "192.0.2.1")];
    let mut silent = Vec::new();
    for _ in 0..4 {
        silent.push(
            harness
                .browser_with("/connect", Some(ORIGIN), &one)
                .await
                .unwrap(),
        );
    }
    assert_eq!(harness.refused_upgrade("/connect", &one).await, 503);
    let other = [("x-forwarded-for", "192.0.2.2")];
    harness
        .browser_with("/connect", Some(ORIGIN), &other)
        .await
        .unwrap();
}

/// The time of a negotiation is one for all its steps, beside the owner's.
#[tokio::test]
async fn a_guest_that_is_slow_at_each_step_ends_the_negotiation_in_time() {
    let harness = Harness::start(|settings| {
        settings.limits.negotiation = Duration::from_millis(900);
    })
    .await;
    // A wake takes its time and does not count.
    *harness.owner.wake.lock().await = Duration::from_millis(1_200);
    *harness.guest.pace.lock().await = [Duration::from_millis(600); 2];
    let began = std::time::Instant::now();
    let error = harness.refused(harness.first().await).await;
    assert_eq!(error, CleanPathError::http(504));
    let took = began.elapsed();
    assert!(took >= Duration::from_millis(2_000), "{took:?}");
    assert!(took < Duration::from_millis(2_350), "{took:?}");
    harness.idle().await;
}

/// A browser that leaves while its sandbox wakes: the owner learns it at once.
#[tokio::test]
async fn a_browser_that_leaves_early_takes_its_request_with_it() {
    let harness = Harness::start(|_| {}).await;
    *harness.owner.wake.lock().await = Duration::from_secs(30);
    let mut browser = harness.browser(Some(ORIGIN)).await.unwrap();
    send(&mut browser, harness.first().await).await;
    while harness.owner.requests.load(Ordering::SeqCst) == 0 {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let left = std::time::Instant::now();
    drop(browser);
    harness.idle().await;
    while harness.owner.left.load(Ordering::SeqCst) == 0 {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(left.elapsed() < Duration::from_millis(500));
    assert_eq!(harness.guest.connections.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn a_browser_waits_for_the_answer_before_it_sends_more() {
    let harness = Harness::start(|_| {}).await;
    *harness.owner.wake.lock().await = Duration::from_millis(400);
    // A ping is no message.
    let mut browser = harness.browser(Some(ORIGIN)).await.unwrap();
    send(&mut browser, harness.first().await).await;
    browser
        .send(Message::Ping("still here".into()))
        .await
        .unwrap();
    assert!(matches!(
        answer(&mut browser).await,
        CleanPathAnswer::Response(_)
    ));
    harness.idle_after(browser).await;

    *harness.owner.wake.lock().await = Duration::from_secs(30);
    let mut browser = harness.browser(Some(ORIGIN)).await.unwrap();
    send(&mut browser, harness.first().await).await;
    send(&mut browser, b"too early".to_vec()).await;
    let CleanPathAnswer::Error(error) = answer(&mut browser).await else {
        panic!("not refused");
    };
    assert_eq!(error, CleanPathError::http(400));
    assert_eq!(
        closed(&mut browser).await,
        Some(GatewayClose::Refused.code())
    );
    harness.idle().await;
}

/// A still picture sends nothing for hours: the owner is asked for a bound of a day, and its log
/// can name the session.
#[tokio::test]
async fn the_owner_learns_the_streams_bound_and_the_sessions_name() {
    let harness = Harness::start(|_| {}).await;
    let (browser, _) = harness.session().await;
    let heads = harness.owner.heads.lock().await.clone();
    let header = |name: &str| {
        let lines = heads[0]
            .split("\r\n")
            .filter_map(|line| line.split_once(": "));
        let found = lines.filter(|(key, _)| key.eq_ignore_ascii_case(name));
        found.map(|(_, value)| value.to_owned()).collect::<Vec<_>>()
    };
    assert_eq!(header("x-agentrun-stream-idle-secs"), ["86400"]);
    let ids = header("x-agentrun-request-id");
    assert_eq!(ids.len(), 1);
    agentrun_identity::RequestId::parse(&ids[0]).unwrap();
    harness.idle_after(browser).await;
}

/// The node ended the stream, or the sandbox was paused: the desktop is still there.
#[tokio::test]
async fn a_cut_transport_is_not_the_guests_end() {
    let harness = Harness::start(|_| {}).await;
    let (mut browser, _) = harness.session().await;
    let before = METRICS.relay_ends_total.get(RelayEnd::TransportEnded);
    harness.guest.cut.notify_one();
    assert_eq!(
        closed(&mut browser).await,
        Some(GatewayClose::TransportEnded.code())
    );
    assert!(METRICS.relay_ends_total.get(RelayEnd::TransportEnded) > before);
    harness.idle().await;
}

/// A desktop has one connection: the guest ends the older one when another gets through.
#[tokio::test]
async fn a_session_that_another_replaced_says_so() {
    let harness = Harness::start(|_| {}).await;
    let (mut old, _) = harness.session().await;
    let (mut new, _) = harness.session().await;
    // The older connection waits for the word the longest, so it hears it.
    harness.guest.revoke.notify_one();
    assert_eq!(closed(&mut old).await, Some(GatewayClose::Replaced.code()));
    echo(&mut new, b"mine now").await;
    harness.guest.revoke.notify_one();
    assert_eq!(
        closed(&mut new).await,
        Some(GatewayClose::GuestClosed.code())
    );
    harness.idle().await;
}

/// An operator's change of the owners ends no session.
#[tokio::test]
async fn owners_change_while_sessions_run() {
    let harness = Harness::start(|_| {}).await;
    let (mut browser, _) = harness.session().await;
    let own = harness.owner.endpoint();
    let other = OwnerEndpoints::parse(&["http://192.0.2.1:8443".to_owned()]).unwrap();
    assert!(harness.gateway.owners().replace(other));
    let error = harness.refused(harness.first().await).await;
    assert_eq!(error, CleanPathError::http(403));
    echo(&mut browser, b"still here").await;
    let source = OwnerSource::List(OwnerEndpoints::parse(&[own]).unwrap());
    harness
        .gateway
        .owners()
        .replace(source.read().unwrap().unwrap());
    let (second, _) = harness.session().await;
    drop(second);
    harness.idle_after(browser).await;
}

/// Everything logged from now on, as text.
#[derive(Clone, Default)]
struct Log(Arc<std::sync::RwLock<Vec<u8>>>);

impl std::io::Write for Log {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.write().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// An operator finds a session by its ID in both logs, and no secret in either.
#[tokio::test]
async fn the_log_names_a_session_and_none_of_its_secrets() {
    let log = Log::default();
    let writer = log.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_env_filter("debug")
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .finish();
    // While one subscriber lives alone, a log line first reached by a thread of another test is
    // judged by that thread's subscriber, which is none, and stays off for every thread.
    let _second = tracing::Dispatch::new(tracing::subscriber::NoSubscriber::default());
    let _capture = tracing::subscriber::set_default(subscriber);
    let harness = Harness::start(|settings| {
        settings.trusted_proxies = TrustedProxies::new(vec!["127.0.0.0/8".parse().unwrap()]);
    })
    .await;
    let named = [("x-forwarded-for", "192.0.2.7")];
    let mut browser = harness
        .browser_with("/connect", Some(ORIGIN), &named)
        .await
        .unwrap();
    send(&mut browser, harness.first().await).await;
    assert!(matches!(
        answer(&mut browser).await,
        CleanPathAnswer::Response(_)
    ));
    harness.idle_after(browser).await;
    let pin = harness.guest.pin().await.to_hex();
    harness.guest.rotate().await;
    let stale = DesktopProxyAccess {
        certificate_sha256: CertificatePin::parse(&pin).unwrap(),
        ..harness.access().await
    };
    harness.refused(request_pdu(&stale).encode()).await;
    let forged = DesktopProxyAccess {
        connect_ticket: Secret::new("atk1.forged.ticket"),
        ..stale.clone()
    };
    harness.refused(request_pdu(&forged).encode()).await;
    harness.refused(b"not der".to_vec()).await;
    harness.idle().await;

    let text = String::from_utf8(log.0.read().unwrap().clone()).unwrap();
    let ended = text
        .lines()
        .find(|line| line.contains("desktop session ended"))
        .unwrap();
    let heads = harness.owner.heads.lock().await;
    let id = heads[0].split("x-agentrun-request-id: ").nth(1).unwrap();
    let id = id.split("\r\n").next().unwrap();
    for part in [id, SANDBOX, "192.0.2.7", "duration_ms", "browser_closed"] {
        assert!(ended.contains(part), "{part} in {ended}");
    }
    for refused in ["certificate_pin", "owner", "first_frame"] {
        assert!(
            text.contains(&format!("reason=\"{refused}\"")),
            "{refused} in {text}"
        );
    }
    for secret in [TICKET, "atk1.", pin.as_str(), "connect_ticket"] {
        assert!(!text.contains(secret), "{secret} in {text}");
    }
}

#[tokio::test]
async fn a_step_that_takes_long_is_seen() {
    let harness = Harness::start(|_| {}).await;
    let of = |step| METRICS.negotiation_seconds.count_of(step);
    let before = [Step::FirstFrame, Step::Owner, Step::X224, Step::Tls].map(of);
    let (browser, _) = harness.session().await;
    let after = [Step::FirstFrame, Step::Owner, Step::X224, Step::Tls].map(of);
    for (before, after) in before.iter().zip(after) {
        assert!(after > *before);
    }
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
    let harness = Harness::start_with_owner(|_| {}, Some(endpoint.clone()), None).await;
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
async fn a_silent_browser_is_released_after_its_silence() {
    let harness = Harness::start(|settings| {
        settings.limits.heartbeat = Duration::from_millis(100);
        settings.limits.silence = Duration::from_millis(800);
    })
    .await;
    let (mut browser, _) = harness.session().await;
    let began = std::time::Instant::now();
    // The browser reads nothing, so it answers no ping.
    harness.idle().await;
    let took = began.elapsed();
    assert!(took >= Duration::from_millis(700), "{took:?}");
    assert!(took < Duration::from_millis(1_300), "{took:?}");
    // Read as bytes: the answers of a WebSocket to the pings before the close would find the socket
    // closed.
    let mut left = Vec::new();
    browser.get_mut().read_to_end(&mut left).await.unwrap();
    let reason = GatewayClose::BrowserSilent;
    let mut close = vec![0x88, 2 + u8::try_from(reason.reason().len()).unwrap()];
    close.extend(reason.code().to_be_bytes());
    close.extend(reason.reason().as_bytes());
    assert!(left.ends_with(&close), "{left:?}");
}

/// A page moves its mouse until it read the close: what it sent meanwhile costs it no code, and
/// the code says whether to come back.
#[tokio::test]
async fn a_browser_that_sends_on_reads_why_it_was_closed() {
    let harness = Harness::start(|_| {}).await;
    let (mut old, _) = harness.session().await;
    let (_new, _) = harness.session().await;
    harness.guest.revoke.notify_one();
    for _ in 0..5 {
        tokio::time::sleep(Duration::from_millis(50)).await;
        send(&mut old, vec![1; 64]).await;
    }
    assert_eq!(closed(&mut old).await, Some(GatewayClose::Replaced.code()));
}

#[tokio::test]
async fn a_browser_that_answers_pings_stays_connected() {
    let harness = Harness::start(|settings| {
        settings.limits.heartbeat = Duration::from_millis(50);
        settings.limits.silence = Duration::from_millis(200);
    })
    .await;
    let (mut browser, _) = harness.session().await;
    for _ in 0..20 {
        // Reading answers the pings that arrived.
        let _ = tokio::time::timeout(Duration::from_millis(60), browser.next()).await;
    }
    echo(&mut browser, b"still here").await;
    harness.idle_after(browser).await;
}

/// The queue in front of a ping can be longer than the time between two pings: a slow viewer
/// answers late, and is there.
#[tokio::test]
async fn a_slow_viewer_is_not_a_silent_one() {
    let harness = Harness::start(|settings| {
        settings.limits.heartbeat = Duration::from_millis(100);
        settings.limits.silence = Duration::from_millis(1_500);
    })
    .await;
    // What the kernels between the two hold is a small part of the silence.
    let (mut browser, _) = harness.session_with(Some(64 << 10)).await;
    let payload = vec![7u8; 512 << 10];
    for _ in 0..4 {
        send(&mut browser, payload.clone()).await;
    }
    let mut received = 0;
    let began = std::time::Instant::now();
    while received < 4 * payload.len() {
        let len = binary(&mut browser).await.len();
        received += len;
        // About 1 MiB/s, however much comes as one message.
        tokio::time::sleep(Duration::from_micros(len as u64)).await;
    }
    assert!(began.elapsed() > Duration::from_millis(1_500));
    echo(&mut browser, b"still here").await;
    harness.idle_after(browser).await;
}

/// The buffer that a socket is read into is small, and bounds no message.
#[tokio::test]
async fn small_messages_come_in_order_and_a_large_one_whole() {
    let harness = Harness::start(|_| {}).await;
    let (browser, _) = harness.session().await;
    let whole: Vec<u8> = (0..1u32 << 20).map(|i| (i % 253) as u8).collect();
    let (mut sink, mut stream) = browser.split();
    let sending = async {
        sink.send(Message::Binary(whole.clone().into()))
            .await
            .unwrap();
        for event in 0..10_000u32 {
            let message = Message::Binary(event.to_be_bytes().repeat(5).into());
            sink.feed(message).await.unwrap();
        }
        sink.flush().await.unwrap();
    };
    let reading = async {
        let mut received = Vec::new();
        while received.len() < (1 << 20) + 200_000 {
            if let Message::Binary(bytes) = stream.next().await.unwrap().unwrap() {
                received.extend_from_slice(&bytes);
            }
        }
        received
    };
    let ((), received) = tokio::join!(sending, reading);
    assert!(received.starts_with(&whole));
    for (event, bytes) in received[1 << 20..].chunks_exact(20).enumerate() {
        let event = u32::try_from(event).unwrap();
        assert_eq!(bytes, event.to_be_bytes().repeat(5));
    }
    drop((sink, stream));
    harness.idle().await;
}

/// A frame that no WebSocket peer may send.
#[tokio::test]
async fn a_frame_with_a_reserved_bit_is_a_protocol_error() {
    let harness = Harness::start(|_| {}).await;
    let (mut browser, _) = harness.session().await;
    let stream = browser.get_mut();
    stream
        .write_all(&[0xc2, 0x81, 0, 0, 0, 0, 1])
        .await
        .unwrap();
    assert_eq!(
        closed(&mut browser).await,
        Some(GatewayClose::BrowserProtocol.code())
    );
    harness.idle().await;
}

/// The stream breaks after the guest's first bytes: they arrive, then the close, and between them
/// nothing that the protocol before the session would send.
#[tokio::test]
async fn a_broken_stream_ends_with_a_close_and_nothing_else() {
    let harness = Harness::start(|_| {}).await;
    *harness.guest.behaviour.lock().await = Behaviour::TenBytesThenBreaks;
    let (mut browser, _) = harness.session().await;
    assert_eq!(binary(&mut browser).await, [7; 10]);
    assert_eq!(
        closed(&mut browser).await,
        Some(GatewayClose::TransportEnded.code())
    );
    harness.idle().await;
}

/// A browser that stops reading holds what the sockets and the write buffer hold, for the time of
/// one write.
#[tokio::test]
async fn a_browser_that_stops_reading_ends_after_the_time_of_a_write() {
    let harness = Harness::start(|settings| {
        settings.limits.io_timeout = Duration::from_millis(800);
    })
    .await;
    *harness.guest.behaviour.lock().await = Behaviour::Flood;
    let before = METRICS.relay_ends_total.get(RelayEnd::WriteStalled);
    let (_still, _) = harness.session().await;
    let began = std::time::Instant::now();
    harness.idle().await;
    assert!(began.elapsed() >= Duration::from_millis(700));
    assert!(METRICS.relay_ends_total.get(RelayEnd::WriteStalled) > before);
    let written = harness.guest.written.load(Ordering::SeqCst);
    assert!(written < 32 << 20, "{written} bytes for nobody");
}

/// A guest that reads nothing: its picture comes through until the write to it is over its time.
#[tokio::test]
async fn a_guest_that_stops_reading_still_shows_its_picture() {
    let harness = Harness::start(|settings| {
        settings.limits.io_timeout = Duration::from_millis(1_000);
    })
    .await;
    *harness.guest.behaviour.lock().await = Behaviour::Deaf;
    let (browser, _) = harness.session().await;
    let (mut sink, mut stream) = browser.split();
    let sending = tokio::spawn(async move {
        for _ in 0..32 {
            let message = Message::Binary(vec![1u8; 512 << 10].into());
            if sink.send(message).await.is_err() {
                break;
            }
        }
        sink
    });
    let mut pictures = 0;
    let code = loop {
        match stream.next().await {
            Some(Ok(Message::Binary(_))) => pictures += 1,
            Some(Ok(Message::Close(frame))) => break frame.map(|frame| u16::from(frame.code)),
            Some(Ok(_)) => {}
            None | Some(Err(_)) => break None,
        }
    };
    assert!(pictures >= 10, "{pictures}");
    assert_eq!(code, Some(GatewayClose::WriteStalled.code()));
    harness.idle().await;
    sending.abort();
}

#[tokio::test]
async fn both_directions_carry_much_at_once() {
    const BYTES: usize = 50 << 20;
    let harness = Harness::start(|_| {}).await;
    let (browser, _) = harness.session().await;
    let (mut sink, mut stream) = browser.split();
    let chunk = |n: usize| vec![u8::try_from(n % 251).unwrap(); 256 << 10];
    let sending = async {
        for n in 0..BYTES / (256 << 10) {
            sink.send(Message::Binary(chunk(n).into())).await.unwrap();
        }
    };
    let reading = async {
        let mut at = 0;
        while at < BYTES {
            if let Message::Binary(bytes) = stream.next().await.unwrap().unwrap() {
                for byte in bytes.iter() {
                    assert_eq!(usize::from(*byte), (at / (256 << 10)) % 251, "at {at}");
                    at += 1;
                }
            }
        }
        at
    };
    let ((), read) = tokio::join!(sending, reading);
    assert_eq!(read, BYTES);
    drop((sink, stream));
    harness.idle().await;
}

/// An owner over TLS, under the operator's authority; another authority is no owner.
#[tokio::test]
async fn an_owner_proves_itself_to_the_gateway() {
    let authority = Authority::new();
    let harness = Harness::start_with_owner(|_| {}, None, Some(authority.owner())).await;
    let error = harness.refused(harness.first().await).await;
    assert_eq!(
        error,
        CleanPathError::http(502).with_code(TARGET_UNREACHABLE_ERROR)
    );
    let connector = harness.gateway.connector();
    connector.trust(Some(authority.pem.as_bytes())).unwrap();
    let (mut browser, _) = harness.session().await;
    echo(&mut browser, b"over TLS").await;
    harness.idle_after(browser).await;
}

#[tokio::test]
async fn a_message_over_the_bound_closes_the_relay() {
    let harness = Harness::start(|settings| settings.limits.message_bytes = 64 << 10).await;
    let (mut browser, _) = harness.session().await;
    echo(&mut browser, &[1u8; 64 << 10]).await;
    let _ = browser
        .send(Message::Binary(vec![0u8; (64 << 10) + 1].into()))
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

/// Ready, then not and still serving, then closing: a balancer has the time to look elsewhere.
#[tokio::test]
async fn a_stop_goes_through_its_phases() {
    use agentrun_dp_desktop_gateway::StopPhases;
    let harness = Harness::start(|settings| {
        settings.stop = StopPhases {
            lame_duck: Duration::from_millis(500),
            drain: Duration::from_millis(1_000),
            spread: Duration::from_millis(400),
            close: Duration::from_secs(5),
        };
    })
    .await;
    let mut running = Vec::new();
    for _ in 0..4 {
        running.push(harness.session().await.0);
    }
    let gateway = Arc::clone(&harness.gateway);
    let finish = harness.stop.finish.clone();
    let began = std::time::Instant::now();
    let stopping = tokio::spawn(async move { gateway.stop(|| finish.cancel()).await });
    while harness.gateway.phase() == Phase::Serving {
        tokio::task::yield_now().await;
    }
    // Not ready, and serving.
    let (late, _) = {
        let mut browser = harness.browser(Some(ORIGIN)).await.unwrap();
        browser.close(None).await.unwrap();
        (browser, ())
    };
    drop(late);
    while harness.gateway.phase() == Phase::LameDuck {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert_eq!(harness.gateway.phase(), Phase::Draining);
    assert_eq!(harness.refused_upgrade("/connect", &[]).await, 503);
    for browser in &mut running {
        echo(browser, b"drains").await;
    }
    for browser in &mut running {
        assert_eq!(
            closed(browser).await,
            Some(GatewayClose::GatewayStopping.code())
        );
    }
    assert_eq!(stopping.await.unwrap(), 0);
    let took = began.elapsed();
    assert!(took >= Duration::from_millis(1_500), "{took:?}");
    assert!(took < Duration::from_millis(2_600), "{took:?}");
    assert!(TcpStream::connect(harness.address).await.is_err());
}

/// A socket that negotiates is told at once: it holds no desktop.
#[tokio::test]
async fn a_stop_ends_a_negotiation_with_the_same_word() {
    let harness = Harness::start(|_| {}).await;
    // The guest has the request, and never confirms it.
    harness.guest.pace.lock().await[0] = Duration::from_secs(30);
    let mut browser = harness.browser(Some(ORIGIN)).await.unwrap();
    send(&mut browser, harness.first().await).await;
    while harness.guest.requests.lock().await.is_empty() {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    harness.gateway.close();
    assert_eq!(
        closed(&mut browser).await,
        Some(GatewayClose::GatewayStopping.code())
    );
    harness.idle().await;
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

    // A link whose ticket stands in the query, where proxies log it, opens nothing.
    let mut stream = TcpStream::connect(harness.address).await.unwrap();
    stream
        .write_all(b"GET /?ticket=x HTTP/1.1\r\nhost: gateway\r\nconnection: close\r\n\r\n")
        .await
        .unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).await.unwrap();
    assert!(answer.starts_with("HTTP/1.1 404"), "{answer}");
}

#[path = "drill/page.rs"]
mod page;
