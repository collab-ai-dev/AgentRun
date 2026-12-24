#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Mutual-TLS handshakes over local sockets, with generated certificates.

use std::convert::Infallible;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use agentrun_tls::{
    AddressRule, CallerRole, ConnectorSettings, GrpcChannel, HopIdentity, HopListener, HopPeer,
    IdentityFiles, ListenerMode, ListenerSettings, NODE_NAME, PeerCertificates, PeerDemand,
    PeerGuard, PooledConnector, Transport,
};
use axum::extract::ConnectInfo;
use bytes::Bytes;
use http::{Request, StatusCode};
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper_util::rt::{TokioExecutor, TokioIo};
use rcgen::{
    BasicConstraints, CertificateParams, DnType, ExtendedKeyUsagePurpose, IsCa, Issuer, KeyPair,
    KeyUsagePurpose, SanType,
};
use rustls::pki_types::ServerName;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tower::Service;

const PATIENCE: Duration = Duration::from_secs(20);

struct Pki {
    ca_pem: String,
    issuer: Issuer<'static, KeyPair>,
}

struct Leaf {
    certificate: String,
    key: String,
}

impl Pki {
    fn new(name: &str) -> Self {
        let mut params = CertificateParams::new(Vec::<String>::new()).unwrap();
        params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        params.distinguished_name.push(DnType::CommonName, name);
        params.key_usages = vec![
            KeyUsagePurpose::KeyCertSign,
            KeyUsagePurpose::CrlSign,
            KeyUsagePurpose::DigitalSignature,
        ];
        let key = KeyPair::generate().unwrap();
        let certificate = params.self_signed(&key).unwrap();
        Self {
            ca_pem: certificate.pem(),
            issuer: Issuer::new(params, key),
        }
    }

    fn leaf(&self, name: &str) -> Leaf {
        let mut params = CertificateParams::new(vec!["localhost".to_owned()]).unwrap();
        params.subject_alt_names.extend([
            SanType::IpAddress("127.0.0.1".parse().unwrap()),
            SanType::URI(format!("{NODE_NAME}{name}").try_into().unwrap()),
        ]);
        params.distinguished_name.push(DnType::CommonName, name);
        params.extended_key_usages = vec![
            ExtendedKeyUsagePurpose::ServerAuth,
            ExtendedKeyUsagePurpose::ClientAuth,
        ];
        let key = KeyPair::generate().unwrap();
        let certificate = params.signed_by(&key, &self.issuer).unwrap();
        Leaf {
            certificate: certificate.pem(),
            key: key.serialize_pem(),
        }
    }

    fn identity(&self, name: &str) -> HopIdentity {
        let leaf = self.leaf(name);
        HopIdentity::from_pem(
            leaf.certificate.as_bytes(),
            leaf.key.as_bytes(),
            self.ca_pem.as_bytes(),
        )
        .unwrap()
    }
}

/// A server that answers every request on every connection its listener accepts with what it
/// saw: the path, the authority, the transport and whether the peer showed a certificate.
struct Server {
    address: SocketAddr,
    connections: Arc<AtomicUsize>,
    peers: tokio::sync::mpsc::UnboundedReceiver<HopPeer>,
}

async fn serve(mut listener: HopListener) -> Server {
    let address = listener.local_addr();
    let connections = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&connections);
    let (peers_tx, peers) = tokio::sync::mpsc::unbounded_channel();
    tokio::spawn(async move {
        while let Some(connection) = listener.accept().await {
            counted.fetch_add(1, Ordering::SeqCst);
            let peer = connection.peer.clone();
            let _ = peers_tx.send(peer.clone());
            tokio::spawn(async move {
                let service = service_fn(move |request: Request<Incoming>| {
                    let peer = peer.clone();
                    async move {
                        let authority = request
                            .uri()
                            .authority()
                            .map(ToString::to_string)
                            .or_else(|| {
                                request
                                    .headers()
                                    .get(http::header::HOST)
                                    .and_then(|host| host.to_str().ok())
                                    .map(str::to_owned)
                            })
                            .unwrap_or_default();
                        let text = format!(
                            "path={} authority={} transport={:?} certificate={} version={:?}",
                            request.uri().path(),
                            authority,
                            peer.transport,
                            peer.has_certificate(),
                            request.version(),
                        );
                        Ok::<_, Infallible>(http::Response::new(Full::new(Bytes::from(text))))
                    }
                });
                let _ = hyper_util::server::conn::auto::Builder::new(TokioExecutor::new())
                    .serve_connection(TokioIo::new(connection.stream), service)
                    .await;
            });
        }
    });
    Server {
        address,
        connections,
        peers,
    }
}

