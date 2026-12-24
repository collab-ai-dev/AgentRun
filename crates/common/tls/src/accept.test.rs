use std::os::unix::fs::PermissionsExt;
use std::time::{Duration, Instant};

use rustls::pki_types::ServerName;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_rustls::TlsConnector;

use super::*;
use crate::identity::{IdentityFiles, PeerCertificates};
use crate::listener::HopListener;
use crate::support::{Leaf, Pki};

/// The bounds of these tests: short waits, and none on one address, as every peer here has it.
fn settings(mode: ListenerMode) -> ListenerSettings {
    let mut settings = ListenerSettings::new(mode, PeerCertificates::WherePresented);
    settings.waiting_per_address = 0;
    settings
}

async fn listen(settings: ListenerSettings, identity: HopIdentity) -> HopListener {
    let any = "127.0.0.1:0".parse().unwrap();
    HopListener::bind(any, settings, Some(identity))
        .await
        .unwrap()
}

/// A handshake of `client` at `address`, and the certificate it met.
async fn dial(client: &HopIdentity, address: SocketAddr) -> io::Result<Vec<u8>> {
    let stream = TcpStream::connect(address).await?;
    let name = ServerName::try_from("localhost").unwrap();
    let tls = TlsConnector::from(client.client_config())
        .connect(name, stream)
        .await?;
    let chain = tls.get_ref().1.peer_certificates().unwrap();
    Ok(chain[0].to_vec())
}

/// The bytes a client sends first.
fn hello(client: &HopIdentity) -> Vec<u8> {
    let name = ServerName::try_from("localhost").unwrap();
    let mut session = rustls::ClientConnection::new(client.client_config(), name).unwrap();
    let mut bytes = Vec::new();
    session.write_tls(&mut bytes).unwrap();
    bytes
}

/// Connections that sent `first` and nothing more.
async fn stopped(address: SocketAddr, first: &[u8], count: usize) -> Vec<TcpStream> {
    let mut open = Vec::new();
    for _ in 0..count {
        let mut stream = TcpStream::connect(address).await.unwrap();
        stream.write_all(first).await.unwrap();
        open.push(stream);
    }
    open
}

/// Whether the listener closed `stream`.
async fn is_closed(stream: &mut TcpStream) -> bool {
    let mut buffer = [0; 1024];
    let reading = async { while matches!(stream.read(&mut buffer).await, Ok(1..)) {} };
    timeout(Duration::from_millis(1), reading).await.is_ok()
}