async fn listen(mode: ListenerMode, peers: PeerCertificates, identity: &HopIdentity) -> Server {
    let listener = HopListener::bind(
        "127.0.0.1:0".parse().unwrap(),
        ListenerSettings::new(mode, peers),
        Some(identity.clone()),
    )
    .await
    .unwrap();
    serve(listener).await
}

async fn get(pool: &PooledConnector<Full<Bytes>>, uri: String) -> Result<String, String> {
    let request = Request::get(uri).body(Full::new(Bytes::new())).unwrap();
    let response = tokio::time::timeout(PATIENCE, pool.request(request))
        .await
        .unwrap()
        .map_err(|error| format!("{error:?}"))?;
    assert_eq!(response.status(), StatusCode::OK);
    let body = response.into_body().collect().await.unwrap().to_bytes();
    Ok(String::from_utf8(body.to_vec()).unwrap())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn mutual_tls_carries_http2_over_one_kept_connection() {
    let pki = Pki::new("cell ca");
    let node = pki.identity("node");
    let mut server = listen(ListenerMode::Tls, PeerCertificates::Required, &node).await;
    let pool = PooledConnector::new(pki.identity("api-server"), ConnectorSettings::default());

    let port = server.address.port();
    let first = get(
        &pool,
        format!("https://localhost:{port}/internal/v1/sandboxes/a"),
    )
    .await
    .unwrap();
    assert!(first.contains("path=/internal/v1/sandboxes/a"), "{first}");
    assert!(first.contains("transport=Tls"), "{first}");
    assert!(first.contains("certificate=true"), "{first}");
    assert!(first.contains("version=HTTP/2.0"), "{first}");

    // Concurrent requests share the kept connection: no request waits for a handshake.
    let requests: Vec<_> = (0..16)
        .map(|index| {
            let pool = pool.clone();
            tokio::spawn(async move {
                get(&pool, format!("https://localhost:{port}/livez/{index}")).await
            })
        })
        .collect();
    for request in requests {
        assert!(request.await.unwrap().unwrap().contains("/livez/"));
    }
    assert_eq!(server.connections.load(Ordering::SeqCst), 1);

    let peer = server.peers.recv().await.unwrap();
    assert!(peer.speaks_h2());
    assert!(CallerRole::NodeControl.admitted(&peer));

    // An address works as the server name too: the certificate names 127.0.0.1.
    let by_address = get(&pool, format!("https://127.0.0.1:{port}/x"))
        .await
        .unwrap();
    assert!(by_address.contains("certificate=true"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_old_connection_gets_no_new_request_and_keeps_those_it_has() {
    let pki = Pki::new("cell ca");
    let node = pki.identity("node");
    let listener = HopListener::bind(
        "127.0.0.1:0".parse().unwrap(),
        ListenerSettings::new(ListenerMode::Tls, PeerCertificates::Required),
        Some(node.clone()),
    )
    .await
    .unwrap();
    let port = listener.local_addr().port();
    // Each connection numbers itself; `/held` answers when it is let go.
    let release = Arc::new(tokio::sync::Notify::new());
    let held = Arc::clone(&release);
    tokio::spawn(async move {
        let mut listener = listener;
        let mut number = 0;
        while let Some(connection) = listener.accept().await {
            number += 1;
            let held = Arc::clone(&held);
            tokio::spawn(async move {
                let service = service_fn(move |request: Request<Incoming>| {
                    let held = Arc::clone(&held);
                    async move {
                        if request.uri().path() == "/held" {
                            held.notified().await;
                        }
                        let text = Bytes::from(number.to_string());
                        Ok::<_, Infallible>(http::Response::new(Full::new(text)))
                    }
                });
                let _ = hyper_util::server::conn::auto::Builder::new(TokioExecutor::new())
                    .serve_connection(TokioIo::new(connection.stream), service)
                    .await;
            });
        }
    });
    let pool = PooledConnector::new(
        pki.identity("api-server"),
        ConnectorSettings {
            max_age: Duration::from_secs(1),
            ..ConnectorSettings::default()
        },
    );
    let ask = |path: &str| get_owned(&pool, format!("https://localhost:{port}{path}"));
    assert_eq!(ask("/x").await, "1");
    let open = tokio::spawn(ask("/held"));
    assert_eq!(ask("/x").await, "1");
    tokio::time::sleep(Duration::from_millis(1_200)).await;
    // The request that finds the connection old still goes out on it and waits for no handshake.
    assert_eq!(ask("/x").await, "1");
    tokio::time::timeout(PATIENCE, async {
        while ask("/x").await != "2" {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await
    .unwrap();
    release.notify_one();
    assert_eq!(open.await.unwrap(), "1");
}

fn get_owned(
    pool: &PooledConnector<Full<Bytes>>,
    uri: String,
) -> impl Future<Output = String> + Send + 'static {
    let pool = pool.clone();
    async move { get(&pool, uri).await.unwrap() }
}

/// Asks each peer for one name, at the addresses of a rule.
#[derive(Debug)]
struct Asks {
    addresses: Arc<AddressRule>,
    name: Option<&'static str>,
}

impl PeerGuard for Asks {
    fn demand(&self, _: &http::Uri) -> Option<PeerDemand> {
        Some(PeerDemand {
            addresses: Arc::clone(&self.addresses),
            name: self.name.map(|name| format!("{NODE_NAME}{name}")),
        })
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_peer_that_stated_its_address_is_asked_for_its_place_and_its_name() {
    let pki = Pki::new("cell ca");
    let node = pki.identity("node-a");
    let server = listen(ListenerMode::Tls, PeerCertificates::Required, &node).await;
    let ask = async |port, name, own_host| {
        let addresses = Arc::new(AddressRule {
            own_host,
            ..AddressRule::default()
        });
        let pool = PooledConnector::guarded(
            pki.identity("api-server"),
            ConnectorSettings::default(),
            Some(Arc::new(Asks { addresses, name })),
        );
        // Twice: the second dial resumes the session of the first.
        let first = get(&pool, format!("https://localhost:{port}/x")).await;
        let again = get(&pool, format!("https://127.0.0.1:{port}/x")).await;
        assert_eq!(first.is_ok(), again.is_ok());
        first
    };
    let port = server.address.port();
    ask(port, None, true).await.unwrap();
    ask(port, Some("node-a"), true).await.unwrap();
    // Another node of the cell has a certificate of the same CA, and this address names node-b.
    let other = ask(port, Some("node-b"), true).await.unwrap_err();
    assert!(other.contains("does not carry the name"), "{other}");
    let unasked = listen(ListenerMode::Tls, PeerCertificates::Required, &node).await;
    let port = unasked.address.port();
    let away = ask(port, Some("node-a"), false).await.unwrap_err();
    assert!(
        away.contains("no address that this process may dial"),
        "{away}"
    );
    assert_eq!(unasked.connections.load(Ordering::SeqCst), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_required_listener_refuses_a_peer_without_a_certificate() {
    let pki = Pki::new("cell ca");
    let node = pki.identity("node");
    let server = listen(ListenerMode::Tls, PeerCertificates::Required, &node).await;

    // A client that trusts the CA but shows no certificate.
    let mut roots = rustls::RootCertStore::empty();
    roots.add(node_ca_der(&pki)).unwrap();
    let anonymous = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_protocol_versions(&[&rustls::version::TLS13])
    .unwrap()
    .with_root_certificates(roots)
    .with_no_client_auth();
    let tcp = tokio::net::TcpStream::connect(server.address)
        .await
        .unwrap();
    let connector = tokio_rustls::TlsConnector::from(Arc::new(anonymous));
    let outcome = tokio::time::timeout(PATIENCE, async {
        let mut tls = connector
            .connect(ServerName::try_from("localhost").unwrap(), tcp)
            .await?;
        // In TLS 1.3 the server's refusal of the client arrives after the client's finish.
        tls.write_all(b"GET / HTTP/1.1\r\n\r\n").await?;
        let mut answer = Vec::new();
        tls.read_to_end(&mut answer).await?;
        Ok::<_, std::io::Error>(answer)
    })
    .await
    .unwrap();
    match outcome {
        Err(_) => {}
        Ok(answer) => assert!(answer.is_empty(), "served a peer without a certificate"),
    }
    assert_eq!(server.connections.load(Ordering::SeqCst), 0);
}

fn node_ca_der(pki: &Pki) -> rustls::pki_types::CertificateDer<'static> {
    use rustls::pki_types::pem::PemObject;
    rustls::pki_types::CertificateDer::from_pem_slice(pki.ca_pem.as_bytes()).unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_peer_of_another_ca_is_refused_both_ways() {
    let cell = Pki::new("cell ca");
    let stranger = Pki::new("another ca");
    let server = listen(
        ListenerMode::Tls,
        PeerCertificates::WherePresented,
        &cell.identity("node"),
    )
    .await;
    let port = server.address.port();
    // The intruder does not trust the node's certificate.
    let pool = PooledConnector::new(stranger.identity("intruder"), ConnectorSettings::default());
    let refused = get(&pool, format!("https://localhost:{port}/"))
        .await
        .unwrap_err();
    assert!(
        refused.contains("Handshake") || refused.contains("Connect"),
        "{refused}"
    );

    // A client that trusts the node but shows another CA's certificate is refused by the node.
    let leaf = stranger.leaf("intruder");
    let mut roots = rustls::RootCertStore::empty();
    roots.add(node_ca_der(&cell)).unwrap();
    let chain = {
        use rustls::pki_types::pem::PemObject;
        rustls::pki_types::CertificateDer::pem_slice_iter(leaf.certificate.as_bytes())
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
    };
    let key = {
        use rustls::pki_types::pem::PemObject;
        rustls::pki_types::PrivateKeyDer::from_pem_slice(leaf.key.as_bytes()).unwrap()
    };
    let config = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_protocol_versions(&[&rustls::version::TLS13])
    .unwrap()
    .with_root_certificates(roots)
    .with_client_auth_cert(chain, key)
    .unwrap();
    let tcp = tokio::net::TcpStream::connect(server.address)
        .await
        .unwrap();
    let outcome = tokio::time::timeout(PATIENCE, async {
        let mut tls = tokio_rustls::TlsConnector::from(Arc::new(config))
            .connect(ServerName::try_from("localhost").unwrap(), tcp)
            .await?;
        tls.write_all(b"GET / HTTP/1.1\r\n\r\n").await?;
        let mut answer = Vec::new();
        tls.read_to_end(&mut answer).await?;
        Ok::<_, std::io::Error>(answer)
    })
    .await
    .unwrap();
    match outcome {
        Err(_) => {}
        Ok(answer) => assert!(answer.is_empty(), "served a certificate of another CA"),
    }
    assert_eq!(server.connections.load(Ordering::SeqCst), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_where_presented_listener_serves_tenants_and_knows_platform_peers() {
    let pki = Pki::new("cell ca");
    let mut server = listen(
        ListenerMode::Tls,
        PeerCertificates::WherePresented,
        &pki.identity("api-server"),
    )
    .await;

    let mut roots = rustls::RootCertStore::empty();
    roots.add(node_ca_der(&pki)).unwrap();
    let mut tenant = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_protocol_versions(&[&rustls::version::TLS13])
    .unwrap()
    .with_root_certificates(roots)
    .with_no_client_auth();
    tenant.alpn_protocols = vec![b"http/1.1".to_vec()];
    let tcp = tokio::net::TcpStream::connect(server.address)
        .await
        .unwrap();
    let mut tls = tokio_rustls::TlsConnector::from(Arc::new(tenant))
        .connect(ServerName::try_from("localhost").unwrap(), tcp)
        .await
        .unwrap();
    tls.write_all(b"GET /v1/sandboxes HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
        .await
        .unwrap();
    let mut answer = String::new();
    tokio::time::timeout(PATIENCE, tls.read_to_string(&mut answer))
        .await
        .unwrap()
        .unwrap();
    assert!(answer.contains("certificate=false"), "{answer}");
    let tenant_peer = server.peers.recv().await.unwrap();
    assert_eq!(tenant_peer.transport, Transport::Tls);
    assert!(!tenant_peer.has_certificate());
    assert!(CallerRole::Tenant.admitted(&tenant_peer));
    assert!(!CallerRole::DataPlane.admitted(&tenant_peer));

    let pool = PooledConnector::new(pki.identity("ingress"), ConnectorSettings::default());
    let port = server.address.port();
    let platform = get(
        &pool,
        format!("https://localhost:{port}/internal/v1/owners"),
    )
    .await
    .unwrap();
    assert!(platform.contains("certificate=true"), "{platform}");
    let platform_peer = server.peers.recv().await.unwrap();
    assert!(CallerRole::DataPlane.admitted(&platform_peer));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_permissive_listener_serves_tls_and_cleartext() {
    let pki = Pki::new("cell ca");
    let mut server = listen(
        ListenerMode::Permissive,
        PeerCertificates::WherePresented,
        &pki.identity("node"),
    )
    .await;

    let mut cleartext = tokio::net::TcpStream::connect(server.address)
        .await
        .unwrap();
    cleartext
        .write_all(b"GET /plain HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
        .await
        .unwrap();
    let mut answer = String::new();
    tokio::time::timeout(PATIENCE, cleartext.read_to_string(&mut answer))
        .await
        .unwrap()
        .unwrap();
    assert!(answer.contains("path=/plain"), "{answer}");
    assert!(answer.contains("transport=Cleartext"), "{answer}");
    let plain_peer = server.peers.recv().await.unwrap();
    assert_eq!(plain_peer.transport, Transport::Cleartext);
    assert!(CallerRole::NodeControl.admitted(&plain_peer));

    let pool = PooledConnector::new(pki.identity("api-server"), ConnectorSettings::default());
    let port = server.address.port();
    let tls = get(&pool, format!("https://localhost:{port}/secure"))
        .await
        .unwrap();
    assert!(
        tls.contains("transport=Tls") && tls.contains("certificate=true"),
        "{tls}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_stalled_handshake_times_out_without_holding_up_others() {
    let pki = Pki::new("cell ca");
    let mut settings = ListenerSettings::new(ListenerMode::Tls, PeerCertificates::Required);
    settings.hello_timeout = Duration::from_millis(200);
    settings.handshakes = 2;
    let listener = HopListener::bind(
        "127.0.0.1:0".parse().unwrap(),
        settings,
        Some(pki.identity("node")),
    )
    .await
    .unwrap();
    let server = serve(listener).await;

    // A peer that connects and says nothing.
    let mut stalled = tokio::net::TcpStream::connect(server.address)
        .await
        .unwrap();
    let pool = PooledConnector::new(pki.identity("api-server"), ConnectorSettings::default());
    let port = server.address.port();
    assert!(
        get(&pool, format!("https://localhost:{port}/"))
            .await
            .unwrap()
            .contains("certificate=true")
    );
    // The stalled peer is closed once its handshake's time is up.
    let mut buffer = [0u8; 16];
    let read = tokio::time::timeout(PATIENCE, stalled.read(&mut buffer))
        .await
        .unwrap();
    assert!(matches!(read, Ok(0) | Err(_)), "{read:?}");
    assert_eq!(server.connections.load(Ordering::SeqCst), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_reloaded_identity_presents_its_new_certificate_to_new_connections() {
    use std::os::unix::fs::PermissionsExt;

    let pki = Pki::new("cell ca");
    let dir = tempfile::tempdir().unwrap();
    let files = IdentityFiles {
        certificate: dir.path().join("cert.pem"),
        key: dir.path().join("key.pem"),
        ca: dir.path().join("ca.pem"),
    };
    let install = |leaf: &Leaf| {
        std::fs::write(&files.certificate, &leaf.certificate).unwrap();
        std::fs::write(&files.key, &leaf.key).unwrap();
        std::fs::set_permissions(&files.key, std::fs::Permissions::from_mode(0o600)).unwrap();
        std::fs::write(&files.ca, &pki.ca_pem).unwrap();
    };
    install(&pki.leaf("first"));
    let client = HopIdentity::load(&files).unwrap();
    let first = client.certificate();
    let mut server = listen(
        ListenerMode::Tls,
        PeerCertificates::Required,
        &pki.identity("node"),
    )
    .await;
    let port = server.address.port();
    let pool = PooledConnector::new(client.clone(), ConnectorSettings::default());
    get(&pool, format!("https://localhost:{port}/"))
        .await
        .unwrap();
    assert_eq!(
        server.peers.recv().await.unwrap().certificate,
        Some(first.clone())
    );

    install(&pki.leaf("second"));
    client.reload().unwrap();
    let second = client.certificate();
    assert_ne!(first, second);
    // A new pool dials a new connection, which shows the new certificate.
    let fresh = PooledConnector::new(client, ConnectorSettings::default());
    get(&fresh, format!("https://localhost:{port}/"))
        .await
        .unwrap();
    assert_eq!(server.peers.recv().await.unwrap().certificate, Some(second));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_grpc_channel_sends_a_generated_client_s_path_to_its_origin() {
    let pki = Pki::new("cell ca");
    let server = listen(
        ListenerMode::Tls,
        PeerCertificates::Required,
        &pki.identity("node"),
    )
    .await;
    let port = server.address.port();
    let pool: PooledConnector<Full<Bytes>> =
        PooledConnector::new(pki.identity("api-server"), ConnectorSettings::default());
    let mut channel: GrpcChannel<Full<Bytes>> = pool
        .grpc(&format!("https://localhost:{port}").parse().unwrap())
        .unwrap();
    // A generated client names only the path.
    let request = Request::post("/agentrun.facts.v1.FactStream/Watch")
        .header(http::header::CONTENT_TYPE, "application/grpc")
        .body(Full::new(Bytes::new()))
        .unwrap();
    std::future::poll_fn(|cx| channel.poll_ready(cx))
        .await
        .unwrap();
    let response = tokio::time::timeout(PATIENCE, channel.call(request))
        .await
        .unwrap()
        .unwrap();
    let body = response.into_body().collect().await.unwrap().to_bytes();
    let text = String::from_utf8(body.to_vec()).unwrap();
    assert!(
        text.contains("path=/agentrun.facts.v1.FactStream/Watch"),
        "{text}"
    );
    assert!(
        text.contains(&format!("authority=localhost:{port}")),
        "{text}"
    );
    assert!(text.contains("version=HTTP/2.0"), "{text}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn axum_serves_a_router_over_a_hop_listener() {
    let pki = Pki::new("cell ca");
    let listener = HopListener::bind(
        "127.0.0.1:0".parse().unwrap(),
        ListenerSettings::new(ListenerMode::Tls, PeerCertificates::Required),
        Some(pki.identity("node")),
    )
    .await
    .unwrap();
    let port = listener.local_addr().port();
    let router = axum::Router::new().route(
        "/internal/v1/whoami",
        axum::routing::get(|ConnectInfo(peer): ConnectInfo<HopPeer>| async move {
            format!(
                "certificate={} node_control={}",
                peer.has_certificate(),
                CallerRole::NodeControl.admitted(&peer)
            )
        }),
    );
    tokio::spawn(async move {
        axum::serve(
            listener,
            router.into_make_service_with_connect_info::<HopPeer>(),
        )
        .await
    });
    let pool = PooledConnector::new(pki.identity("api-server"), ConnectorSettings::default());
    let answer = get(
        &pool,
        format!("https://localhost:{port}/internal/v1/whoami"),
    )
    .await
    .unwrap();
    assert_eq!(answer, "certificate=true node_control=true");
}