/// A permissive mode stands beside this one: a wrong branch would open every internal port.
#[tokio::test]
async fn a_listener_that_requires_tls_gives_cleartext_no_answer() {
    let pki = Pki::new("test ca");
    for peers in [PeerCertificates::Required, PeerCertificates::WherePresented] {
        let settings = ListenerSettings::new(ListenerMode::Tls, peers);
        let mut listener = listen(settings, pki.identity("server")).await;
        let mut stream = TcpStream::connect(listener.local_addr()).await.unwrap();
        stream
            .write_all(b"GET / HTTP/1.1\r\nhost: node\r\n\r\n")
            .await
            .unwrap();
        let mut answer = Vec::new();
        let reading = stream.read_to_end(&mut answer);
        let _ = timeout(Duration::from_secs(5), reading).await.unwrap();
        // At most the alert of a TLS server, and no connection for the process to serve.
        assert!(!answer.starts_with(b"HTTP"), "{answer:?}");
        let accepted = timeout(Duration::from_millis(100), listener.accept()).await;
        assert!(accepted.is_err());
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn peers_that_send_nothing_or_half_a_message_keep_no_other_waiting() {
    let pki = Pki::new("test ca");
    let client = pki.identity("client");
    let half = &hello(&client)[..100];
    for first in [&[][..], half] {
        let mut listener = listen(settings(ListenerMode::Tls), pki.identity("server")).await;
        let address = listener.local_addr();
        // More than there are places for handshakes.
        let _silent = stopped(address, first, 300).await;
        let began = Instant::now();
        dial(&client, address).await.unwrap();
        let took = began.elapsed();
        assert!(took < Duration::from_secs(1), "{took:?} beside 300 of them");
        assert!(listener.accept().await.is_some());
    }
}

#[tokio::test]
async fn a_peer_that_stops_in_its_handshake_holds_its_place_for_the_bound_alone() {
    let pki = Pki::new("test ca");
    let client = pki.identity("client");
    let mut settings = settings(ListenerMode::Tls);
    settings.handshakes = 2;
    settings.handshake_timeout = Duration::from_millis(400);
    let listener = listen(settings, pki.identity("server")).await;
    let address = listener.local_addr();
    let timed_out = || METRICS.handshakes_total.get(HandshakeResult::Timeout);
    let before = timed_out();
    let mut both = stopped(address, &hello(&client), 2).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    let began = Instant::now();
    dial(&client, address).await.unwrap();
    let took = began.elapsed();
    assert!(
        took >= Duration::from_millis(200),
        "no place was free: {took:?}"
    );
    assert!(took < Duration::from_secs(2), "{took:?}");
    assert!(is_closed(&mut both[0]).await && is_closed(&mut both[1]).await);
    assert!(timed_out() >= before + 2);
}

/// One address holds its share of the places, whatever it opens, and another is served beside it.
#[tokio::test]
async fn an_address_has_so_many_unhandshaken_connections_and_no_more() {
    let pki = Pki::new("test ca");
    let client = pki.identity("client");
    let mut settings = settings(ListenerMode::Tls);
    settings.waiting_per_address = 8;
    settings.handshakes = 9;
    let any = "[::]:0".parse().unwrap();
    // Both of the host's own addresses reach this listener.
    let Ok(listener) = HopListener::bind(any, settings, Some(pki.identity("server"))).await else {
        return;
    };
    let port = listener.local_addr().port();
    let (v4, v6) = (
        SocketAddr::from(([127, 0, 0, 1], port)),
        SocketAddr::from((Ipv6Addr::LOCALHOST, port)),
    );
    let mut greedy = stopped(v4, &hello(&client), 30).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    let mut held = 0;
    for stream in &mut greedy {
        held += usize::from(!is_closed(stream).await);
    }
    assert_eq!(held, 8);
    assert!(dial(&client, v4).await.is_err());
    if TcpStream::connect(v6).await.is_ok() {
        dial(&client, v6).await.unwrap();
    }
    // Those that leave make room.
    drop(greedy);
    tokio::time::sleep(Duration::from_millis(100)).await;
    dial(&client, v4).await.unwrap();
}

#[tokio::test]
async fn a_permissive_listener_serves_cleartext_beside_silent_peers() {
    let pki = Pki::new("test ca");
    let mut listener = listen(settings(ListenerMode::Permissive), pki.identity("server")).await;
    let _silent = stopped(listener.local_addr(), &[], 300).await;
    let mut plain = stopped(listener.local_addr(), b"GET / HTTP/1.1\r\n", 1).await;
    let accepted = timeout(Duration::from_secs(1), listener.accept()).await;
    let mut accepted = accepted.unwrap().unwrap();
    assert_eq!(accepted.peer.transport, Transport::Cleartext);
    let mut first = [0; 3];
    accepted.stream.read_exact(&mut first).await.unwrap();
    assert_eq!(&first, b"GET", "the byte looked at is still there");
    drop(plain.pop());
}

#[tokio::test]
async fn a_certificate_renewed_after_the_accept_is_the_one_served() {
    let pki = Pki::new("test ca");
    let dir = tempfile::tempdir().unwrap();
    let files = IdentityFiles {
        certificate: dir.path().join("cert.pem"),
        key: dir.path().join("key.pem"),
        ca: dir.path().join("ca.pem"),
    };
    let install = |leaf: Leaf| {
        std::fs::write(&files.certificate, leaf.certificate).unwrap();
        std::fs::write(&files.key, leaf.key).unwrap();
        std::fs::set_permissions(&files.key, std::fs::Permissions::from_mode(0o600)).unwrap();
        std::fs::write(&files.ca, &pki.ca_pem).unwrap();
    };
    install(pki.leaf("first"));
    let server = HopIdentity::load(&files).unwrap();
    let listener = listen(settings(ListenerMode::Tls), server.clone()).await;
    let stream = TcpStream::connect(listener.local_addr()).await.unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    install(pki.leaf("second"));
    server.reload().unwrap();
    let tls = TlsConnector::from(pki.identity("client").client_config())
        .connect(ServerName::try_from("localhost").unwrap(), stream)
        .await
        .unwrap();
    let met = tls.get_ref().1.peer_certificates().unwrap()[0].to_vec();
    assert_eq!(met, server.certificate().to_vec());
}

#[tokio::test]
async fn a_closed_listener_still_hands_over_what_it_accepted() {
    let pki = Pki::new("test ca");
    let mut settings = settings(ListenerMode::Tls);
    settings.hello_timeout = Duration::from_millis(500);
    let mut listener = listen(settings, pki.identity("server")).await;
    let address = listener.local_addr();
    let mut slow = stopped(address, &[], 2).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    listener.close();
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(TcpStream::connect(address).await.is_err());
    let client = pki.identity("client");
    let name = ServerName::try_from("localhost").unwrap();
    let last = TlsConnector::from(client.client_config());
    let (tls, accepted) = tokio::join!(last.connect(name, slow.remove(0)), listener.accept());
    assert!(tls.is_ok() && accepted.is_some());
    // The other never says anything, and nothing follows it.
    assert!(listener.accept().await.is_none());
}

#[test]
fn a_network_of_64_bits_is_one_address() {
    let crowd = Crowd::new(1);
    let ip = |text: &str| text.parse::<IpAddr>().unwrap();
    let one = crowd.enter(ip("2001:db8::1")).unwrap();
    assert!(crowd.enter(ip("2001:db8::ffff:2")).is_none());
    let _other = crowd.enter(ip("2001:db8:0:1::1")).unwrap();
    let _v4 = crowd.enter(ip("192.0.2.1")).unwrap();
    assert!(crowd.enter(ip("::ffff:192.0.2.1")).is_none());
    assert!(crowd.enter(ip("192.0.2.2")).is_some());
    drop(one);
    assert!(crowd.enter(ip("2001:db8::2")).is_some());
    assert_eq!(
        crowd.held.lock().len(),
        2,
        "nothing is kept for those that left"
    );
}
